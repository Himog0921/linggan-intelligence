//! Admin-only HTTP endpoints for per-domain topic pool policy and manual topic seeds.

use super::{LocalWebState, local_read_json_error};
use crate::local_web::ops_auth;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use linggan_intelligence::opportunity::{
    ManualSeedInput, TopicPoolError, TopicPoolPolicy, TopicPoolPolicyUpdate, list_manual_seeds_in,
    refresh_topic_pool_candidates, save_policy_in, submit_manual_seed_in, withdraw_manual_seed_in,
};
use linggan_storage_postgres::Database;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route(
            "/api/local/opportunity/v2/domains/{domain}/policy",
            get(get_policy).put(put_policy),
        )
        .route(
            "/api/local/opportunity/v2/domains/{domain}/manual-seeds",
            get(list_manual_seeds).post(create_manual_seed),
        )
        .route(
            "/api/local/opportunity/v2/domains/{domain}/manual-seeds/{seed}",
            delete(delete_manual_seed),
        )
        .route(
            "/api/local/opportunity/v2/domains/{domain}/candidates/refresh",
            post(retry_candidate_refresh),
        )
        .layer(DefaultBodyLimit::max(32 * 1024))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WithdrawManualSeedBody {
    reason: Option<String>,
}

fn reject(status: StatusCode, code: &'static str) -> Response {
    local_read_json_error(status, code)
}

async fn require_admin(
    state: &LocalWebState,
    headers: &HeaderMap,
) -> Result<ops_auth::AuthenticatedMember, Response> {
    let member = match ops_auth::current_member(state, headers).await {
        Ok(m) => m,
        Err(response) if response.status() == StatusCode::UNAUTHORIZED => {
            return Err(reject(StatusCode::UNAUTHORIZED, "not_authenticated"));
        }
        Err(response) => return Err(response),
    };
    if member.role != "admin" {
        return Err(reject(StatusCode::FORBIDDEN, "ops_auth_forbidden"));
    }
    Ok(member)
}

fn map_pool_error(error: TopicPoolError) -> Response {
    match error {
        TopicPoolError::InvalidPolicy(_) => reject(StatusCode::UNPROCESSABLE_ENTITY, "policy_invalid"),
        TopicPoolError::InvalidManualSeed(_) => {
            reject(StatusCode::UNPROCESSABLE_ENTITY, "manual_seed_invalid")
        }
        TopicPoolError::ManualSeedWeekClosed => {
            reject(StatusCode::UNPROCESSABLE_ENTITY, "manual_seed_week_closed")
        }
        TopicPoolError::ManualSeedNotFound => {
            reject(StatusCode::NOT_FOUND, "manual_seed_not_found")
        }
        TopicPoolError::ManualSeedAlreadyWithdrawn => {
            reject(StatusCode::CONFLICT, "manual_seed_already_withdrawn")
        }
        TopicPoolError::DomainNotFound => reject(StatusCode::NOT_FOUND, "domain_not_found"),
        TopicPoolError::Database(_) | TopicPoolError::Creation(_) => reject(
            StatusCode::SERVICE_UNAVAILABLE,
            "topic_pool_admin_unavailable",
        ),
    }
}

async fn admin_domain<'a>(
    state: &'a LocalWebState,
    headers: &HeaderMap,
    domain: &str,
) -> Result<(&'a Database, Uuid), Response> {
    require_admin(state, headers).await?;
    let domain =
        Uuid::parse_str(domain).map_err(|_| reject(StatusCode::NOT_FOUND, "domain_not_found"))?;
    let db = state
        .database
        .database()
        .ok_or_else(|| reject(StatusCode::SERVICE_UNAVAILABLE, "read_model_not_connected"))?;
    let active: Result<bool, _> = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM observation_domain WHERE domain_ref=$1 AND status='active')",
    )
    .bind(domain)
    .fetch_one(db.pool())
    .await;
    match active {
        Ok(true) => Ok((db, domain)),
        Ok(false) => Err(reject(StatusCode::NOT_FOUND, "domain_not_found")),
        Err(_) => Err(reject(
            StatusCode::SERVICE_UNAVAILABLE,
            "topic_pool_admin_unavailable",
        )),
    }
}

// The admin change has already committed. Only the candidate snapshot can be retried.
async fn candidate_refresh(db: &Database, domain: Uuid) -> &'static str {
    match refresh_topic_pool_candidates(db, domain).await {
        Ok(result) if result.changed => "updated",
        Ok(_) => "unchanged",
        Err(_) => "failed",
    }
}

async fn retry_candidate_refresh(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(domain): Path<String>,
) -> Result<Json<serde_json::Value>, Response> {
    let (db, domain) = admin_domain(&state, &headers, &domain).await?;
    let refresh = candidate_refresh(db, domain).await;
    if refresh == "failed" {
        return Err(reject(
            StatusCode::SERVICE_UNAVAILABLE,
            "candidate_refresh_failed",
        ));
    }
    Ok(Json(json!({ "candidateRefresh": refresh })))
}

async fn get_policy(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(domain): Path<String>,
) -> Response {
    let (db, domain) = match admin_domain(&state, &headers, &domain).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    match TopicPoolPolicy::load(db, domain).await {
        Ok(policy) => Json(json!({ "domainRef": domain, "policy": policy })).into_response(),
        Err(_) => reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable"),
    }
}

