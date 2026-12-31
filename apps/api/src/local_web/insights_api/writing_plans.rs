//! Authenticated private writing routes. The research projection is rechecked on every read.
use super::{Failure, Reply, Viewer, research::response};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, put},
};
use linggan_intelligence::insights::research::{read::ReadError, writing_plans};
use serde_json::json;
use uuid::Uuid;

fn writing_response(value: impl serde::Serialize) -> Reply {
    let value = serde_json::to_value(value).map_err(|error| {
        eprintln!("writing plan serialization failed: {error}");
        Failure(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "写案暂时无法读取，请稍后重试。",
        )
    })?;
    response(value)
}

// Marks a sanitized writing error that already follows the public contract.
#[derive(Clone, Copy)]
pub(super) struct BindingErrorResponse;

fn saved(value: Result<writing_plans::Detail, ReadError>) -> Reply {
    let (status, code, message, details) = match value {
        Ok(detail) => return writing_response(detail),
        Err(ReadError::InvalidMaterialBinding {
            material_id,
            index,
            field,
        }) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_material_binding",
            "写案材料的来源、用途或关联内容无效。",
            json!({ "material_id": material_id, "index": index, "field": field }),
        ),
        Err(ReadError::WritingVersionChanged { current_revision }) => (
            StatusCode::CONFLICT,
            "version_changed",
            "写案已有更新，请查看最新版本后再保存。",
            json!({ "current_revision": current_revision }),
        ),
        Err(ReadError::Invalid) => {
            return Err(Failure(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_writing_plan",
                "请检查写案题名、材料、段落、备注和画布位置。",
            ));
        }
        Err(error) => return Err(error.into()),
    };
    let mut response = (
        status,
        Json(json!({
            "code": code, "message": message, "retryable": false,
            "request_ref": Uuid::new_v4(), "details": details,
        })),
    )
        .into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("private, no-store"),
    );
    response.extensions_mut().insert(BindingErrorResponse);
    Ok(response)
}

fn input<T>(value: Result<Json<T>, JsonRejection>) -> Result<T, Failure> {
    value.map(|Json(value)| value).map_err(|error| {
        Failure(
            error.status(),
            "invalid_writing_plan",
            "请检查写案文档和材料关联。",
        )
    })
}

pub(super) fn routes() -> Router<super::LocalWebState> {
    Router::new()
        .route(
            "/api/insights/writing-assets",
            get(assets).post(change_assets),
        )
        .route("/api/insights/writing-handoffs", get(handoffs))
        .route("/api/insights/writing-plans", get(list).post(create))
        .route("/api/insights/writing-plans/{id}", get(read).put(save))
        .route(
            "/api/insights/writing-plans/{id}/visibility",
            put(set_visibility),
        )
}

async fn assets(
    Extension(viewer): Extension<Viewer>,
    Query(search): Query<writing_plans::assets::Search>,
) -> Reply {
    let items = writing_plans::assets::list(&viewer, search).await?;
    response(json!({ "items": items }))
}

async fn change_assets(
    Extension(viewer): Extension<Viewer>,
    Json(command): Json<writing_plans::assets::Command>,
) -> Reply {
    let items = writing_plans::assets::change(&viewer, command).await?;
    response(json!({ "items": items }))
}

async fn handoffs(
    Extension(viewer): Extension<Viewer>,
    Query(input): Query<writing_plans::HandoffSearch>,
) -> Reply {
    let items = writing_plans::handoffs(&viewer, input).await?;
    response(json!({ "items": items }))
}

async fn list(
    Extension(viewer): Extension<Viewer>,
    Query(input): Query<writing_plans::Search>,
) -> Reply {
    writing_response(writing_plans::list(&viewer, input).await?)
}

async fn create(
    Extension(viewer): Extension<Viewer>,
    payload: Result<Json<writing_plans::Create>, JsonRejection>,
) -> Reply {
    saved(writing_plans::create(&viewer, input(payload)?).await)
}

async fn read(Extension(viewer): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    writing_response(writing_plans::get(&viewer, id).await?)
}

async fn save(
    Extension(viewer): Extension<Viewer>,
    Path(id): Path<Uuid>,
    payload: Result<Json<writing_plans::Save>, JsonRejection>,
) -> Reply {
    saved(writing_plans::put(&viewer, id, input(payload)?).await)
}

async fn set_visibility(
    Extension(viewer): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(input): Json<writing_plans::Visibility>,
) -> Reply {
    let removed = writing_plans::set_visibility(&viewer, id, input).await?;
    response(json!({ "plan_ref": id, "removed": removed }))
}
