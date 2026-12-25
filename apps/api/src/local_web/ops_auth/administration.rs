//! OPS-TEAM-ADMIN-002: the administrator tools a working team needs without database access:
//! one-hour password reset links, audited role changes, and group creation/assignment.
//!
//! None of these commands send email.  A reset link is returned once to the administrator, who
//! hands it over through a team channel; only the SHA-256 digest is stored.
use super::*;

use ops_team::administration::{
    self as team_admin, RESET_TTL_SECONDS, ResetAcceptance, ResetIssue,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AcceptResetRequest {
    token: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CreateGroupRequest {
    request_id: Uuid,
    display_name: String,
}

pub(super) async fn require_admin(
    state: &LocalWebState,
    headers: &HeaderMap,
) -> Result<AuthenticatedMember, Response> {
    let member = current_member(state, headers).await?;
    if member.role != "admin" {
        return Err(request_error(StatusCode::FORBIDDEN, "ops_auth_forbidden"));
    }
    Ok(member)
}

/// POST /api/local/auth/members/{member_ref}/password-reset
pub(super) async fn issue_password_reset(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(member_ref): Path<Uuid>,
) -> Response {
    let actor = match require_admin(&state, &headers).await {
        Ok(actor) => actor,
        Err(response) => return response,
    };
    if actor.member_ref == member_ref {
        // Administrators change their own password with the current one on the account page.
        return request_error(StatusCode::CONFLICT, "ops_password_reset_self");
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    let token = new_session_token();
    let digest = token_digest(&token);
    match team_admin::issue_reset(database, &actor, member_ref, digest).await {
        Ok(ResetIssue::Issued(reset_ref)) => management_json(
            StatusCode::CREATED,
            json!({ "reset": {
                "ref": reset_ref,
                "memberRef": member_ref,
                "token": token,
                "expiresInSeconds": RESET_TTL_SECONDS,
                "publicOrigin": public_origin(),
            }}),
        ),
        Ok(ResetIssue::Forbidden) => request_error(StatusCode::FORBIDDEN, "ops_auth_forbidden"),
        Ok(ResetIssue::Missing) => request_error(StatusCode::NOT_FOUND, "ops_member_not_found"),
        Ok(ResetIssue::Inactive) => {
            request_error(StatusCode::CONFLICT, "ops_password_reset_member_not_active")
        }
        Err(_) => unavailable(),
    }
}

/// POST /api/local/auth/password-reset/accept (anonymous; the token is the credential)
pub(super) async fn accept_password_reset(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(request): Json<AcceptResetRequest>,
) -> Response {
    if request.token.len() != 64 || !valid_password(&request.password) {
        return request_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ops_password_reset_invalid",
        );
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    let digest = token_digest(&request.token);
    // Look the token up before the expensive hash so unknown tokens cost nothing.
    let target = team_admin::reset_target(database, digest).await;
    let target = match target {
        Ok(Some(target)) => target,
        Ok(None) => {
            return request_error(StatusCode::GONE, "ops_password_reset_invalid_or_expired");
        }
        Err(_) => return unavailable(),
    };
    let Ok(password_hash) = hash_password_async(request.password).await else {
        return unavailable();
    };
    let session = new_session_token();
    let result =
        team_admin::accept_reset(database, target, password_hash, token_digest(&session)).await;
    match result {
        Ok(ResetAcceptance::Accepted(member, email)) => {
            // A colleague who was locked out by failed attempts can sign in with the new password.
            throttle::record_success(&throttle::Keys::new(&email, None));
            with_session_cookie(
                Json(member_json(&member)).into_response(),
                &session,
                secure_cookie_required(&headers),
            )
        }
        Ok(ResetAcceptance::Gone) => {
            request_error(StatusCode::GONE, "ops_password_reset_invalid_or_expired")
        }
        Err(_) => unavailable(),
    }
}

/// GET /api/local/auth/groups
pub(super) async fn list_groups(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = require_admin(&state, &headers).await {
        return response;
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    let rows = team_admin::groups(database).await;
    match rows {
        Ok(rows) => management_json(
            StatusCode::OK,
            json!({ "groups": rows.into_iter().map(|(group_ref, name, members, leads)| json!({
                "groupRef": group_ref, "displayName": name, "memberCount": members, "leadNames": leads,
            })).collect::<Vec<_>>() }),
        ),
        Err(_) => unavailable(),
    }
}

/// POST /api/local/auth/groups
pub(super) async fn create_group(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(request): Json<CreateGroupRequest>,
) -> Response {
    let actor = match require_admin(&state, &headers).await {
        Ok(actor) => actor,
        Err(response) => return response,
    };
    let name = request.display_name.trim();
    if name.is_empty() || name.chars().count() > 160 {
        return request_error(StatusCode::UNPROCESSABLE_ENTITY, "ops_group_invalid");
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    team_response(team_admin::create_group(database, &actor, request.request_id, name).await)
}
