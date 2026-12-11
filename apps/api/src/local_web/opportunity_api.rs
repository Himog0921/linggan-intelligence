//! Opportunity v2 HTTP routes. They never start a worker, model or collection.
mod v2;

use super::{LocalWebState, comment_study, local_read_json_error};
use axum::{
    Extension, Json, Router,
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{any, get},
};
use serde_json::{Value, json};
use std::sync::Arc;
use subtle::ConstantTimeEq;
use uuid::Uuid;

#[derive(Clone)]
struct OpportunityAccess {
    enabled: bool,
    cursor_key: [u8; 32],
}

impl OpportunityAccess {
    fn new(enabled: bool) -> Self {
        let mut cursor_key = [0_u8; 32];
        cursor_key[..16].copy_from_slice(Uuid::new_v4().as_bytes());
        cursor_key[16..].copy_from_slice(Uuid::new_v4().as_bytes());
        Self {
            enabled,
            cursor_key,
        }
    }

    fn signature(&self, token: &str) -> String {
        linggan_evidence::hmac_sha256_hex(
            &self.cursor_key,
            format!("opportunity-page-v1:{token}").as_bytes(),
        )
    }

    fn sign(&self, token: &str) -> String {
        format!("{token}.{}", self.signature(token))
    }

    fn verify(&self, value: &str) -> Result<String, ()> {
        let (token, supplied) = value.split_once('.').ok_or(())?;
        if token.is_empty() || token.len() > 2048 || supplied.len() != 64 {
            return Err(());
        }
        let expected = self.signature(token);
        if !bool::from(expected.as_bytes().ct_eq(supplied.as_bytes())) {
            return Err(());
        }
        Ok(token.to_owned())
    }
}

pub(super) fn routes(enabled: bool) -> Router<LocalWebState> {
    let access = Arc::new(OpportunityAccess::new(enabled));
    Router::new()
        .route("/api/local/opportunity/status", get(status))
        .merge(v2::routes(enabled))
        .route("/api/local/opportunity/{*rest}", any(not_found))
        .layer(Extension(access))
        .layer(middleware::from_fn(
            comment_study::local_comment_study_guard,
        ))
}

async fn status(Extension(access): Extension<Arc<OpportunityAccess>>) -> Json<Value> {
    Json(json!({"enabled": access.enabled}))
}

async fn not_found(Extension(access): Extension<Arc<OpportunityAccess>>) -> Response {
    if !access.enabled {
        return local_read_json_error(StatusCode::NOT_FOUND, "opportunity_card_disabled");
    }
    local_read_json_error(StatusCode::NOT_FOUND, "opportunity_not_found")
}

fn reply(access: &OpportunityAccess, mut value: Value) -> Response {
    if let Some(token) = value.pointer("/page/nextCursor").and_then(Value::as_str) {
        let signed = access.sign(token);
        value["page"]["nextCursor"] = json!(signed);
    }
    Json(value).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_web::LocalDatabaseState;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use std::collections::BTreeSet;
    use tower::ServiceExt;

    fn app(enabled: bool) -> Router {
        routes(enabled).with_state(LocalWebState {
            database: LocalDatabaseState::NotConfigured,
            active_media_sessions: Arc::new(tokio::sync::Mutex::new(BTreeSet::new())),
            account_digest_key: None,
        })
    }

    async fn call(app: Router, method: &str, uri: &str) -> (StatusCode, Value) {
        let response = app
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("Host", "127.0.0.1:3001")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn disabled_routes_and_status_are_independent_of_database() {
        let app = app(false);
        assert_eq!(
            call(app.clone(), "GET", "/api/local/opportunity/status").await,
            (StatusCode::OK, json!({"enabled": false}))
        );
        for uri in [
            "/api/local/opportunity/domains/not-a-uuid/opportunities",
            "/api/local/opportunity/problems/not-a-uuid/card",
            "/api/local/opportunity/not-a-route",
        ] {
            let (status, body) = call(app.clone(), "GET", uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
            assert_eq!(body["code"], "opportunity_card_disabled");
        }
    }

    #[tokio::test]
    async fn enabled_status_and_retired_v1_routes_return_not_found() {
        let app = app(true);
        assert_eq!(
            call(app.clone(), "GET", "/api/local/opportunity/status").await,
            (StatusCode::OK, json!({"enabled": true}))
        );
        let (status, body) = call(
            app,
            "GET",
            "/api/local/opportunity/domains/00000000-0000-4000-8000-000000000001/opportunities",
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "opportunity_not_found");
    }

    #[test]
    fn cursor_signature_rejects_changed_or_other_process_tokens() {
        let access = OpportunityAccess::new(true);
        let token = access.sign("synthetic-page");
        assert_eq!(access.verify(&token).unwrap(), "synthetic-page");
        assert!(
            access
                .verify(&token.replace("synthetic", "changed"))
                .is_err()
        );
        assert!(OpportunityAccess::new(true).verify(&token).is_err());
    }
}
