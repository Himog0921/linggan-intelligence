//! OPS-AUTH-001: browser-only team identity.  This module deliberately does not touch producer
//! credentials, collection leases, or station protocol identities.
use super::*;
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use linggan_intelligence::ops_team::{
    self, INVITE_TTL_SECONDS, InvitationAcceptance, PasswordChange, Revocation, RosterRow,
    SESSION_TTL_SECONDS, TeamOutcome, persist_invitation,
};
pub(super) use linggan_intelligence::ops_team::{AuthenticatedMember, lock_active_member};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

mod access;
mod administration;
mod cli;
mod offboarding;
mod throttle;

const SESSION_COOKIE: &str = "linggan_ops_session";

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .merge(cli::routes())
        .route("/api/local/auth/login", post(login))
        .route("/api/local/auth/session", get(session))
        .route("/api/local/auth/logout", post(logout))
        .route("/api/local/auth/members", get(list_members))
        .route("/api/local/auth/password/change", post(change_password))
        .route(
            "/api/local/auth/members/{member_ref}/deactivate",
            post(offboarding::deactivate_member),
        )
        .route(
            "/api/local/auth/members/{member_ref}/offboarding-preview",
            get(offboarding::preview),
        )
        .route(
            "/api/local/auth/deactivations/{request_ref}",
            get(offboarding::receipt),
        )
        .route("/api/local/auth/invitations", post(create_invitation))
        .route(
            "/api/local/auth/invitations/{invite_ref}/revoke",
            post(revoke_invitation),
        )
        .route(
            "/api/local/auth/invitations/accept",
            post(accept_invitation),
        )
        .route(
            "/api/local/auth/members/{member_ref}/password-reset",
            post(administration::issue_password_reset),
        )
        .route(
            "/api/local/auth/password-reset/accept",
            post(administration::accept_password_reset),
        )
        .route(
            "/api/local/auth/members/{member_ref}/access",
            post(access::change_access),
        )
        .route(
            "/api/local/auth/members/{member_ref}/role",
            post(access::change_role),
        )
        .route(
            "/api/local/auth/members/{member_ref}/group",
            post(access::assign_group),
        )
        .route(
            "/api/local/auth/groups",
            get(administration::list_groups).post(administration::create_group),
        )
        .layer(middleware::from_fn(
            super::comment_study::local_comment_study_guard,
        ))
}

#[derive(Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct CreateInvitationRequest {
    email: String,
    #[serde(rename = "displayName")]
    display_name: String,
    role: String,
}

#[derive(Deserialize)]
struct AcceptInvitationRequest {
    token: String,
    password: String,
}