async fn lock_active_admin(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    member: &ops_auth::AuthenticatedMember,
) -> Result<(), Response> {
    match ops_auth::lock_active_member(tx, member).await {
        Ok(true) => {}
        Ok(false) => return Err(reject(StatusCode::UNAUTHORIZED, "not_authenticated")),
        Err(_) => return Err(reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable")),
    }
    let is_admin: bool = sqlx::query_scalar(
        "SELECT role = 'admin' FROM linggan_ops_member WHERE member_ref = $1",
    )
    .bind(member.member_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable"))?
    .unwrap_or(false);
    if !is_admin {
        return Err(reject(StatusCode::FORBIDDEN, "ops_auth_forbidden"));
    }
    Ok(())
}

async fn put_policy(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(domain): Path<String>,
    input: Result<Json<TopicPoolPolicyUpdate>, JsonRejection>,
) -> Response {
    let member = match require_admin(&state, &headers).await {
        Ok(m) => m,
        Err(response) => return response,
    };
    let Ok(domain) = Uuid::parse_str(&domain) else {
        return reject(StatusCode::NOT_FOUND, "domain_not_found");
    };
    let Ok(Json(input)) = input else {
        return reject(StatusCode::BAD_REQUEST, "query_invalid");
    };
    let Some(db) = state.database.database() else {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "read_model_not_connected");
    };
    let Ok(mut tx) = db.pool().begin().await else {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable");
    };
    if let Err(response) = lock_active_admin(&mut tx, &member).await {
        return response;
    }
    let saved = match save_policy_in(&mut tx, domain, Some(member.member_ref), &input).await {
        Ok(policy) => policy,
        Err(error) => return map_pool_error(error),
    };
    if tx.commit().await.is_err() {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable");
    }
    let refresh = candidate_refresh(db, domain).await;
    Json(json!({ "domainRef": domain, "policy": saved, "candidateRefresh": refresh }))
        .into_response()
}

async fn list_manual_seeds(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(domain): Path<String>,
) -> Response {
    if let Err(response) = require_admin(&state, &headers).await {
        return response;
    }
    let Ok(domain) = Uuid::parse_str(&domain) else {
        return reject(StatusCode::NOT_FOUND, "domain_not_found");
    };
    let Some(db) = state.database.database() else {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "read_model_not_connected");
    };
    let Ok(mut tx) = db.pool().begin().await else {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable");
    };
    let active: bool = match sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM observation_domain WHERE domain_ref=$1 AND status='active')",
    )
    .bind(domain)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(v) => v,
        Err(_) => return reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable"),
    };
    if !active {
        return reject(StatusCode::NOT_FOUND, "domain_not_found");
    }
    match list_manual_seeds_in(&mut tx, domain).await {
        Ok(items) => {
            let _ = tx.commit().await;
            Json(json!({ "domainRef": domain, "items": items })).into_response()
        }
        Err(_) => reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable"),
    }
}

async fn create_manual_seed(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(domain): Path<String>,
    input: Result<Json<ManualSeedInput>, JsonRejection>,
) -> Response {
    let member = match require_admin(&state, &headers).await {
        Ok(m) => m,
        Err(response) => return response,
    };
    let Ok(domain) = Uuid::parse_str(&domain) else {
        return reject(StatusCode::NOT_FOUND, "domain_not_found");
    };
    let Ok(Json(input)) = input else {
        return reject(StatusCode::BAD_REQUEST, "query_invalid");
    };
    let Some(db) = state.database.database() else {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "read_model_not_connected");
    };
    let Ok(mut tx) = db.pool().begin().await else {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable");
    };
    if let Err(response) = lock_active_admin(&mut tx, &member).await {
        return response;
    }
    let (created, placement) =
        match submit_manual_seed_in(&mut tx, domain, member.member_ref, &input).await {
            Ok(record) => record,
            Err(error) => return map_pool_error(error),
        };
    if tx.commit().await.is_err() {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable");
    }
    let refresh = candidate_refresh(db, domain).await;
    (
        StatusCode::CREATED,
        Json(json!({ "item": created, "placement": placement, "candidateRefresh": refresh })),
    )
        .into_response()
}

async fn delete_manual_seed(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path((domain, seed)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let member = match require_admin(&state, &headers).await {
        Ok(m) => m,
        Err(response) => return response,
    };
    let Ok(domain) = Uuid::parse_str(&domain) else {
        return reject(StatusCode::NOT_FOUND, "domain_not_found");
    };
    let Ok(seed) = Uuid::parse_str(&seed) else {
        return reject(StatusCode::NOT_FOUND, "manual_seed_not_found");
    };
    let parsed_body = if body.is_empty() {
        WithdrawManualSeedBody::default()
    } else {
        match serde_json::from_slice::<WithdrawManualSeedBody>(&body) {
            Ok(parsed) => parsed,
            Err(_) => return reject(StatusCode::BAD_REQUEST, "query_invalid"),
        }
    };
    let Some(db) = state.database.database() else {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "read_model_not_connected");
    };
    let Ok(mut tx) = db.pool().begin().await else {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable");
    };
    if let Err(response) = lock_active_admin(&mut tx, &member).await {
        return response;
    }
    let reason = parsed_body.reason.as_deref();
    if let Err(error) =
        withdraw_manual_seed_in(&mut tx, domain, seed, member.member_ref, reason).await
    {
        return map_pool_error(error);
    }
    if tx.commit().await.is_err() {
        return reject(StatusCode::SERVICE_UNAVAILABLE, "topic_pool_admin_unavailable");
    }
    let refresh = candidate_refresh(db, domain).await;
    Json(json!({ "seedRef": seed, "withdrawn": true, "candidateRefresh": refresh })).into_response()
}
