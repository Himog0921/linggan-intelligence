use super::*;
use axum::http::Method;
use linggan_intelligence::automation_readiness;

pub(in crate::local_web) fn member_route(method: &Method, path: &str) -> bool {
    match (method, path) {
        (
            &Method::POST,
            "/api/collection/targets"
            | "/api/collection/targets/preview"
            | "/api/local/keyword-runs"
            | "/api/local/note-jobs/preview",
        )
        | (&Method::GET, "/api/local/note-jobs/diagnostics")
        | (&Method::GET | &Method::POST, "/api/local/note-jobs") => true,
        (&Method::GET, _) if path.starts_with("/api/local/keyword-runs/") => true,
        _ => path
            .strip_prefix("/api/local/note-jobs/")
            .is_some_and(|tail| {
                let id = match *method {
                    Method::GET => Some(tail),
                    Method::POST => tail.strip_suffix("/resume"),
                    _ => None,
                };
                id.is_some_and(|v| Uuid::parse_str(v).is_ok())
            }),
    }
}
pub(in crate::local_web) enum Scope {
    Check(Option<Uuid>),
    Domain(Uuid),
    Job(Uuid),
}

async fn granted(db: &Database, member: Uuid, domain: Option<Uuid>) -> Result<bool, Response> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_cli_research g JOIN observation_domain d USING(domain_ref)
    WHERE member_ref=$1 AND ($2::uuid IS NULL OR g.domain_ref=$2) AND g.revoked_at IS NULL AND d.status='active')")
    .bind(member).bind(domain).fetch_one(db.pool()).await.map_err(db_error)
}
pub(in crate::local_web) async fn access<'a>(
    s: &'a LocalWebState,
    h: &HeaderMap,
    scope: Scope,
) -> Result<(&'a Database, Uuid), Response> {
    let actor = ops_auth::current_member(s, h).await?;
    let db = s
        .database
        .database()
        .ok_or_else(|| error("database_unavailable"))?;
    if actor.role != "admin" {
        let domain = match scope {
            Scope::Check(d) => d,
            Scope::Domain(d) => Some(d),
            Scope::Job(job) => Some(
                sqlx::query_scalar(
                    "SELECT domain_ref FROM linggan_note_job WHERE job_ref=$1 AND actor_ref=$2",
                )
                .bind(job)
                .bind(actor.member_ref)
                .fetch_optional(db.pool())
                .await
                .map_err(db_error)?
                .ok_or_else(|| error("job_not_found"))?,
            ),
        };
        if !granted(db, actor.member_ref, domain).await? {
            return Err(error("research_permission_required"));
        }
    }
    Ok((db, actor.member_ref))
}

#[derive(Deserialize)]
struct ReadScope {
    domain: Option<Uuid>,
    #[serde(rename = "domainRef")]
    domain_ref: Option<Uuid>,
    #[serde(rename = "workRef")]
    work: Option<Uuid>,
}
pub(in crate::local_web) async fn research_read(
    s: &LocalWebState,
    actor: &ops_auth::AuthenticatedMember,
    method: &Method,
    uri: &axum::http::Uri,
) -> bool {
    if method != Method::GET {
        return false;
    }
    let path = uri.path();
    let Ok(Query(q)) = Query::<ReadScope>::try_from_uri(uri) else {
        return false;
    };
    let Some(domain) = (if path.starts_with("/api/local/content-understanding/") {
        q.domain_ref
    } else {
        q.domain
    }) else {
        return false;
    };
    let work = match path {
        "/api/local/comment-study/works"
        | "/api/local/comment-study/comments"
        | "/api/collection/workspace/targets" => None,
        p if matches!(
            p,
            "/api/local/content-understanding/latest" | "/api/local/content-understanding/preview"
        ) || p
            .strip_prefix("/api/local/content-understanding/requests/")
            .is_some_and(|id| Uuid::parse_str(id).is_ok()) =>
        {
            let Some(w) = q.work else { return false };
            Some(w)
        }
        _ => {
            let Some(w) = path
                .strip_prefix("/api/local/work-resources/")
                .and_then(|t| {
                    t.strip_suffix("/research-dossier")
                        .or_else(|| t.strip_suffix("/research-dossier/metadata"))
                })
                .and_then(|v| Uuid::parse_str(v).ok())
            else {
                return false;
            };
            Some(w)
        }
    };
    let Some(db) = s.database.database() else {
        return false;
    };
    if !matches!(granted(db, actor.member_ref, Some(domain)).await, Ok(true)) {
        return false;
    }
    if let Some(w) = work {
        if path.ends_with("/research-dossier/metadata") {
            return matches!(
                sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(
                SELECT 1 FROM collection_user_member m JOIN linggan_cli_keyword_run k USING(run_ref)
                WHERE k.member_ref=$1 AND m.domain_ref=$2 AND m.content_public_ref=$3)"
                )
                .bind(actor.member_ref)
                .bind(domain)
                .bind(w)
                .fetch_one(db.pool())
                .await,
                Ok(true)
            );
        }
        return matches!(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM linggan_material_domain_usage WHERE domain_ref=$1 AND content_public_ref=$2)")
            .bind(domain).bind(w).fetch_one(db.pool()).await,Ok(true));
    }
    true
}

// Researchers only need the three operating states, not the full administration report.
pub(super) async fn signals(db: &Database) -> Value {
    let report = automation_readiness::read_report(
        db,
        &automation_readiness::EvaluationContext::from_environment(),
        0,
    )
    .await;
    let v = json!(report);
    let Some(rows) = v["signals"].as_array() else {
        return Value::Null;
    };
    json!(rows.iter().filter(|r|matches!(r["key"].as_str(),Some("execution_stations"|"media_processing"|"ai_executor")))
        .map(|r|json!({"key":r["key"],"state":r["state"],"summary":r["summary"],"evidence":{"acceptingStations":r["evidence"]["acceptingStations"]}})).collect::<Vec<_>>())
}