#[derive(Deserialize)]
struct ChangePasswordRequest {
    #[serde(rename = "currentPassword")]
    current_password: String,
    #[serde(rename = "newPassword")]
    new_password: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TeamMemberView {
    member_ref: Uuid,
    email: String,
    display_name: String,
    role: String,
    state: String,
    version: i64,
    current_account_count: i64,
    invitation_ref: Option<Uuid>,
    invitation_state: Option<String>,
    group_ref: Option<Uuid>,
    group_name: Option<String>,
    group_has_active_lead: Option<bool>,
    latest_deactivation_ref: Option<Uuid>,
    ops_test_member: bool,
}

async fn login(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> Response {
    let Some(database) = state.database.database() else {
        return auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable");
    };
    let email = normalize_email(&request.email);
    // The public guard only lets this header through from the configured tunnel host.
    let client = headers
        .get("cf-connecting-ip")
        .and_then(|value| value.to_str().ok());
    let throttle_keys = throttle::Keys::new(&email, client);
    if let Err(wait) = throttle::begin(&throttle_keys) {
        let mut response = auth_error(StatusCode::TOO_MANY_REQUESTS, "ops_auth_rate_limited");
        response.headers_mut().insert(
            header::RETRY_AFTER,
            HeaderValue::from(wait.as_secs().max(1)),
        );
        return response;
    }
    let token = new_session_token();
    let result: Result<Option<AuthenticatedMember>, ()> = async {
        // Verify without holding a connection or member lock during the expensive calculation.
        let hash = ops_team::login_hash(database, &email)
            .await
            .map_err(|_| ())?;
        let Some(hash) = hash else { return Ok(None) };
        if !password_matches_async(hash.clone(), request.password).await? {
            return Ok(None);
        }
        ops_team::login_verified(database, &email, hash, token_digest(&token))
            .await
            .map_err(|_| ())
    }
    .await;
    match result {
        Ok(Some(member)) => {
            throttle::record_success(&throttle_keys);
            with_session_cookie(
                Json(member_json(&member)).into_response(),
                &token,
                secure_cookie_required(&headers),
            )
        }
        // The reserved slot already counts this failure.
        Ok(None) => invalid_credentials(),
        Err(_) => {
            throttle::abandon(&throttle_keys);
            auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable")
        }
    }
}

async fn session(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    verified: Option<axum::Extension<AuthenticatedMember>>,
) -> Response {
    match current_member_or_request(&state, &headers, verified.as_deref()).await {
        Ok(member) => Json(member_json(&member)).into_response(),
        Err(response) => response,
    }
}

/// A management roster is deliberately separate from the active-member selector used by account
/// handover. It includes disabled/invited identities and versions, but never credential material.
fn team_member_view(row: RosterRow) -> TeamMemberView {
    let (
        member_ref,
        email,
        display_name,
        role,
        state,
        version,
        current_account_count,
        invitation_ref,
        invitation_state,
        group_ref,
        group_name,
        group_has_active_lead,
        latest_deactivation_ref,
        ops_test_member,
    ) = row;
    TeamMemberView {
        member_ref,
        email,
        display_name,
        role,
        state,
        version,
        current_account_count,
        invitation_ref,
        invitation_state,
        group_ref,
        group_name,
        group_has_active_lead,
        latest_deactivation_ref,
        ops_test_member,
    }
}

async fn list_members(State(state): State<LocalWebState>, headers: HeaderMap) -> Response {
    let actor = match current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    if actor.role != "admin" {
        return request_error(StatusCode::FORBIDDEN, "ops_auth_forbidden");
    }
    let Some(database) = state.database.database() else {
        return auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable");
    };

    let members = ops_team::roster(database).await;
    match members {
        Ok(rows) => {
            let members = rows.into_iter().map(team_member_view).collect::<Vec<_>>();
            management_json(
                StatusCode::OK,
                json!({"members":members,"actorMemberRef":actor.member_ref}),
            )
        }
        Err(_) => unavailable(),
    }
}

fn team_response(result: Result<TeamOutcome, sqlx::Error>) -> Response {
    match result {
        Ok(TeamOutcome::Applied(body)) => management_json(StatusCode::OK, body),
        Ok(TeamOutcome::Created(body)) => management_json(StatusCode::CREATED, body),
        Ok(TeamOutcome::Conflict(body)) => management_json(StatusCode::CONFLICT, body),
        Ok(TeamOutcome::Forbidden) => request_error(StatusCode::FORBIDDEN, "ops_auth_forbidden"),
        Ok(TeamOutcome::MemberNotFound) => {
            request_error(StatusCode::NOT_FOUND, "ops_member_not_found")
        }
        Err(_) => unavailable(),
    }
}

fn management_json(status: StatusCode, body: Value) -> Response {
    let mut response = (status, Json(body)).into_response();
    secure_headers(&mut response);
    response
}

fn unavailable() -> Response {
    auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable")
}

async fn revoke_invitation(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(invite_ref): Path<Uuid>,
) -> Response {
    let actor = match current_member(&state, &headers).await {
        Ok(member) if member.role == "admin" => member,
        Ok(_) => return request_error(StatusCode::FORBIDDEN, "ops_auth_forbidden"),
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    let (status, code) = match ops_team::revoke_invitation(database, &actor, invite_ref).await {
        Ok(Revocation::Forbidden) => (StatusCode::FORBIDDEN, "ops_auth_forbidden"),
        Ok(Revocation::Revoked) => (StatusCode::OK, "ops_invitation_revoked"),
        Ok(Revocation::NotPending) => (StatusCode::CONFLICT, "ops_invitation_no_longer_pending"),
        Err(_) => return unavailable(),
    };
    management_json(status, json!({"code":code}))
}

async fn logout(State(state): State<LocalWebState>, headers: HeaderMap) -> Response {
    if let Some(token) = session_token(&headers) {
        let Some(database) = state.database.database() else {
            return auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable");
        };
        let digest = token_digest(&token);
        if ops_team::logout(database, digest).await.is_err() {
            return auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable");
        }
    }
    clear_session_cookie(
        axum::http::StatusCode::NO_CONTENT.into_response(),
        secure_cookie_required(&headers),
    )
}

async fn change_password(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(request): Json<ChangePasswordRequest>,
) -> Response {
    let member = match current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    if !valid_password(&request.current_password) || !valid_password(&request.new_password) {
        return request_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ops_password_change_invalid",
        );
    }
    let Some(database) = state.database.database() else {
        return auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable");
    };
    let token = new_session_token();
    let result: Result<PasswordChange, ()> = async {
        let hash = ops_team::credential_hash(database, member.member_ref)
            .await
            .map_err(|_| ())?;
        let Some(hash) = hash else {
            return Ok(PasswordChange::InvalidCredentials);
        };
        if !password_matches_async(hash.clone(), request.current_password).await? {
            return Ok(PasswordChange::InvalidCredentials);
        }
        let password_hash = hash_password_async(request.new_password).await?;
        ops_team::change_password(
            database,
            member.member_ref,
            hash,
            password_hash,
            token_digest(&token),
        )
        .await
        .map_err(|_| ())
    }
    .await;
    match result {
        Ok(PasswordChange::Changed) => with_session_cookie(
            Json(member_json(&member)).into_response(),
            &token,
            secure_cookie_required(&headers),
        ),
        Ok(PasswordChange::InvalidCredentials) => invalid_credentials(),
        Err(()) => auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable"),
    }
}

async fn create_invitation(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(request): Json<CreateInvitationRequest>,
) -> Response {
    let member = match current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    if member.role != "admin" {
        return request_error(StatusCode::FORBIDDEN, "ops_auth_forbidden");
    }
    let Some(database) = state.database.database() else {
        return auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable");
    };
    let email = normalize_email(&request.email);
    let display_name = request.display_name.trim();
    if !valid_email(&email)
        || display_name.is_empty()
        || display_name.len() > 160
        || !matches!(request.role.as_str(), "admin" | "lead" | "operator")
    {
        return request_error(StatusCode::UNPROCESSABLE_ENTITY, "ops_invitation_invalid");
    }
    let token = new_session_token();
    let digest = token_digest(&token);
    let result = persist_invitation(
        database,
        &member,
        &email,
        display_name,
        &request.role,
        digest,
    )
    .await;
    match result {
        Ok(Some((invite_ref, member_ref))) => management_json(
            StatusCode::CREATED,
            json!({"invitation": {
                "ref": invite_ref,
                "memberRef": member_ref,
                "token": token,
                "expiresInSeconds": INVITE_TTL_SECONDS,
                "publicOrigin": public_origin(),
            }}),
        ),
        Ok(None) => request_error(StatusCode::CONFLICT, "ops_invitation_member_unavailable"),
        Err(_) => auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable"),
    }
}

async fn accept_invitation(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(request): Json<AcceptInvitationRequest>,
) -> Response {
    if request.token.len() != 64 || request.password.is_empty() {
        return request_error(StatusCode::UNPROCESSABLE_ENTITY, "ops_invitation_invalid");
    }
    let Some(database) = state.database.database() else {
        return auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable");
    };
    let Ok(password_hash) = hash_password_async(request.password).await else {
        return auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable");
    };
    let token = new_session_token();
    let digest = token_digest(&request.token);
    let result =
        ops_team::accept_invitation(database, digest, password_hash, token_digest(&token)).await;
    match result {
        Ok(InvitationAcceptance::Accepted(member_ref)) => with_session_cookie(
            Json(json!({ "member": { "ref": member_ref } })).into_response(),
            &token,
            secure_cookie_required(&headers),
        ),
        Ok(InvitationAcceptance::AlreadyAccepted) => {
            request_error(StatusCode::CONFLICT, "ops_invitation_already_accepted")
        }
        Ok(InvitationAcceptance::Gone) => {
            request_error(StatusCode::GONE, "ops_invitation_invalid_or_expired")
        }
        Err(_) => auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable"),
    }
}

/// Reuse the authenticated identity already verified by `public_access::guard` in this
/// exact HTTP request; never caches across requests and falls back to `current_member` on
/// loopback requests or protected writes.
pub(super) async fn current_member_or_request(
    state: &LocalWebState,
    headers: &HeaderMap,
    verified: Option<&AuthenticatedMember>,
) -> Result<AuthenticatedMember, Response> {
    if let Some(member) = verified {
        return Ok(member.clone());
    }
    current_member(state, headers).await
}

pub(super) async fn current_member(
    state: &LocalWebState,
    headers: &HeaderMap,
) -> Result<AuthenticatedMember, Response> {
    let Some(database) = state.database.database() else {
        return Err(auth_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "ops_auth_unavailable",
        ));
    };
    let Some(token) = session_token(headers) else {
        return Err(session_required());
    };
    let digest = token_digest(&token);
    ops_team::current_member(database, digest)
        .await
        .map_err(|_| auth_error(StatusCode::SERVICE_UNAVAILABLE, "ops_auth_unavailable"))?
        .ok_or_else(session_required)
}

/// The validated team entry configured for this process, if any.  Links handed to colleagues
/// must use it; a loopback origin in a copied link would not open on anyone else's computer.
pub(super) fn public_origin() -> Option<String> {
    std::env::var("LINGGAN_PUBLIC_ORIGIN")
        .ok()
        .filter(|value| super::public_access::PublicAccess::parse(value).is_ok())
}

fn normalize_email(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

async fn password_matches_async(hash: String, password: String) -> Result<bool, ()> {
    tokio::task::spawn_blocking(move || password_matches(&hash, &password))
        .await
        .map_err(|_| ())
}

async fn hash_password_async(password: String) -> Result<String, ()> {
    tokio::task::spawn_blocking(move || hash_password(&password).map_err(|_| ()))
        .await
        .map_err(|_| ())?
}

fn password_matches(password_hash: &str, password: &str) -> bool {
    if let Some(workbench_hash) = password_hash.strip_prefix("workbench-scrypt$") {
        return workbench_password_matches(workbench_hash, password);
    }
    let Ok(parsed) = PasswordHash::new(password_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Better Auth 1.6.9 stores `hex(salt):hex(scrypt(N=16384,r=16,p=1,dkLen=64))`.
/// Its salt input is the ASCII hex text and its password input is NFKC-normalized.
/// The prefix keeps imported verifiers distinct from Intelligence's Argon2 hashes.
fn workbench_password_matches(hash: &str, password: &str) -> bool {
    let Some((salt, expected)) = hash.split_once(':') else {
        return false;
    };
    if salt.len() != 32
        || expected.len() != 128
        || !salt.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return false;
    }
    let Ok(expected) = hex::decode(expected) else {
        return false;
    };
    let Ok(params) = scrypt::Params::new(14, 16, 1, 64) else {
        return false;
    };
    let mut calculated = [0_u8; 64];
    let normalized = password.nfkc().collect::<String>();
    if scrypt::scrypt(
        normalized.as_bytes(),
        salt.as_bytes(),
        &params,
        &mut calculated,
    )
    .is_err()
    {
        return false;
    }
    bool::from(calculated.ct_eq(expected.as_slice()))
}

#[cfg(test)]
mod workbench_password_tests {
    use super::password_matches;

    #[test]
    fn imported_better_auth_verifier_accepts_existing_password_without_reset() {
        // Synthetic Better Auth 1.6.9 vector; no real member credential is in the test.
        let hash = "workbench-scrypt$00112233445566778899aabbccddeeff:503d058ffa344ded3ade56ae37c931eeefdf127685942056bd9f50687f4fc3ced01bc958abc4957631dbc6774e6ff941d25010d5b60c8ae0b261cb36ada8b5bb";
        assert!(password_matches(hash, "Ｐassword１２３"));
        assert!(password_matches(hash, "Password123"));
        assert!(!password_matches(hash, "wrong-password"));
        assert!(!password_matches(
            "workbench-scrypt$not-a-hash",
            "Password123"
        ));
    }
}

fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    use argon2::{PasswordHasher, password_hash::SaltString};

    let salt = SaltString::encode_b64(Uuid::new_v4().as_bytes())?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
}

fn valid_email(value: &str) -> bool {
    value.len() >= 3
        && value.len() <= 320
        && value.split('@').count() == 2
        && value
            .split_once('@')
            .is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty())
}

fn valid_password(value: &str) -> bool {
    !value.is_empty() && value.len() <= 4096
}

fn new_session_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn token_digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn member_json(member: &AuthenticatedMember) -> Value {
    json!({
        "member": {
            "ref": member.member_ref,
            "displayName": member.display_name,
            "role": member.role,
            "pushCardsOnly": member.push_cards_only,
        }
    })
}

/// Anonymous pages use this hint to decide whether to request the authenticated session.
pub(super) fn has_session_credentials(headers: &HeaderMap) -> bool {
    session_token(headers).is_some()
}

fn session_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| {
            raw.split(';').find_map(|pair| {
                let (name, value) = pair.trim().split_once('=')?;
                (name == SESSION_COOKIE && !value.is_empty()).then(|| value.to_owned())
            })
        })
}

