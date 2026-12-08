//! HTTP boundary for opportunity v2.
mod commands;
use super::{LocalWebState, OpportunityAccess, local_read_json_error, reply};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, Request, State, rejection::QueryRejection},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use linggan_intelligence::opportunity::v2_read::{
    CommentQuery, PageQuery, ReadError, read_comments, read_detail, read_week, read_works,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone)]
struct Gate {
    v1: bool,
    v2: bool,
    signing: OpportunityAccess,
}

pub(super) fn routes(v1: bool, v2: bool) -> Router<LocalWebState> {
    let gate = Arc::new(Gate {
        v1,
        v2,
        signing: OpportunityAccess::new(v1 && v2),
    });
    let protected = Router::new()
        .route(
            "/api/local/opportunity/v2/domains/{domain}/weeks/{week}",
            get(week),
        )
        .route(
            "/api/local/opportunity/v2/domains/{domain}/problems/{problem}",
            get(detail),
        )
        .route(
            "/api/local/opportunity/v2/domains/{domain}/problems/{problem}/comments",
            get(comments),
        )
        .route(
            "/api/local/opportunity/v2/domains/{domain}/problems/{problem}/works",
            get(works),
        )
        .merge(commands::routes())
        .layer(middleware::from_fn_with_state(gate.clone(), guard));
    Router::new()
        .route("/api/local/opportunity/v2/status", get(status))
        .merge(protected)
        .layer(Extension(gate))
}

async fn guard(State(gate): State<Arc<Gate>>, request: Request, next: Next) -> Response {
    if !gate.v1 {
        return local_read_json_error(StatusCode::NOT_FOUND, "opportunity_card_disabled");
    }
    if !gate.v2 {
        return local_read_json_error(StatusCode::NOT_FOUND, "opportunity_v2_disabled");
    }
    next.run(request).await
}

async fn status(Extension(gate): Extension<Arc<Gate>>) -> Json<Value> {
    Json(json!({"enabled":gate.v1 && gate.v2}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyQuery {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DetailQuery {
    week: Option<String>,
}

fn failure(error: ReadError) -> Response {
    let (status, code) = match error {
        ReadError::Week => (StatusCode::BAD_REQUEST, "week_invalid"),
        ReadError::Query => (StatusCode::BAD_REQUEST, "query_invalid"),
        ReadError::Cursor => (StatusCode::BAD_REQUEST, "invalid_cursor"),
        ReadError::Domain => (StatusCode::NOT_FOUND, "domain_not_found"),
        ReadError::Problem => (StatusCode::NOT_FOUND, "problem_not_found"),
        ReadError::Snapshot => (
            StatusCode::SERVICE_UNAVAILABLE,
            "opportunity_snapshot_unavailable",
        ),
        ReadError::Database(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "opportunity_read_database_unavailable",
        ),
        ReadError::InvalidSnapshot(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "opportunity_read_snapshot_invalid",
        ),
    };
    local_read_json_error(status, code)
}

fn respond(gate: &Gate, result: Result<Value, ReadError>) -> Response {
    match result {
        Ok(value) => reply(&gate.signing, Ok(value)),
        Err(error) => failure(error),
    }
}

fn no_database() -> Response {
    local_read_json_error(StatusCode::SERVICE_UNAVAILABLE, "read_model_not_connected")
}

fn parse_path(path: (String, String)) -> Result<(Uuid, Uuid), ReadError> {
    Ok((
        Uuid::parse_str(&path.0).map_err(|_| ReadError::Domain)?,
        Uuid::parse_str(&path.1).map_err(|_| ReadError::Problem)?,
    ))
}

fn verify(gate: &Gate, cursor: &mut Option<String>) -> Result<(), ReadError> {
    if let Some(token) = cursor.take() {
        *cursor = Some(gate.signing.verify(&token).map_err(|_| ReadError::Cursor)?);
    }
    Ok(())
}

async fn week(
    State(state): State<LocalWebState>,
    Extension(gate): Extension<Arc<Gate>>,
    Path((domain, week)): Path<(String, String)>,
    query: Result<Query<EmptyQuery>, QueryRejection>,
) -> Response {
    if query.is_err() {
        return failure(ReadError::Query);
    }
    let Ok(domain) = Uuid::parse_str(&domain) else {
        return failure(ReadError::Domain);
    };
    let Some(db) = state.database.database() else {
        return no_database();
    };
    respond(&gate, read_week(db, domain, &week).await)
}

async fn detail(
    State(state): State<LocalWebState>,
    Extension(gate): Extension<Arc<Gate>>,
    Path(path): Path<(String, String)>,
    query: Result<Query<DetailQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(query)) = query else {
        return failure(ReadError::Query);
    };
    let (domain, problem) = match parse_path(path) {
        Ok(ids) => ids,
        Err(e) => return failure(e),
    };
    let Some(db) = state.database.database() else {
        return no_database();
    };
    respond(
        &gate,
        read_detail(
            db,
            domain,
            problem,
            query.week.as_deref().unwrap_or("current"),
        )
        .await,
    )
}

async fn comments(
    State(state): State<LocalWebState>,
    Extension(gate): Extension<Arc<Gate>>,
    Path(path): Path<(String, String)>,
    query: Result<Query<CommentQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(mut query)) = query else {
        return failure(ReadError::Query);
    };
    let (domain, problem) = match parse_path(path) {
        Ok(ids) => ids,
        Err(e) => return failure(e),
    };
    if let Err(error) = verify(&gate, &mut query.cursor) {
        return failure(error);
    }
    let Some(db) = state.database.database() else {
        return no_database();
    };
    respond(&gate, read_comments(db, domain, problem, &query).await)
}

async fn works(
    State(state): State<LocalWebState>,
    Extension(gate): Extension<Arc<Gate>>,
    Path(path): Path<(String, String)>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Response {
    let Ok(Query(mut query)) = query else {
        return failure(ReadError::Query);
    };
    let (domain, problem) = match parse_path(path) {
        Ok(ids) => ids,
        Err(e) => return failure(e),
    };
    if let Err(error) = verify(&gate, &mut query.cursor) {
        return failure(error);
    }
    let Some(db) = state.database.database() else {
        return no_database();
    };
    respond(&gate, read_works(db, domain, problem, &query).await)
}

#[cfg(test)]
mod tests;
