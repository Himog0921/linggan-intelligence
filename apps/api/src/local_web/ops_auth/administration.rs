//! OPS-TEAM-ADMIN-002: the administrator tools a working team needs without database access:
//! one-hour password reset links, audited role changes, and group creation/assignment.
//!
//! None of these commands send email.  A reset link is returned once to the administrator, who
//! hands it over through a team channel; only the SHA-256 digest is stored.
use super::*;

const RESET_TTL_SECONDS: i64 = 3_600;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AcceptResetRequest {
    token: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ChangeRoleRequest {
    request_id: Uuid,
    expected_version: i64,
    role: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AssignGroupRequest {
    request_id: Uuid,
    /// `null` removes the member from their current group.
    group_ref: Option<Uuid>,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CreateGroupRequest {
    request_id: Uuid,
    display_name: String,
}

async fn require_admin(
    state: &LocalWebState,
    headers: &HeaderMap,
) -> Result<AuthenticatedMember, Response> {
    let member = current_member(state, headers).await?;
    if member.role != "admin" {
        return Err(request_error(StatusCode::FORBIDDEN, "ops_auth_forbidden"));
    }
    Ok(member)
}

fn valid_reason(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed.chars().count() <= 1000
}

fn valid_role(value: &str) -> bool {
    matches!(value, "admin" | "lead" | "operator")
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
    let Some(database) = state.database.database() else { return unavailable() };
    let token = new_session_token();
    let digest = token_digest(&token);
    let result = async {
        let mut tx = database.pool().begin().await?;
        // Same member lock order as offboarding: sorted refs, target exclusive, then the session.
        super::offboarding::lock_actor_and_target(&mut tx, actor.member_ref, member_ref).await?;
        if !lock_active_member(&mut tx, &actor).await? {
            return Ok::<_, sqlx::Error>(Err((StatusCode::FORBIDDEN, "ops_auth_forbidden")));
        }
        let target_state = sqlx::query_scalar::<_, String>(
            "SELECT state FROM linggan_ops_member WHERE member_ref=$1",
        )
        .bind(member_ref)
        .fetch_optional(&mut *tx)
        .await?;
        match target_state.as_deref() {
            None => return Ok(Err((StatusCode::NOT_FOUND, "ops_member_not_found"))),
            Some("active") => {}
            // Invited members receive a new invitation instead; disabled members stay disabled.
            Some(_) => return Ok(Err((StatusCode::CONFLICT, "ops_password_reset_member_not_active"))),
        }
        sqlx::query(
            "UPDATE linggan_ops_password_reset SET revoked_at=scope_001_now(), revoked_reason='superseded'
              WHERE member_ref=$1 AND consumed_at IS NULL AND revoked_at IS NULL",
        )
        .bind(member_ref)
        .execute(&mut *tx)
        .await?;
        let reset_ref = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ops_password_reset
               (reset_ref,member_ref,token_sha256,expires_at,issued_by_member_ref)
             VALUES($1,$2,$3,scope_001_now()+make_interval(secs => $4),$5)",
        )
        .bind(reset_ref)
        .bind(member_ref)
        .bind(digest.as_slice())
        .bind(RESET_TTL_SECONDS as f64)
        .bind(actor.member_ref)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Ok(reset_ref))
    }
    .await;
    match result {
        Ok(Ok(reset_ref)) => management_json(
            StatusCode::CREATED,
            json!({ "reset": {
                "ref": reset_ref,
                "memberRef": member_ref,
                "token": token,
                "expiresInSeconds": RESET_TTL_SECONDS,
                "publicOrigin": public_origin(),
            }}),
        ),
        Ok(Err((status, code))) => request_error(status, code),
        Err(_) => unavailable(),
    }
}

enum ResetAcceptance {
    Accepted(AuthenticatedMember, String),
    Gone,
}

/// POST /api/local/auth/password-reset/accept (anonymous; the token is the credential)
pub(super) async fn accept_password_reset(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(request): Json<AcceptResetRequest>,
) -> Response {
    if request.token.len() != 64 || !valid_password(&request.password) {
        return request_error(StatusCode::UNPROCESSABLE_ENTITY, "ops_password_reset_invalid");
    }
    let Some(database) = state.database.database() else { return unavailable() };
    let digest = token_digest(&request.token);
    // Look the token up before the expensive hash so unknown tokens cost nothing.
    let target = sqlx::query_scalar::<_, Uuid>(
        "SELECT member_ref FROM linggan_ops_password_reset WHERE token_sha256=$1",
    )
    .bind(digest.as_slice())
    .fetch_optional(database.pool())
    .await;
    let target = match target {
        Ok(Some(target)) => target,
        Ok(None) => return request_error(StatusCode::GONE, "ops_password_reset_invalid_or_expired"),
        Err(_) => return unavailable(),
    };
    let Ok(password_hash) = hash_password_async(request.password).await else {
        return unavailable();
    };
    let session = new_session_token();
    let result = async {
        let mut tx = database.pool().begin().await?;
        // Member before token, matching invitation acceptance and offboarding.
        let member = sqlx::query_as::<_, (Uuid, String, String, String, String)>(
            "SELECT member_ref, display_name, role, state, email_normalized FROM linggan_ops_member
              WHERE member_ref=$1 FOR UPDATE",
        )
        .bind(target)
        .fetch_one(&mut *tx)
        .await?;
        let reset = sqlx::query_as::<_, (Uuid, bool)>(
            "SELECT reset_ref,
                    consumed_at IS NULL AND revoked_at IS NULL AND expires_at > scope_001_now()
               FROM linggan_ops_password_reset WHERE token_sha256=$1 FOR UPDATE",
        )
        .bind(digest.as_slice())
        .fetch_one(&mut *tx)
        .await?;
        if !reset.1 || member.3 != "active" {
            return Ok::<_, sqlx::Error>(ResetAcceptance::Gone);
        }
        sqlx::query(
            "UPDATE linggan_ops_member SET password_hash=$2, version=version+1
              WHERE member_ref=$1 AND state='active'",
        )
        .bind(target)
        .bind(&password_hash)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE linggan_ops_password_reset SET consumed_at=scope_001_now() WHERE reset_ref=$1")
            .bind(reset.0)
            .execute(&mut *tx)
            .await?;
        // Whoever held the old password, on any device, is signed out.
        sqlx::query(
            "UPDATE linggan_ops_session SET revoked_at=scope_001_now(), revoked_reason='credential_reset'
              WHERE member_ref=$1 AND revoked_at IS NULL",
        )
        .bind(target)
        .execute(&mut *tx)
        .await?;
        issue_session_transaction(&mut tx, target, &session).await?;
        tx.commit().await?;
        Ok(ResetAcceptance::Accepted(
            member_identity((member.0, member.1, member.2, String::new())),
            member.4,
        ))
    }
    .await;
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

/// POST /api/local/auth/members/{member_ref}/role
pub(super) async fn change_role(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(member_ref): Path<Uuid>,
    Json(request): Json<ChangeRoleRequest>,
) -> Response {
    let actor = match require_admin(&state, &headers).await {
        Ok(actor) => actor,
        Err(response) => return response,
    };
    if !valid_role(&request.role) || !valid_reason(&request.reason) || request.expected_version < 1 {
        return request_error(StatusCode::UNPROCESSABLE_ENTITY, "ops_member_role_invalid");
    }
    if actor.member_ref == member_ref {
        // The acting administrator therefore always remains an administrator.
        return request_error(StatusCode::CONFLICT, "ops_member_role_self");
    }
    let Some(database) = state.database.database() else { return unavailable() };
    let reason = request.reason.trim();
    let result = async {
        let mut tx = database.pool().begin().await?;
        super::offboarding::lock_actor_and_target(&mut tx, actor.member_ref, member_ref).await?;
        if !lock_active_member(&mut tx, &actor).await? {
            return Ok::<_, sqlx::Error>((StatusCode::FORBIDDEN, json!({"code":"ops_auth_forbidden"})));
        }
        // Checked under the target lock, so concurrent retries of one request see one answer.
        let replay = sqlx::query_as::<_, (Uuid, String, i64)>(
            "SELECT member_ref, next_role, resulting_version FROM linggan_ops_member_role_change
              WHERE request_ref=$1",
        )
        .bind(request.request_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((stored_member, role, version)) = replay {
            tx.commit().await?;
            return Ok(if stored_member == member_ref && role == request.role {
                (StatusCode::OK, json!({"outcome":"accepted","code":"ops_member_role_changed",
                    "memberRef":member_ref,"role":role,"resultingVersion":version,"replayed":true}))
            } else {
                (StatusCode::CONFLICT, json!({"code":"ops_request_id_reused"}))
            });
        }
        let target = sqlx::query_as::<_, (String, String, i64)>(
            "SELECT role, state, version FROM linggan_ops_member WHERE member_ref=$1",
        )
        .bind(member_ref)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((role, member_state, version)) = target else {
            return Ok((StatusCode::NOT_FOUND, json!({"code":"ops_member_not_found"})));
        };
        if member_state == "disabled" {
            return Ok((StatusCode::CONFLICT, json!({"code":"ops_member_disabled"})));
        }
        if version != request.expected_version {
            return Ok((StatusCode::CONFLICT, json!({"code":"ops_member_version_changed","currentVersion":version})));
        }
        if role == request.role {
            tx.commit().await?;
            return Ok((StatusCode::OK, json!({"outcome":"unchanged","code":"ops_member_role_unchanged",
                "memberRef":member_ref,"role":role,"resultingVersion":version,"replayed":false})));
        }
        let resulting: i64 = sqlx::query_scalar(
            "UPDATE linggan_ops_member SET role=$2, version=version+1 WHERE member_ref=$1 RETURNING version",
        )
        .bind(member_ref)
        .bind(&request.role)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO linggan_ops_member_role_change
               (change_ref,member_ref,previous_role,next_role,changed_by_member_ref,reason,request_ref,resulting_version)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(Uuid::new_v4())
        .bind(member_ref)
        .bind(&role)
        .bind(&request.role)
        .bind(actor.member_ref)
        .bind(reason)
        .bind(request.request_id)
        .bind(resulting)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((StatusCode::OK, json!({"outcome":"accepted","code":"ops_member_role_changed",
            "memberRef":member_ref,"role":request.role,"resultingVersion":resulting,"replayed":false})))
    }
    .await;
    match result {
        Ok((status, body)) => management_json(status, body),
        Err(_) => unavailable(),
    }
}

/// GET /api/local/auth/groups
pub(super) async fn list_groups(State(state): State<LocalWebState>, headers: HeaderMap) -> Response {
    if let Err(response) = require_admin(&state, &headers).await {
        return response;
    }
    let Some(database) = state.database.database() else { return unavailable() };
    let rows = sqlx::query_as::<_, (Uuid, String, i64, Vec<String>)>(
        "WITH latest AS (
            SELECT DISTINCT ON (member_ref) member_ref, group_ref, action
              FROM linggan_ops_group_membership_event
             ORDER BY member_ref, occurred_at DESC, event_ref DESC)
         SELECT team_group.group_ref, team_group.display_name,
                count(member.member_ref) FILTER (WHERE member.state <> 'disabled'),
                coalesce(array_agg(member.display_name ORDER BY member.display_name)
                    FILTER (WHERE member.role='lead' AND member.state='active'), '{}')
           FROM linggan_ops_group team_group
           LEFT JOIN latest ON latest.group_ref=team_group.group_ref AND latest.action='joined'
           LEFT JOIN linggan_ops_member member ON member.member_ref=latest.member_ref
          WHERE team_group.state='active'
          GROUP BY team_group.group_ref, team_group.display_name
          ORDER BY team_group.display_name, team_group.group_ref",
    )
    .fetch_all(database.pool())
    .await;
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
    let Some(database) = state.database.database() else { return unavailable() };
    let result = async {
        let mut tx = database.pool().begin().await?;
        if !lock_active_member(&mut tx, &actor).await? {
            return Ok::<_, sqlx::Error>((StatusCode::FORBIDDEN, json!({"code":"ops_auth_forbidden"})));
        }
        // Serialize group creation so the name check and insert agree.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('linggan_ops_group_create'))")
            .execute(&mut *tx)
            .await?;
        let replay = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT group_ref, display_name FROM linggan_ops_group WHERE create_request_ref=$1",
        )
        .bind(request.request_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((group_ref, stored)) = replay {
            tx.commit().await?;
            return Ok(if stored == name {
                (StatusCode::OK, json!({"groupRef":group_ref,"displayName":stored,"replayed":true}))
            } else {
                (StatusCode::CONFLICT, json!({"code":"ops_request_id_reused"}))
            });
        }
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM linggan_ops_group WHERE display_name=$1)",
        )
        .bind(name)
        .fetch_one(&mut *tx)
        .await?;
        if taken {
            return Ok((StatusCode::CONFLICT, json!({"code":"ops_group_name_taken"})));
        }
        let group_ref = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ops_group (group_ref,display_name,state,created_by_member_ref,create_request_ref)
             VALUES($1,$2,'active',$3,$4)",
        )
        .bind(group_ref)
        .bind(name)
        .bind(actor.member_ref)
        .bind(request.request_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((StatusCode::CREATED, json!({"groupRef":group_ref,"displayName":name,"replayed":false})))
    }
    .await;
    match result {
        Ok((status, body)) => management_json(status, body),
        Err(_) => unavailable(),
    }
}

