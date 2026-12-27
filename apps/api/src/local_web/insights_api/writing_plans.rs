//! Authenticated private writing routes. The research projection is rechecked on every read.
use super::{Failure, Reply, Viewer, research::response};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query},
    routing::get,
};
use linggan_intelligence::insights::research::writing_plans;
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

pub(super) fn routes() -> Router<super::LocalWebState> {
    Router::new()
        .route("/api/insights/writing-plans", get(list).post(create))
        .route("/api/insights/writing-plans/{id}", get(read).put(save))
}

async fn list(
    Extension(viewer): Extension<Viewer>,
    Query(input): Query<writing_plans::Search>,
) -> Reply {
    writing_response(writing_plans::list(&viewer, input).await?)
}

async fn create(
    Extension(viewer): Extension<Viewer>,
    Json(input): Json<writing_plans::Create>,
) -> Reply {
    writing_response(writing_plans::create(&viewer, input).await?)
}

async fn read(Extension(viewer): Extension<Viewer>, Path(id): Path<Uuid>) -> Reply {
    writing_response(writing_plans::get(&viewer, id).await?)
}

async fn save(
    Extension(viewer): Extension<Viewer>,
    Path(id): Path<Uuid>,
    Json(input): Json<writing_plans::Save>,
) -> Reply {
    writing_response(writing_plans::put(&viewer, id, input).await?)
}