fn invalid_credentials() -> Response {
    auth_error(StatusCode::UNAUTHORIZED, "ops_auth_invalid_credentials")
}

fn session_required() -> Response {
    auth_error(StatusCode::UNAUTHORIZED, "ops_auth_session_required")
}

fn auth_error(status: StatusCode, code: &'static str) -> Response {
    let mut response = (
        status,
        Json(json!({ "auth": "not_authenticated", "code": code })),
    )
        .into_response();
    secure_headers(&mut response);
    response
}

fn request_error(status: StatusCode, code: &'static str) -> Response {
    let mut response = (status, Json(json!({ "code": code }))).into_response();
    secure_headers(&mut response);
    response
}

fn with_session_cookie(mut response: Response, token: &str, secure: bool) -> Response {
    let secure = if secure { "; Secure" } else { "" };
    let cookie = format!(
        "{SESSION_COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={SESSION_TTL_SECONDS}{secure}"
    );
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("generated session cookie is valid"),
    );
    secure_headers(&mut response);
    response
}

fn clear_session_cookie(mut response: Response, secure: bool) -> Response {
    let secure = if secure { "; Secure" } else { "" };
    let cookie = format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0{secure}");
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("generated session cookie is valid"),
    );
    secure_headers(&mut response);
    response
}

