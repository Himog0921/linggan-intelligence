//! Topic Map HTTP composition. Canonical reads and durable commands remain in intelligence.
mod directions;
use super::LocalWebState;
use axum::{
    Extension, Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::{HeaderName, HeaderValue, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use directions::{preview_directions, read_directions, save_directions};
use linggan_intelligence::topic_map::read_model::TopicMapReadModel;
use linggan_intelligence::topic_map::{TopicMapCommand, TopicMapQuery, TopicMapSnapshot};
use linggan_intelligence::topic_map_research::ResearchError;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;
use tower_http::{CompressionLevel, compression::CompressionLayer};
use uuid::Uuid;

pub(super) fn routes(
    _database: Option<linggan_storage_postgres::Database>,
) -> Router<LocalWebState> {
    let model = Arc::new(
        _database
            .as_ref()
            .map_or_else(TopicMapReadModel::default, TopicMapReadModel::new),
    );
    #[cfg(not(test))]
    if let Some(db) = _database
        && warm_up_enabled_from_env()
    {
        let model = Arc::clone(&model);
        tokio::spawn(warm_default_domain_loop(model, db));
    }
    Router::new()
        .route(
            "/api/local/topic-map/directions/runs",
            get(directions::list_runs).post(directions::generate),
        )
        .route(
            "/api/local/topic-map/directions/preview",
            post(preview_directions),
        )
        .route(
            "/api/local/topic-map/directions",
            get(read_directions).post(save_directions),
        )
        .route(
            "/api/local/topic-map/alternatives/handoff",
            post(handoff_angle),
        )
        .route("/api/local/topic-research", post(current_research_start))
        .route(
            "/api/local/topic-research/eligibility",
            get(current_research_eligibility),
        )
        .route(
            "/api/local/topic-research/automation",
            get(research_automation_read).post(research_automation_change),
        )
        .route("/api/local/topic-research/runs", get(current_research_runs))
        .route(
            "/api/local/topic-research/cancel",
            post(current_research_cancel),
        )
        .route(
            "/api/local/topic-map/collection",
            get(current_collection_progress),
        )
        .route(
            "/api/local/topic-map/comment-assignments",
            get(comment_assignments),
        )
        .route(
            "/api/local/topic-map/comment-assignments/retry",
            post(retry_comment_assignment),
        )
        .route("/api/local/topic-map", get(snapshot))
        .route("/api/local/topic-map/context", get(page_context))
        .route("/api/local/topic-map/scope-counts", get(scope_counts))
        .route(
            "/api/local/topic-map/scope-counts/current",
            get(current_scope_counts),
        )
        .merge(
            Router::new()
                .route("/api/local/topic-map/overview", get(overview))
                .route(
                    "/api/local/topic-map/materials/{after}/{version}",
                    get(next_materials),
                )
                .route("/api/local/topic-map/summary", get(summary))
                .route("/api/local/topic-map/summary/current", get(current_summary))
                .layer(CompressionLayer::new().quality(CompressionLevel::Fastest)),
        )
        .route("/api/local/topic-map/evidence", get(evidence))
        .route("/api/local/topic-map/alternative", get(saved_alternative))
        .route("/api/local/topic-map/commands", post(command))
        .route(
            "/api/local/topic-map/structure/preview",
            post(structure_preview),
        )
        .route(
            "/api/local/topic-map/structure/apply",
            post(structure_apply),
        )
        .route("/api/local/topic-map/research", get(research_progress))
        .route(
            "/api/local/topic-map/research/commands",
            post(research_command),
        )
        .route(
            "/api/local/topic-map/collection/commands",
            post(collection_command),
        )
        .route("/api/local/topic-map/search", get(search_progress))
        .route("/api/local/topic-map/search/commands", post(search_command))
        .layer(Extension(model))
        .layer(middleware::from_fn(
            super::comment_study::local_comment_study_guard,
        ))
}
// Facts previously embedded in the native HTML, including its name-ordered default.
async fn page_context(State(state): State<LocalWebState>) -> Response {
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    let domains = match linggan_evidence::observation_domain::read_observation_domains(db).await {
        Ok(domains) => domains,
        Err(_) => {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "topic_map_read_unavailable",
            );
        }
    };
    let default_domain = match sqlx::query_scalar::<_, Uuid>(
        "SELECT domain_ref FROM observation_domain ORDER BY name LIMIT 1",
    )
    .fetch_optional(db.pool())
    .await
    {
        Ok(reference) => reference,
        Err(_) => {
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "topic_map_read_unavailable",
            );
        }
    };
    Json(json!({"defaultDomainRef":default_domain,"domains":domains.iter().map(|domain|json!({"domainRef":domain.domain_ref,"name":domain.name,"status":domain.status,"targetCount":domain.target_count,"sampleCount":domain.sample_count})).collect::<Vec<_>>()})).into_response()
}
fn database(
    state: &LocalWebState,
) -> Result<&linggan_storage_postgres::Database, (StatusCode, &'static str)> {
    state
        .database
        .database()
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "topic_map_not_connected"))
}
fn error(status: StatusCode, code: &str) -> Response {
    (status,Json(json!({"operation":"topic_map","outcome":if status==StatusCode::CONFLICT {"conflict"} else if status.is_client_error() {"rejected"} else {"unavailable"},"code":code}))).into_response()
}
async fn snapshot(
    State(state): State<LocalWebState>,
    Extension(model): Extension<Arc<TopicMapReadModel>>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(query)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_topic_map_query");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match model.read(db, &query).await {
        Ok(value) => Json(value.as_ref()).into_response(),
        Err(err) => map_error(err),
    }
}
// Both transports use the same fully qualified projection; pagination cannot
// alter the complete statistical denominator or frozen comparison participants.
async fn summary(
    State(state): State<LocalWebState>,
    Extension(model): Extension<Arc<TopicMapReadModel>>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
) -> Response {
    read_summary(&state, &model, query, false).await
}
async fn current_summary(
    State(state): State<LocalWebState>,
    Extension(model): Extension<Arc<TopicMapReadModel>>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
) -> Response {
    read_summary(&state, &model, query, true).await
}
async fn read_summary(
    state: &LocalWebState,
    model: &Arc<TopicMapReadModel>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
    current: bool,
) -> Response {
    let started = Instant::now();
    if !current
        && let Ok(Query(q)) = &query
        && let Ok(db) = database(state)
        && let Some(body) = model.restored_landing(db, q).await
    {
        return (
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            body,
        )
            .into_response();
    }
    match read_qualified_page(state, model, query, current).await {
        Ok(snapshot) => {
            let read_ms = started.elapsed().as_secs_f64() * 1000.0;
            let project_started = Instant::now();
            match linggan_intelligence::topic_map::read_model::first_page(&snapshot) {
                Ok(value) => {
                    let project_ms = project_started.elapsed().as_secs_f64() * 1000.0;
                    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let mut response = Json(value).into_response();
                    if let Ok(timing) = HeaderValue::from_str(&format!(
                        "read;dur={read_ms:.1}, project;dur={project_ms:.1}, total;dur={total_ms:.1}"
                    )) {
                        response
                            .headers_mut()
                            .insert(HeaderName::from_static("server-timing"), timing);
                    }
                    response
                }
                Err(_) => error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "topic_map_read_unavailable",
                ),
            }
        }
        Err(response) => response,
    }
}
async fn scope_counts(
    State(state): State<LocalWebState>,
    Extension(model): Extension<Arc<TopicMapReadModel>>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
) -> Response {
    scope_counts_response(read_qualified_page(&state, &model, query, false).await)
}
async fn current_scope_counts(
    State(state): State<LocalWebState>,
    Extension(model): Extension<Arc<TopicMapReadModel>>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
) -> Response {
    scope_counts_response(read_qualified_page(&state, &model, query, true).await)
}
fn scope_counts_response(snapshot: Result<Arc<TopicMapSnapshot>, Response>) -> Response {
    match snapshot {
        Ok(snapshot) => Json(json!({
            "domainRef": snapshot.scope["domainRef"],
            "totalWorkCount": snapshot.scope["totalWorkCount"],
            "unclassifiedWorkCount": snapshot.scope["unclassifiedWorkCount"],
        }))
        .into_response(),
        Err(response) => response,
    }
}
async fn next_materials(
    State(state): State<LocalWebState>,
    Extension(model): Extension<Arc<TopicMapReadModel>>,
    Path((after, version)): Path<(Uuid, String)>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
) -> Response {
    let snapshot = match read_qualified_page(&state, &model, query, false).await {
        Ok(snapshot) => snapshot,
        Err(response) => return response,
    };
    let Ok(current_version) = snapshot.materials_version() else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "topic_map_read_unavailable",
        );
    };
    if current_version != version {
        return error(StatusCode::CONFLICT, "topic_map_material_cursor_expired");
    }
    let Some(start) = snapshot
        .works
        .iter()
        .position(|work| work.work_ref == after)
        .map(|index| index + 1)
    else {
        return error(StatusCode::CONFLICT, "topic_map_material_cursor_expired");
    };
    let end = (start + linggan_intelligence::topic_map::read_model::MATERIAL_PAGE_SIZE)
        .min(snapshot.works.len());
    let works = &snapshot.works[start..end];
    Json(json!({
        "domainRef": snapshot.scope["domainRef"],
        "works": works,
        "nextCursor": works.last().filter(|_| end < snapshot.works.len()).map(|work| work.work_ref),
    }))
    .into_response()
}
async fn read_qualified_page(
    state: &LocalWebState,
    model: &Arc<TopicMapReadModel>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
    current: bool,
) -> Result<Arc<TopicMapSnapshot>, Response> {
    let Ok(Query(query)) = query else {
        return Err(error(StatusCode::BAD_REQUEST, "invalid_topic_map_query"));
    };
    let db = database(state).map_err(|(status, code)| error(status, code))?;
    let snapshot = if current {
        // A completion receipt already committed. Read a snapshot that includes it.
        model.read(db, &query).await
    } else {
        model.read_page(db, &query).await
    };
    snapshot.map_err(map_error)
}
async fn overview(
    State(state): State<LocalWebState>,
    Extension(model): Extension<Arc<TopicMapReadModel>>,
    query: Result<Query<TopicMapQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(query)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_topic_map_query");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match model.read_page(db, &query).await {
        Ok(value) => match linggan_intelligence::topic_map::read_model::overview(&value) {
            Ok(value) => Json(value).into_response(),
            Err(_) => error(
                StatusCode::SERVICE_UNAVAILABLE,
                "topic_map_read_unavailable",
            ),
        },
        Err(err) => map_error(err),
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EvidenceQuery {
    domain_ref: Uuid,
    work_ref: Uuid,
}
async fn evidence(
    State(state): State<LocalWebState>,
    Extension(model): Extension<Arc<TopicMapReadModel>>,
    query: Result<Query<EvidenceQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(query)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_topic_map_query");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    // Qualification still includes all frozen cross-work dependencies, not just
    // the displayed work; only transport is narrowed after canonical validation.
    let scope = TopicMapQuery {
        domain_ref: Some(query.domain_ref),
        ..Default::default()
    };
    match model.read(db, &scope).await {
        Ok(snapshot) => match snapshot.works.iter().find(|w| w.work_ref == query.work_ref) {
            Some(work) => {
                Json(json!({"works":[work],"asOf":snapshot.scope["asOf"]})).into_response()
            }
            None => error(StatusCode::NOT_FOUND, "topic_map_resource_not_found"),
        },
        Err(err) => map_error(err),
    }
}
async fn command(
    State(state): State<LocalWebState>,
    body: Result<Json<TopicMapCommand>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "invalid_topic_map_command");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match linggan_intelligence::topic_map::save_topic_map_command(db, &body).await {
        Ok(value) => Json(value).into_response(),
        Err(err) => map_error(err),
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedAlternativeQuery {
    domain_ref: Uuid,
    alternative_ref: Uuid,
}
async fn saved_alternative(
    State(state): State<LocalWebState>,
    query: Result<Query<SavedAlternativeQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(query)) = query else {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_topic_map_alternative_query",
        );
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match linggan_intelligence::topic_map::read_saved_alternative(
        db,
        query.domain_ref,
        query.alternative_ref,
    )
    .await
    {
        Ok(value) => Json(value).into_response(),
        Err(err) => map_error(err),
    }
}
fn map_error(err: linggan_intelligence::topic_map::TopicMapError) -> Response {
    let (status, code) = match err {
        linggan_intelligence::topic_map::TopicMapError::Invalid(code) => {
            (StatusCode::BAD_REQUEST, code)
        }
        linggan_intelligence::topic_map::TopicMapError::NotFound => {
            (StatusCode::NOT_FOUND, "topic_map_resource_not_found")
        }
        linggan_intelligence::topic_map::TopicMapError::Conflict => {
            (StatusCode::CONFLICT, "topic_map_version_conflict")
        }
        linggan_intelligence::topic_map::TopicMapError::Source(_)
        | linggan_intelligence::topic_map::TopicMapError::Database(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "topic_map_read_unavailable",
        ),
    };
    error(status, code)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResearchQuery {
    domain_ref: Uuid,
}
async fn research_progress() -> Response {
    crate::local_web::ai_settings::legacy_closed("legacy_topic_map")
}
async fn research_command() -> Response {
    crate::local_web::ai_settings::legacy_closed("legacy_topic_map")
}
fn research_error(err: ResearchError) -> Response {
    if err.code() == "ai_legacy_execution_retired" {
        return crate::local_web::ai_settings::legacy_closed("legacy_topic_map");
    }
    let status = match &err {
        ResearchError::Database(_) => StatusCode::SERVICE_UNAVAILABLE,
        ResearchError::NotFound => StatusCode::NOT_FOUND,
        ResearchError::Conflict => StatusCode::CONFLICT,
        ResearchError::Invalid(_) => StatusCode::BAD_REQUEST,
    };
    error(status, err.code())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::{Request, header},
    };
    use flate2::read::GzDecoder;
    use serde_json::Value;
    use tower::ServiceExt;
    #[tokio::test]
    async fn topic_map_api_rejects_cross_site_access() {
        let response = super::super::app()
            .oneshot(
                Request::builder()
                    .uri("/api/local/topic-map")
                    .header(header::HOST, "localhost:3000")
                    .header(header::ORIGIN, "https://evil.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    #[tokio::test]
    async fn topic_map_fast_reads_preserve_local_guard_and_strict_queries() {
        for path in [
            "/api/local/topic-map/context",
            "/api/local/topic-map/summary?domainRef=00000000-0000-4000-8000-000000000001",
            "/api/local/topic-map/scope-counts?domainRef=00000000-0000-4000-8000-000000000001",
            "/api/local/topic-map/scope-counts/current?domainRef=00000000-0000-4000-8000-000000000001",
            "/api/local/topic-map/materials/00000000-0000-4000-8000-000000000002/proof?domainRef=00000000-0000-4000-8000-000000000001",
            "/api/local/topic-map/overview?domainRef=00000000-0000-4000-8000-000000000001",
            "/api/local/topic-map/evidence?domainRef=00000000-0000-4000-8000-000000000001&workRef=00000000-0000-4000-8000-000000000002",
        ] {
            let response = super::super::app()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header(header::HOST, "localhost:3000")
                        .header(header::ORIGIN, "https://evil.example")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            let response = super::super::app()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header(header::HOST, "localhost:3000")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        }
        let response = super::super::app()
            .oneshot(
                Request::builder()
                    .uri("/api/local/topic-map/evidence?domainRef=bad&workRef=bad")
                    .header(header::HOST, "localhost:3000")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    #[tokio::test]
    #[ignore = "requires disposable synthetic PostgreSQL proof"]
    async fn topic_map_landing_requires_exact_source_generation() {
        use super::super::evidence_fixture::{create_domain, isolated};
        let db = isolated("tm_landing").await;
        let domain = create_domain(&db, "合成重启领域").await;
        let q = TopicMapQuery {
            domain_ref: Some(domain),
            ..Default::default()
        };
        TopicMapReadModel::default()
            .warm_default_domain(&db, domain)
            .await
            .unwrap();
        let fresh = TopicMapReadModel::default();
        let expected = fresh.restored_landing(&db, &q).await.unwrap();
        let reloaded = Arc::new(TopicMapReadModel::default());
        let page = reloaded.read_page(&db, &q).await.unwrap();
        let actual = linggan_intelligence::topic_map::read_model::first_page(&page).unwrap();
        assert_eq!(serde_json::to_vec(&actual).unwrap(), expected);
        let other = TopicMapQuery {
            domain_ref: Some(domain),
            platform: Some("xhs".into()),
            ..Default::default()
        };
        assert!(fresh.restored_landing(&db, &other).await.is_none());
        let edit = "UPDATE observation_domain SET name='合成已变更领域' WHERE domain_ref=$1";
        let mut tx = db.pool().begin().await.unwrap();
        sqlx::query(edit)
            .bind(domain)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        assert!(fresh.restored_landing(&db, &q).await.is_some());
        sqlx::query(edit)
            .bind(domain)
            .execute(db.pool())
            .await
            .unwrap();
        assert!(fresh.restored_landing(&db, &q).await.is_none());
    }

    #[tokio::test]
    #[ignore = "requires disposable synthetic PostgreSQL proof"]
    async fn topic_map_material_pages_follow_the_same_scope_and_reject_stale_anchors() {
        use super::super::evidence_fixture::{Work, create_domain, get, isolated, post, seed_work};
        let db = isolated("tm_page").await;
        let domain = create_domain(&db, "合成图谱分页领域").await;
        for index in 0..14 {
            let external = format!("topic-list-{index}");
            seed_work(&db, domain, &Work::new(&external, "合成图谱材料")).await;
        }
        let query = TopicMapQuery {
            domain_ref: Some(domain),
            ..Default::default()
        };
        let model = Arc::new(TopicMapReadModel::default());
        let before_rebuild = model.read_page(&db, &query).await.unwrap();
        model.refresh(&db, &query).await.unwrap();
        let after_rebuild = model.read_page(&db, &query).await.unwrap();
        assert_ne!(before_rebuild.scope["asOf"], after_rebuild.scope["asOf"]);
        assert_eq!(
            before_rebuild.materials_version().unwrap(),
            after_rebuild.materials_version().unwrap()
        );

        let app = super::super::app_with_database(db.clone());
        let summary = get(
            &app,
            &format!("/api/local/topic-map/summary?domainRef={domain}"),
        )
        .await;
        assert_eq!(summary.status, StatusCode::OK);
        let first = summary.json["works"].as_array().unwrap();
        assert_eq!(first.len(), 12);
        assert_eq!(summary.json["scope"]["totalWorkCount"], 14);
        let after = first.last().unwrap()["workRef"].as_str().unwrap();
        let version = summary.json["scope"]["materialsVersion"].as_str().unwrap();
        assert_eq!(
            summary.json["performanceSamples"]["xhs"]
                .as_array()
                .unwrap()
                .len(),
            14
        );
        let saved = post(
            &app,
            "/api/local/topic-map/commands",
            Some(json!({
                "action": "saveAlternative", "idempotencyKey": "keep-browsing",
                "domainRef": domain, "title": "合成备选", "angle": "合成角度",
                "rationale": "合成说明", "evidenceWorkRefs": [after],
                "methodVersion": "topic-map.manual.v1",
            })),
        )
        .await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.text);
        let other_domain = create_domain(&db, "合成其他领域").await;
        seed_work(&db, other_domain, &Work::new("topic-other", "其他范围材料")).await;
        let rebuilt = get(
            &app,
            &format!("/api/local/topic-map/summary/current?domainRef={domain}"),
        )
        .await;
        assert_eq!(rebuilt.status, StatusCode::OK, "{}", rebuilt.text);
        assert_eq!(rebuilt.json["scope"]["materialsVersion"], version);
        let next = get(
            &app,
            &format!("/api/local/topic-map/materials/{after}/{version}?domainRef={domain}"),
        )
        .await;
        assert_eq!(next.status, StatusCode::OK, "{}", next.text);
        let rest = next.json["works"].as_array().unwrap();
        assert_eq!(rest.len(), 2);
        assert!(next.json["nextCursor"].is_null());
        let combined: Vec<_> = first
            .iter()
            .chain(rest)
            .map(|work| &work["workRef"])
            .collect();
        let overview = get(
            &app,
            &format!("/api/local/topic-map/overview?domainRef={domain}"),
        )
        .await;
        let full: Vec<_> = overview.json["works"]
            .as_array()
            .unwrap()
            .iter()
            .map(|work| &work["workRef"])
            .collect();
        assert_eq!(combined, full);
        seed_work(
            &db,
            domain,
            &Work::new("topic-list-new", "同一范围新增材料"),
        )
        .await;
        let rebuilt = get(
            &app,
            &format!("/api/local/topic-map/summary/current?domainRef={domain}"),
        )
        .await;
        assert_eq!(rebuilt.status, StatusCode::OK, "{}", rebuilt.text);
        assert_eq!(rebuilt.json["scope"]["totalWorkCount"], 15);
        assert_ne!(rebuilt.json["scope"]["materialsVersion"], version);
        let stale = get(
            &app,
            &format!("/api/local/topic-map/materials/{after}/{version}?domainRef={domain}"),
        )
        .await;
        assert_eq!(stale.status, StatusCode::CONFLICT);
    }
    #[tokio::test]
    #[ignore = "requires disposable synthetic PostgreSQL proof"]
    async fn topic_map_http_persists_receipt_replays_and_rejects_foreign_origin() {
        let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").expect("disposable proof URL");
        let db = linggan_storage_postgres::testing::isolated_proof_schema(
            &url,
            "topic_map_http_proof",
            super::super::full_schema_fixture::FULL_MIGRATIONS,
        )
        .await
        .unwrap();
        let application = super::super::app_with_database(db.clone());
        let domain = "00000000-0000-4000-8000-000000000001";
        let mut expected_counts = None;
        for path in ["summary", "overview"] {
            let uri = format!("/api/local/topic-map/{path}?domainRef={domain}");
            let response = application
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(&uri)
                        .header(header::HOST, "localhost:3000")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert!(response.headers().get(header::CONTENT_ENCODING).is_none());
            let cache_control = response.headers().get(header::CACHE_CONTROL).cloned();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(value["scope"]["totalWorkCount"], 0);
            assert!(value["works"].as_array().unwrap().is_empty());
            if path == "summary" {
                assert_eq!(
                    value["materialPage"],
                    json!({"limit": 12, "returned": 0, "complete": true})
                );
                expected_counts = Some(json!({
                    "domainRef": value["scope"]["domainRef"],
                    "totalWorkCount": value["scope"]["totalWorkCount"],
                    "unclassifiedWorkCount": value["scope"]["unclassifiedWorkCount"],
                }));
            }

            let compressed = application
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(&uri)
                        .header(header::HOST, "localhost:3000")
                        .header(header::ACCEPT_ENCODING, "gzip")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(compressed.status(), StatusCode::OK);
            assert_eq!(compressed.headers()[header::CONTENT_ENCODING], "gzip");
            assert_eq!(
                compressed.headers().get(header::CACHE_CONTROL),
                cache_control.as_ref()
            );
            let compressed_bytes = to_bytes(compressed.into_body(), usize::MAX).await.unwrap();
            let decoded: Value =
                serde_json::from_reader(GzDecoder::new(compressed_bytes.as_ref())).unwrap();
            assert_eq!(decoded, value);
        }
        let expected_counts = expected_counts.unwrap();
        for path in ["scope-counts", "scope-counts/current"] {
            let response = application
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/local/topic-map/{path}?domainRef={domain}"))
                        .header(header::HOST, "localhost:3000")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let counts: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(counts, expected_counts);
        }
        let response=application.clone().oneshot(Request::builder().uri(format!("/api/local/topic-map/evidence?domainRef={domain}&workRef=00000000-0000-4000-8000-000000000002")).header(header::HOST,"localhost:3000").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let value = json!({"action":"ownCreator","idempotencyKey":"http-own-proof","domainRef":domain,"platform":"xhs","authorExternalId":"synthetic-http-own","active":true});
        let mut receipts = Vec::new();
        for origin in [
            "https://evil.example",
            "http://localhost:3000",
            "http://localhost:3000",
        ] {
            let response = application
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/local/topic-map/commands")
                        .header(header::HOST, "localhost:3000")
                        .header(header::ORIGIN, origin)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(value.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            if origin.starts_with("https") {
                assert_eq!(response.status(), StatusCode::FORBIDDEN);
                continue;
            }
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            receipts.push(serde_json::from_slice::<Value>(&bytes).unwrap());
        }
        assert_eq!(receipts[0], receipts[1]);
        let response = application
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/local/topic-map?domainRef={domain}"))
                    .header(header::HOST, "localhost:3000")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let snapshot: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(snapshot["works"].as_array().unwrap().len(), 0);
        assert_eq!(
            snapshot["ownCreators"][0]["authorExternalId"],
            "synthetic-http-own"
        );
        assert_eq!(snapshot["statistics"]["workCount"], 0);
        let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(calls, 0);
        let orders: i64 = sqlx::query_scalar("SELECT count(*) FROM collection_work_order")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(orders, 0);
        let response = application
            .oneshot(
                Request::builder()
                    .uri(format!("/api/local/topic-map/search?domainRef={domain}"))
                    .header(header::HOST, "localhost:3000")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
    #[tokio::test]
    async fn disconnected_read_and_malformed_command_have_distinct_outcomes() {
        for (method, path, body, status, code) in [
            (
                "GET",
                "/api/local/topic-map",
                "",
                StatusCode::SERVICE_UNAVAILABLE,
                "topic_map_not_connected",
            ),
            (
                "POST",
                "/api/local/topic-map/commands",
                "{",
                StatusCode::BAD_REQUEST,
                "invalid_topic_map_command",
            ),
        ] {
            let response = super::super::app()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header(header::HOST, "localhost:3000")
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), status);
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["code"], code);
        }
    }
}

async fn structure_preview(
    State(state): State<LocalWebState>,
    body: Result<Json<linggan_intelligence::topic_map_structure::StructurePlan>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "invalid_structure_plan");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match linggan_intelligence::topic_map_structure::preview_structure(db, &body).await {
        Ok(value) => Json(value).into_response(),
        Err(err) => map_error(err),
    }
}
async fn structure_apply(
    State(state): State<LocalWebState>,
    body: Result<Json<linggan_intelligence::topic_map_structure::ApplyStructure>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "invalid_structure_plan");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match linggan_intelligence::topic_map_structure::apply_structure(db, &body).await {
        Ok(value) => Json(value).into_response(),
        Err(err) => map_error(err),
    }
}

async fn collection_command(
    State(state): State<LocalWebState>,
    body: Result<
        Json<linggan_intelligence::topic_map_research_collection::CollectionCommand>,
        JsonRejection,
    >,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "invalid_topic_collection_command");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match linggan_intelligence::topic_map_research_collection::apply_collection_command(db, &body)
        .await
    {
        Ok(value) => Json(value).into_response(),
        Err(err) => research_error(err),
    }
}

async fn search_progress(
    State(state): State<LocalWebState>,
    query: Result<Query<ResearchQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(query)) = query else {
        return error(StatusCode::BAD_REQUEST, "invalid_topic_map_query");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match linggan_intelligence::topic_map_collection_search::read_search_progress(
        db,
        query.domain_ref,
    )
    .await
    {
        Ok(value) => Json(value).into_response(),
        Err(err) => research_error(err),
    }
}
async fn search_command(
    State(state): State<LocalWebState>,
    body: Result<
        Json<linggan_intelligence::topic_map_collection_search::SearchCommand>,
        JsonRejection,
    >,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, "invalid_topic_search_command");
    };
    let db = match database(&state) {
        Ok(db) => db,
        Err((status, code)) => return error(status, code),
    };
    match linggan_intelligence::topic_map_collection_search::apply_search_command(db, &body).await {
        Ok(value) => Json(value).into_response(),
        Err(err) => research_error(err),
    }
}

async fn current_research_start(
    State(state): State<LocalWebState>,
    Json(body): Json<linggan_intelligence::ai_foundation::topic_research::Start>,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    crate::local_web::ai_settings::respond(
        linggan_intelligence::ai_foundation::topic_research::start(db, &body).await,
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResearchEligibilityQuery {
    domain_ref: Uuid,
    work_refs: String,
}

async fn current_research_eligibility(
    State(state): State<LocalWebState>,
    Query(query): Query<ResearchEligibilityQuery>,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    let Ok(works) = query
        .work_refs
        .split(',')
        .take(21)
        .map(str::parse::<Uuid>)
        .collect::<Result<Vec<_>, _>>()
    else {
        return error(StatusCode::BAD_REQUEST, "invalid_topic_map_query");
    };
    match linggan_intelligence::ai_foundation::topic_research::read_eligibility(
        db,
        query.domain_ref,
        &works,
    )
    .await
    {
        Ok(eligibility) => Json(json!({"works":eligibility})).into_response(),
        Err(err) => crate::local_web::ai_settings::respond::<serde_json::Value>(Err(err)),
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CurrentResearchRuns {
    domain_ref: Uuid,
}
async fn current_research_runs(
    State(state): State<LocalWebState>,
    Query(query): Query<CurrentResearchRuns>,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    crate::local_web::ai_settings::respond(
        linggan_intelligence::ai_foundation::topic_research::read(db, query.domain_ref).await,
    )
}

async fn current_collection_progress(
    State(state): State<LocalWebState>,
    Query(query): Query<CurrentResearchRuns>,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    match linggan_intelligence::topic_map_research_collection::read_collection_progress(
        db,
        query.domain_ref,
    )
    .await
    {
        Ok(value) => Json(value).into_response(),
        Err(_) => crate::local_web::ai_settings::unavailable(),
    }
}

async fn current_research_cancel(
    State(state): State<LocalWebState>,
    Json(body): Json<linggan_intelligence::ai_foundation::topic_research::Cancel>,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    crate::local_web::ai_settings::respond(
        linggan_intelligence::ai_foundation::topic_research::cancel(db, &body).await,
    )
}

async fn research_automation_read(
    State(state): State<LocalWebState>,
    Query(query): Query<CurrentResearchRuns>,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    crate::local_web::ai_settings::respond(
        linggan_intelligence::ai_foundation::topic_research_automation::read(db, query.domain_ref)
            .await,
    )
}
async fn research_automation_change(
    State(state): State<LocalWebState>,
    Json(body): Json<linggan_intelligence::ai_foundation::topic_research_automation::Change>,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    crate::local_web::ai_settings::respond(
        linggan_intelligence::ai_foundation::topic_research_automation::change(db, &body).await,
    )
}

async fn handoff_angle(
    State(state): State<LocalWebState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<linggan_intelligence::content_workbench::topic_handoff::HandoffRequest>,
) -> Response {
    let member = match super::ops_auth::current_member(&state, &headers).await {
        Ok(member) if member.role == "admin" => member,
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
        Err(response) => return response,
    };
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    let tx = match super::creation_members::transaction(db.pool(), &member).await {
        Ok(tx) => tx,
        Err(response) => return response,
    };
    match linggan_intelligence::content_workbench::topic_handoff::handoff_angle_as_in(
        tx,
        &body,
        Some(member.member_ref),
    )
    .await
    {
        Ok(receipt) => Json(receipt).into_response(),
        Err(error) => crate::local_web::content_workbench_api::error(error),
    }
}

async fn comment_assignments(
    State(state): State<LocalWebState>,
    Query(query): Query<linggan_intelligence::ai_foundation::topic_comment_source::Query>,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    crate::local_web::ai_settings::respond(
        linggan_intelligence::ai_foundation::topic_comment_source::read(db, &query).await,
    )
}

async fn retry_comment_assignment(
    State(state): State<LocalWebState>,
    Json(body): Json<
        linggan_intelligence::ai_foundation::topic_research_automation::RetryCommentAssignment,
    >,
) -> Response {
    let Some(db) = state.database.database() else {
        return crate::local_web::ai_settings::unavailable();
    };
    crate::local_web::ai_settings::respond(
        linggan_intelligence::ai_foundation::topic_research_automation::retry_comment_assignment(
            db, &body,
        )
        .await,
    )
}

#[cfg(not(test))]
const WARM_UP_ENV: &str = "LINGGAN_TOPIC_MAP_WARMUP";
#[cfg(not(test))]
const WARM_UP_INITIAL_DELAY: std::time::Duration = std::time::Duration::from_secs(1);
#[cfg(not(test))]
const WARM_UP_OK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);
const WARM_UP_BACKOFF_BASE_SECS: u64 = 120;
const WARM_UP_BACKOFF_MAX_SECS: u64 = 900;
#[cfg(not(test))]
const WARM_UP_LOG_INTERVAL: std::time::Duration = std::time::Duration::from_secs(900);

fn warm_up_enabled(raw: Option<&str>) -> bool {
    !raw.is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "off" | "0" | "false" | "disabled"
        )
    })
}

#[cfg(not(test))]
fn warm_up_enabled_from_env() -> bool {
    warm_up_enabled(std::env::var(WARM_UP_ENV).ok().as_deref())
}

fn warm_up_backoff(consecutive_failures: u32) -> std::time::Duration {
    let shift = consecutive_failures.saturating_sub(1).min(4);
    let secs = WARM_UP_BACKOFF_BASE_SECS
        .saturating_mul(1_u64 << shift)
        .min(WARM_UP_BACKOFF_MAX_SECS);
    std::time::Duration::from_secs(secs)
}

#[cfg(not(test))]
async fn warm_default_domain_loop(
    model: Arc<TopicMapReadModel>,
    db: linggan_storage_postgres::Database,
) {
    tokio::time::sleep(WARM_UP_INITIAL_DELAY).await;
    let mut failures: u32 = 0;
    let mut last_logged: Option<std::time::Instant> = None;
    loop {
        let lookup = sqlx::query_scalar::<_, Uuid>(
            "SELECT domain_ref FROM observation_domain ORDER BY name LIMIT 1",
        )
        .fetch_optional(db.pool())
        .await;
        let outcome = match lookup {
            Ok(Some(domain)) => model
                .warm_default_domain(&db, domain)
                .await
                .map_err(|error| error.to_string()),
            Ok(None) => Ok(()),
            Err(error) => Err(error.to_string()),
        };
        let sleep_for = match outcome {
            Ok(()) => {
                if failures > 0 {
                    eprintln!(
                        "topic map default domain warm-up recovered after {failures} consecutive failures"
                    );
                }
                failures = 0;
                last_logged = None;
                WARM_UP_OK_INTERVAL
            }
            Err(error) => {
                failures = failures.saturating_add(1);
                let now = std::time::Instant::now();
                if last_logged.is_none_or(|prev| now.duration_since(prev) >= WARM_UP_LOG_INTERVAL) {
                    last_logged = Some(now);
                    eprintln!(
                        "topic map default domain warm-up deferred (consecutive_failures={failures}): {error}"
                    );
                }
                warm_up_backoff(failures)
            }
        };
        tokio::time::sleep(sleep_for).await;
    }
}

#[cfg(test)]
mod warm_up_tests {
    use super::*;

    #[test]
    fn warm_up_env_and_backoff_are_bounded() {
        assert!(warm_up_enabled(None));
        assert!(warm_up_enabled(Some("on")));
        for off in ["off", "OFF", "0", "false", "disabled"] {
            assert!(!warm_up_enabled(Some(off)));
        }
        assert_eq!(warm_up_backoff(1).as_secs(), 120);
        assert_eq!(warm_up_backoff(2).as_secs(), 240);
        assert_eq!(warm_up_backoff(3).as_secs(), 480);
        assert_eq!(warm_up_backoff(4).as_secs(), 900);
        assert_eq!(warm_up_backoff(20).as_secs(), 900);
    }
}
