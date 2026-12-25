//! HTTP contracts exercised through the assembled router, including the outer host guard.
use super::*;
use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
};
use tower::ServiceExt;

async fn send(app: &Router, method: Method, path: &str) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, "localhost:3000")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn loopback_routes_preserve_methods_redirects_and_no_database_responses() {
    let app = app();
    for (path, location) in [
        ("/", "/login"),
        ("/corpus", "/corpus/evidence"),
        ("/collection", "/collection/targets"),
    ] {
        let response = send(&app, Method::GET, path).await;
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT, "{path}");
        assert_eq!(response.headers()[header::LOCATION], location);
    }
    for (method, path, expected) in [
        (
            Method::POST,
            "/api/local/discovery-packages",
            json!({"admission":"not_accepted","code":"ingress_not_connected"}),
        ),
        (
            Method::POST,
            "/api/local/producer/tasks",
            json!({"delivery":"not_acknowledged","code":"producer_not_connected"}),
        ),
        (
            Method::PATCH,
            "/api/local/producer/media-uploads/invalid/chunks",
            json!({"delivery":"not_acknowledged","code":"producer_not_connected"}),
        ),
    ] {
        let response = send(&app, method, path).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            expected,
            "{path}"
        );
        assert_eq!(
            send(&app, Method::GET, path).await.status(),
            StatusCode::METHOD_NOT_ALLOWED,
            "{path}"
        );
    }
    assert_eq!(
        send(&app, Method::POST, "/health").await.status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
    assert_eq!(
        send(&app, Method::GET, "/ui-assets/private.sql")
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn public_requests_cannot_reach_machine_handlers_even_with_matching_origin() {
    let app = router_with_public_access(
        LocalWebState::new(LocalDatabaseState::NotConfigured, None),
        public_access::PublicAccess::parse("https://team.example.org").unwrap(),
    );
    for (method, path) in [
        (Method::GET, "/health"),
        (Method::POST, "/api/local/producer/tasks"),
        (Method::POST, "/api/local/collection/authorizations"),
        (Method::POST, "/api/local/stations/claims"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header(header::HOST, "team.example.org")
                    .header(header::ORIGIN, "https://team.example.org")
                    .header("x-forwarded-proto", "https")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
    }
}
