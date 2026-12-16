//! Researchers may submit one-off samples and follow their own receipts.
//! General collection controls and the shared run list remain admin-only.
use super::*;
use crate::local_web::note_jobs::{Scope, access};
use axum::http::HeaderMap;
use linggan_storage_postgres::Database;
use serde_json::json;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/api/local/keyword-runs", post(submit))
        .route("/api/local/keyword-runs/requests/{identity}", get(receipt))
        .route("/api/local/keyword-runs/{run}", get(status))
        .route("/api/local/keyword-runs/{run}/works", get(items))
}

type Reply = Result<Response, Response>;

async fn submit(
    State(s): State<LocalWebState>,
    h: HeaderMap,
    Json(input): Json<CreateRun>,
) -> Reply {
    let (db, member) = access(&s, &h, Scope::Domain(input.domain_ref)).await?;
    Ok(result(
        collection_run::create_keyword_sample(db, &input, member)
            .await
            .map(|mut v| {
                v["domainRef"] = json!(input.domain_ref);
                v
            }),
    ))
}

async fn receipt(
    State(s): State<LocalWebState>,
    h: HeaderMap,
    Path(key): Path<Uuid>,
    Query(q): Query<Domain>,
) -> Reply {
    let (db, member) = access(&s, &h, Scope::Domain(q.domain_ref)).await?;
    let run = sqlx::query_scalar::<_, Uuid>(
        "SELECT r.run_ref FROM collection_run r JOIN linggan_cli_keyword_run k USING(run_ref)
        WHERE r.idempotency_key=$1 AND r.domain_ref=$2 AND k.member_ref=$3",
    )
    .bind(key)
    .bind(q.domain_ref)
    .bind(member)
    .fetch_optional(db.pool())
    .await;
    Ok(result(
        run.map_err(RunError::Database)
            .and_then(|id| id.ok_or(RunError::NotFound))
            .map(|id| json!({"domainRef":q.domain_ref,"runRef":id,"replayed":true})),
    ))
}

async fn owned<'a>(
    s: &'a LocalWebState,
    h: &HeaderMap,
    domain: Uuid,
    run: Uuid,
) -> Result<&'a Database, Response> {
    let (db, member) = access(s, h, Scope::Domain(domain)).await?;
    let own = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM linggan_cli_keyword_run WHERE run_ref=$1 AND member_ref=$2)",
    )
    .bind(run)
    .bind(member)
    .fetch_one(db.pool())
    .await;
    match own {
        Ok(true) => Ok(db),
        Ok(false) => Err(result(Err(RunError::NotFound))),
        Err(e) => Err(result(Err(e.into()))),
    }
}

async fn status(
    State(s): State<LocalWebState>,
    h: HeaderMap,
    Path(run): Path<Uuid>,
    Query(q): Query<Domain>,
) -> Reply {
    let db = owned(&s, &h, q.domain_ref, run).await?;
    Ok(result(
        collection_run::read_run(db, run, q.domain_ref)
            .await
            .map(|mut v| {
                if let Some(row) = v.as_object_mut() {
                    row.retain(|k, _| {
                        matches!(
                            k.as_str(),
                            "run_ref"
                                | "domain_ref"
                                | "name"
                                | "source_kind"
                                | "control_intent"
                                | "phase"
                                | "ended"
                                | "needs_attention"
                                | "work_limit"
                                | "ranking"
                                | "selected_works"
                                | "available_details"
                                | "reused_details"
                                | "gap_works"
                                | "comment_mode"
                                | "domain_status"
                        )
                    });
                }
                v
            }),
    ))
}

async fn items(
    State(s): State<LocalWebState>,
    h: HeaderMap,
    Path(run): Path<Uuid>,
    Query(q): Query<WorksQuery>,
) -> Reply {
    let db = owned(&s, &h, q.domain_ref, run).await?;
    Ok(result(
        collection_run::read_run_works(db, run, q.domain_ref, q.page.unwrap_or(1))
            .await
            .map(|mut v| {
                if let Some(rows) = v["items"].as_array_mut() {
                    for row in rows.iter_mut().filter_map(serde_json::Value::as_object_mut) {
                        row.remove("checkpoint");
                        row.remove("reusedDetailPackageRef");
                    }
                }
                v
            }),
    ))
}