fn secure_cookie_required(headers: &HeaderMap) -> bool {
    std::env::var("LINGGAN_OPS_COOKIE_SECURE").as_deref() == Ok("1")
        || headers
            .get("x-forwarded-proto")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.eq_ignore_ascii_case("https"))
}

pub(super) fn secure_headers(response: &mut Response) {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
}

#[cfg(test)]
mod password_scheduling_tests {
    use super::*;
    use std::cell::Cell;

    #[tokio::test(flavor = "current_thread")]
    async fn password_hashing_yields_to_other_async_work() {
        let progressed = Cell::new(false);
        let (hash, ()) = tokio::join!(
            async {
                let hash = hash_password_async("synthetic-password".into())
                    .await
                    .unwrap();
                assert!(progressed.get(), "hashing must let another task run");
                hash
            },
            async {
                progressed.set(true);
            }
        );
        assert!(password_matches(&hash, "synthetic-password"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn password_verification_yields_and_preserves_imported_scrypt_behavior() {
        let hash = "workbench-scrypt$00112233445566778899aabbccddeeff:503d058ffa344ded3ade56ae37c931eeefdf127685942056bd9f50687f4fc3ced01bc958abc4957631dbc6774e6ff941d25010d5b60c8ae0b261cb36ada8b5bb";
        let progressed = Cell::new(false);
        tokio::join!(
            async {
                assert!(
                    password_matches_async(hash.into(), "Ｐassword１２３".into())
                        .await
                        .unwrap()
                );
                assert!(progressed.get(), "verification must let another task run");
            },
            async {
                progressed.set(true);
            }
        );
        assert!(
            !password_matches_async(hash.into(), "wrong".into())
                .await
                .unwrap()
        );
        assert!(
            !password_matches_async("invalid-hash".into(), "wrong".into())
                .await
                .unwrap()
        );
    }
}
