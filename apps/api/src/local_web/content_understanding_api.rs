use super::{LocalDatabaseState, LocalWebState};
use axum::{
    Json, Router,
    extract::{Query, State},
    response::Response,
    routing::get,
};
use linggan_intelligence::ai_foundation::{content_understanding as owner, store::FoundationError};
use serde::Deserialize;
use uuid::Uuid;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/api/local/content-understanding/latest", get(latest))
        .route(
            "/api/local/content-understanding/requests/{request}",
            get(request_read),
        )
        .route("/api/local/content-understanding/automation", get(automation_read))
        .layer(axum::middleware::from_fn(
            super::comment_study::local_comment_study_guard,
        ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DomainQuery {
    domain_ref: Uuid,
}
async fn automation_read(State(s): State<LocalWebState>, Query(q): Query<DomainQuery>) -> Response {
    let LocalDatabaseState::Ready(db) = &s.database else {
        return unavailable();
    };
    super::ai_settings::respond(owner::read_automation(db, q.domain_ref).await)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    domain_ref: Uuid,
    work_ref: Uuid,
}
fn unavailable() -> Response {
    super::ai_settings::respond::<serde_json::Value>(Err(FoundationError::ConfigurationIncomplete))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadSelection {
    domain_ref: Uuid,
    work_ref: Uuid,
    as_of: Option<String>,
}
async fn request_read(
    State(s): State<LocalWebState>,
    headers: axum::http::HeaderMap,
    axum::extract::Path(request): axum::extract::Path<Uuid>,
    Query(q): Query<Selection>,
) -> Response {
    let db =
        match super::note_jobs::access(&s, &headers, super::note_jobs::Scope::Domain(q.domain_ref))
            .await
        {
            Ok((db, _)) => db,
            Err(e) => return e,
        };
    super::ai_settings::respond(
        owner::read_request(db, q.domain_ref, q.work_ref, None, Some(request)).await,
    )
}
async fn latest(State(s): State<LocalWebState>, Query(q): Query<ReadSelection>) -> Response {
    let LocalDatabaseState::Ready(db) = &s.database else {
        return unavailable();
    };
    super::ai_settings::respond(
        owner::latest(db, q.domain_ref, q.work_ref, q.as_of.as_deref()).await,
    )
}