/// POST /api/local/auth/members/{member_ref}/group
///
/// Membership is an append-only event log whose latest row is the current group, so a move is a
/// single `joined` event for the new group and a removal is a single `left` event.
pub(super) async fn assign_group(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(member_ref): Path<Uuid>,
    Json(request): Json<AssignGroupRequest>,
) -> Response {
    let actor = match require_admin(&state, &headers).await {
        Ok(actor) => actor,
        Err(response) => return response,
    };
    if !valid_reason(&request.reason) {
        return request_error(StatusCode::UNPROCESSABLE_ENTITY, "ops_group_assignment_invalid");
    }
    let Some(database) = state.database.database() else { return unavailable() };
    let reason = request.reason.trim();
    let result = async {
        let mut tx = database.pool().begin().await?;
        // The target row is held exclusively even when it is the acting administrator, so a
        // concurrent offboarding plan or a parallel retry cannot interleave with this move.
        super::offboarding::lock_actor_and_target(&mut tx, actor.member_ref, member_ref).await?;
        if !lock_active_member(&mut tx, &actor).await? {
            return Ok::<_, sqlx::Error>((StatusCode::FORBIDDEN, json!({"code":"ops_auth_forbidden"})));
        }
        let replay = sqlx::query_as::<_, (Uuid, Uuid, String)>(
            "SELECT member_ref, group_ref, action FROM linggan_ops_group_membership_event WHERE request_ref=$1",
        )
        .bind(request.request_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((stored_member, group_ref, action)) = replay {
            tx.commit().await?;
            let current = (action == "joined").then_some(group_ref);
            return Ok(if stored_member == member_ref && current == request.group_ref {
                (StatusCode::OK, json!({"outcome":"accepted","memberRef":member_ref,"groupRef":current,"replayed":true}))
            } else {
                (StatusCode::CONFLICT, json!({"code":"ops_request_id_reused"}))
            });
        }
        let member_state = sqlx::query_scalar::<_, String>(
            "SELECT state FROM linggan_ops_member WHERE member_ref=$1",
        )
        .bind(member_ref)
        .fetch_optional(&mut *tx)
        .await?;
        match member_state.as_deref() {
            None => return Ok((StatusCode::NOT_FOUND, json!({"code":"ops_member_not_found"}))),
            Some("disabled") => return Ok((StatusCode::CONFLICT, json!({"code":"ops_member_disabled"}))),
            Some(_) => {}
        }
        if let Some(group_ref) = request.group_ref {
            let active: Option<bool> = sqlx::query_scalar(
                "SELECT state='active' FROM linggan_ops_group WHERE group_ref=$1 FOR SHARE",
            )
            .bind(group_ref)
            .fetch_optional(&mut *tx)
            .await?;
            if active != Some(true) {
                return Ok((StatusCode::CONFLICT, json!({"code":"ops_group_unavailable"})));
            }
        }
        let latest = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT group_ref, action FROM linggan_ops_group_membership_event
              WHERE member_ref=$1 ORDER BY occurred_at DESC, event_ref DESC LIMIT 1",
        )
        .bind(member_ref)
        .fetch_optional(&mut *tx)
        .await?;
        let current = latest.and_then(|(group_ref, action)| (action == "joined").then_some(group_ref));
        let event = match (current, request.group_ref) {
            (current, next) if current == next => None,
            (_, Some(next)) => Some((next, "joined")),
            (Some(current), None) => Some((current, "left")),
            (None, None) => None,
        };
        let Some((group_ref, action)) = event else {
            tx.commit().await?;
            return Ok((StatusCode::OK, json!({"outcome":"unchanged","memberRef":member_ref,
                "groupRef":current,"replayed":false})));
        };
        sqlx::query(
            "INSERT INTO linggan_ops_group_membership_event
               (event_ref,group_ref,member_ref,action,acted_by_member_ref,reason,request_ref)
             VALUES($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(Uuid::new_v4())
        .bind(group_ref)
        .bind(member_ref)
        .bind(action)
        .bind(actor.member_ref)
        .bind(reason)
        .bind(request.request_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((StatusCode::OK, json!({"outcome":"accepted","memberRef":member_ref,
            "groupRef":request.group_ref,"replayed":false})))
    }
    .await;
    match result {
        Ok((status, body)) => management_json(status, body),
        Err(_) => unavailable(),
    }
}
