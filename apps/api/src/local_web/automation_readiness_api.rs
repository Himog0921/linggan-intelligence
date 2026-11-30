//! Read-only unattended-pipeline readiness: live signals plus recent recorded transitions.
//!
//! It evaluates on request, so a stopped evaluator host still shows here. It never writes the
//! ledger, never notifies and never starts collection or model work. Same origin guard and
//! no-store as the other local reads.
use super::LocalWebState;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};

pub(super) const PATH: &str = "/api/local/automation/readiness";
/// Recent transitions returned with the live signals.
const TRANSITION_LIMIT: i64 = 50;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route(PATH, get(read))
        .layer(middleware::from_fn(
            super::comment_study::local_comment_study_guard,
        ))
}

async fn read(State(state): State<LocalWebState>) -> Response {
    let Some(database) = state.database.database() else {
        return super::local_read_json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "read_model_not_connected",
        );
    };
    Json(
        linggan_intelligence::automation_readiness::read_report(
            database,
            &linggan_intelligence::automation_readiness::EvaluationContext::from_environment(),
            TRANSITION_LIMIT,
        )
        .await,
    )
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, header},
    };
    use serde_json::{Value, json};
    use tower::ServiceExt;

    async fn call(method: Method, host: &str, extra: &[(&str, &str)]) -> Response {
        let mut request = Request::builder()
            .method(method)
            .uri(PATH)
            .header(header::HOST, host);
        for (name, value) in extra {
            request = request.header(*name, *value);
        }
        super::super::app()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    async fn body_json(response: Response) -> Value {
        serde_json::from_slice(&to_bytes(response.into_body(), 1 << 20).await.unwrap()).unwrap()
    }

    #[tokio::test]
    async fn without_a_database_the_read_is_unavailable_and_not_cached() {
        let response = call(Method::GET, "127.0.0.1:3001", &[]).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            body_json(response).await,
            json!({"operation": "local_read", "outcome": "unavailable", "code": "read_model_not_connected"})
        );
    }

    #[tokio::test]
    async fn only_the_local_origin_may_read_it() {
        for (host, extra) in [
            ("evil.example:3001", vec![]),
            ("127.0.0.1:3001", vec![("sec-fetch-site", "cross-site")]),
            (
                "127.0.0.1:3001",
                vec![("origin", "http://evil.example:3001")],
            ),
        ] {
            let response = call(Method::GET, host, &extra).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{host} {extra:?}");
        }
    }

    #[tokio::test]
    async fn the_readiness_view_has_no_write_verbs() {
        for method in [Method::POST, Method::PUT, Method::DELETE] {
            let response = call(method, "127.0.0.1:3001", &[]).await;
            assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        }
    }
}
