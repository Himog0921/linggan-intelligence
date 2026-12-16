use super::{LocalDatabaseState, LocalWebState};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use linggan_intelligence::ai_foundation::{content_understanding as owner, store::FoundationError};
use serde::Deserialize;
use uuid::Uuid;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/api/local/content-understanding/preview", get(preview))
        .route("/api/local/content-understanding/latest", get(latest))
        .route(
            "/api/local/content-understanding/requests/{request}",
            get(request_read),
        )
        .route(
            "/api/local/content-understanding/deep/modes",
            get(deep_modes),
        )
        .route("/api/local/content-understanding", post(start))
        .route(
            "/api/local/content-understanding/automation",
            get(automation_read).post(automation_change),
        )
        .route("/api/local/content-understanding/deep", post(publish_deep))
        .route(
            "/api/local/content-understanding/deep/generate",
            post(generate_deep),
        )
        .layer(axum::middleware::from_fn(
            super::comment_study::local_comment_study_guard,
        ))
}

async fn publish_deep(
    State(s): State<LocalWebState>,
    Json(request): Json<owner::PublishDeep>,
) -> Response {
    let LocalDatabaseState::Ready(db) = &s.database else {
        return unavailable();
    };
    super::ai_settings::respond(owner::publish_deep(db, &request).await)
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
async fn automation_change(
    State(s): State<LocalWebState>,
    Json(request): Json<owner::AutomationChange>,
) -> Response {
    let LocalDatabaseState::Ready(db) = &s.database else {
        return unavailable();
    };
    super::ai_settings::respond(owner::change_automation(db, &request).await)
}
async fn deep_modes() -> Json<serde_json::Value> {
    Json(owner::deep_modes())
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
async fn preview(State(s): State<LocalWebState>, Query(q): Query<Selection>) -> Response {
    let LocalDatabaseState::Ready(db) = &s.database else {
        return unavailable();
    };
    super::ai_settings::respond(owner::preview(db, q.domain_ref, q.work_ref).await)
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
async fn start(State(s): State<LocalWebState>, Json(q): Json<owner::Start>) -> Response {
    let LocalDatabaseState::Ready(db) = &s.database else {
        return unavailable();
    };
    match owner::start(db, &q).await {
        Ok(value) => (StatusCode::ACCEPTED, Json(value)).into_response(),
        Err(error) => super::ai_settings::respond::<serde_json::Value>(Err(error)),
    }
}

async fn generate_deep(
    State(s): State<LocalWebState>,
    Json(request): Json<owner::GenerateDeep>,
) -> Response {
    let LocalDatabaseState::Ready(db) = &s.database else {
        return unavailable();
    };
    match owner::generate_deep(db, &request).await {
        Ok(value) => (StatusCode::ACCEPTED, Json(value)).into_response(),
        Err(error) => super::ai_settings::respond::<serde_json::Value>(Err(error)),
    }
}
