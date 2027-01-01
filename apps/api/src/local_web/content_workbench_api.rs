//! CONTENT-WORKBENCH-001 local authorship HTTP composition. Domain logic belongs to core.
use super::*;
use axum::{extract::DefaultBodyLimit, http::StatusCode};
use core::{WorkbenchError, types::*};
use linggan_intelligence::content_workbench as core;
use serde::Deserialize;
use uuid::Uuid;
pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route("/ops/api/creation/works", get(list).post(create))
        .route("/ops/api/creation/idea-boxes", get(ideas))
        .route("/ops/api/creation/requests/{id}", get(request_receipt))
        .route("/ops/api/creation/works/{id}", get(read))
        .route("/ops/api/creation/works/{id}/save", post(save))
        .route("/ops/api/creation/works/{id}/revisions", get(history))
        .route(
            "/ops/api/creation/works/{id}/revisions/{revision}",
            get(read_revision),
        )
        .route("/ops/api/creation/works/{id}/restore", post(restore))
        .route(
            "/ops/api/creation/works/{id}/experience-reset",
            post(reset_withdrawn),
        )
        .route("/ops/api/creation/works/{id}/place", post(place))
        .route("/ops/api/creation/sources/resolve", post(resolve_sources))
        .layer(DefaultBodyLimit::max(20 * 1024 * 1024))
        .layer(axum::middleware::from_fn(
            super::comment_study::local_comment_study_guard,
        ))
}
macro_rules! database {
    ($state:ident) => {
        match $state.database.database() {
            Some(db) => db,
            None => {
                return local_read_json_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "creation_not_connected",
                )
            }
        }
    };
}
async fn request_receipt(State(state): State<LocalWebState>, Path(id): Path<Uuid>) -> Response {
    reply(core::read_request(database!(state), id).await)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListQuery {
    domain_ref: Option<Uuid>,
}
async fn list(State(state): State<LocalWebState>, Query(q): Query<ListQuery>) -> Response {
    match core::list_works(database!(state), q.domain_ref).await {
        Ok(items) => Json(json!({"items":items})).into_response(),
        Err(e) => error(e),
    }
}
async fn ideas(State(state): State<LocalWebState>, Query(q): Query<ListQuery>) -> Response {
    let Some(domain) = q.domain_ref else {
        return error(WorkbenchError::Invalid("domainRef"));
    };
    match core::list_idea_boxes(database!(state), domain).await {
        Ok(items) => Json(json!({"items":items})).into_response(),
        Err(e) => error(e),
    }
}
async fn create(
    State(state): State<LocalWebState>,
    axum::Extension(member): axum::Extension<super::ops_auth::AuthenticatedMember>,
    Query(origin): Query<super::creation_members::WritingOriginQuery>,
    Json(r): Json<CreateRequest>,
) -> Response {
    let db = database!(state);
    let origin = match origin.resolve(db, &member, r.domain_ref).await {
        Ok(origin) => origin,
        Err(response) => return response,
    };
    let mut tx = match db.pool().begin().await {
        Ok(tx) => tx,
        Err(err) => return error(err.into()),
    };
    if let Err(response) = super::creation_members::require_active(&mut tx, &member).await {
        return response;
    }
    let result =
        core::create_work_with_origin_in(&mut tx, &r, Some(member.member_ref), origin).await;
    if result.is_ok()
        && let Err(err) = tx.commit().await
    {
        return error(err.into());
    }
    receipt(result)
}
async fn read(State(state): State<LocalWebState>, Path(id): Path<Uuid>) -> Response {
    reply(core::read_work(database!(state), id).await)
}
async fn save(
    State(state): State<LocalWebState>,
    Path(id): Path<Uuid>,
    Json(r): Json<SaveRequest>,
) -> Response {
    receipt(core::save(database!(state), id, &r).await)
}
async fn history(State(state): State<LocalWebState>, Path(id): Path<Uuid>) -> Response {
    match core::revision_index(database!(state), id).await {
        Ok(items) => Json(json!({"items":items})).into_response(),
        Err(e) => error(e),
    }
}
async fn read_revision(
    State(state): State<LocalWebState>,
    Path((work, revision)): Path<(Uuid, Uuid)>,
) -> Response {
    match core::revision(database!(state), work, revision).await {
        Ok(item) => Json(item).into_response(),
        Err(e) => error(e),
    }
}
async fn restore(
    State(state): State<LocalWebState>,
    Path(id): Path<Uuid>,
    Json(r): Json<RestoreRequest>,
) -> Response {
    receipt(core::restore(database!(state), id, &r).await)
}
async fn reset_withdrawn(
    State(state): State<LocalWebState>,
    Path(id): Path<Uuid>,
    Json(r): Json<ResetWithdrawnRequest>,
) -> Response {
    receipt(core::reset_withdrawn(database!(state), id, &r).await)
}
async fn place(
    State(state): State<LocalWebState>,
    Path(id): Path<Uuid>,
    Json(r): Json<PlaceRequest>,
) -> Response {
    receipt(core::place(database!(state), id, &r).await)
}
async fn resolve_sources(
    State(state): State<LocalWebState>,
    Json(q): Json<linggan_intelligence::content_workbench_sources::materials::ResolveRequest>,
) -> Response {
    use linggan_intelligence::content_workbench_sources as sources;
    let Some(db) = state.database.database() else {
        return local_read_json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "read_model_not_connected",
        );
    };
    match sources::materials::resolve(db, &q).await {
        Ok(value) => Json(value).into_response(),
        Err(err) => local_read_json_error(
            match err {
                sources::SourceError::Invalid => StatusCode::BAD_REQUEST,
                sources::SourceError::Changed => StatusCode::CONFLICT,
                sources::SourceError::Restricted => StatusCode::FORBIDDEN,
                sources::SourceError::Unavailable => StatusCode::NOT_FOUND,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            },
            err.code(),
        ),
    }
}
fn reply<T: serde::Serialize>(r: Result<T, WorkbenchError>) -> Response {
    match r {
        Ok(r) => Json(r).into_response(),
        Err(e) => error(e),
    }
}
fn receipt(r: Result<SaveReceipt, WorkbenchError>) -> Response {
    match r {
        Ok(r) if r.outcome == "stale" => (
            StatusCode::CONFLICT,
            Json(json!({"error":{"code":"creation_stale"},"receipt":r})),
        )
            .into_response(),
        other => reply(other),
    }
}
pub(super) fn error(e: WorkbenchError) -> Response {
    let (status, code) = match e {
        WorkbenchError::Invalid("experience_withdrawal_requires_reset") => {
            (StatusCode::CONFLICT, "creation_experience_reset_required")
        }
        WorkbenchError::Invalid("experience_editor_reset_required") => (
            StatusCode::CONFLICT,
            "creation_experience_editor_reset_required",
        ),
        WorkbenchError::Invalid("idea_account_limit") => {
            (StatusCode::CONFLICT, "creation_idea_account_limit")
        }
        WorkbenchError::Invalid("writing_template_unavailable") => (
            StatusCode::CONFLICT,
            "creation_writing_template_unavailable",
        ),
        WorkbenchError::Invalid("writing_plan_changed") => {
            (StatusCode::CONFLICT, "creation_writing_plan_changed")
        }
        WorkbenchError::Invalid("idea_anchor") => (StatusCode::CONFLICT, "creation_idea_anchor"),
        WorkbenchError::Invalid("idea_not_found") => {
            (StatusCode::CONFLICT, "creation_idea_not_found")
        }
        WorkbenchError::Invalid(_) => (StatusCode::BAD_REQUEST, "creation_parameter_invalid"),
        WorkbenchError::NotFound => (StatusCode::NOT_FOUND, "creation_not_found"),
        WorkbenchError::RequestConflict => (StatusCode::CONFLICT, "creation_request_conflict"),
        WorkbenchError::Source => (StatusCode::CONFLICT, "creation_source_unavailable"),
        WorkbenchError::Incomplete => (StatusCode::CONFLICT, "creation_export_incomplete"),
        WorkbenchError::ExportConflict => (StatusCode::CONFLICT, "creation_export_conflict"),
        WorkbenchError::StorageNotConfigured => (
            StatusCode::SERVICE_UNAVAILABLE,
            "creation_storage_not_configured",
        ),
        WorkbenchError::LegacyReferenceUnavailable => (
            StatusCode::CONFLICT,
            "creation_legacy_reference_unavailable",
        ),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "creation_unavailable"),
    };
    local_read_json_error(status, code)
}
