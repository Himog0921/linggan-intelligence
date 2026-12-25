//! Atomic role and group changes with a durable receipt for each accepted request.
use super::*;
use ops_team::access::{AccessChange, GroupChange};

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
    #[serde(deserialize_with = "Deserialize::deserialize")]
    group_ref: Option<Uuid>,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ChangeAccessRequest {
    request_id: Uuid,
    expected_version: i64,
    role: Option<String>,
    group: Option<GroupChange>,
    reason: String,
}

pub(super) async fn change_access(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(member_ref): Path<Uuid>,
    Json(request): Json<ChangeAccessRequest>,
) -> Response {
    save_access(
        &state,
        &headers,
        member_ref,
        AccessChange {
            request_id: request.request_id,
            expected_version: Some(request.expected_version),
            role: request.role,
            group: request.group,
            reason: request.reason,
        },
    )
    .await
}

pub(super) async fn change_role(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(member_ref): Path<Uuid>,
    Json(request): Json<ChangeRoleRequest>,
) -> Response {
    save_access(
        &state,
        &headers,
        member_ref,
        AccessChange {
            request_id: request.request_id,
            expected_version: Some(request.expected_version),
            role: Some(request.role),
            group: None,
            reason: request.reason,
        },
    )
    .await
}

pub(super) async fn assign_group(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(member_ref): Path<Uuid>,
    Json(request): Json<AssignGroupRequest>,
) -> Response {
    save_access(
        &state,
        &headers,
        member_ref,
        AccessChange {
            request_id: request.request_id,
            expected_version: None,
            role: None,
            group: Some(GroupChange {
                group_ref: request.group_ref,
            }),
            reason: request.reason,
        },
    )
    .await
}

async fn save_access(
    state: &LocalWebState,
    headers: &HeaderMap,
    member_ref: Uuid,
    change: AccessChange,
) -> Response {
    let actor = match administration::require_admin(state, headers).await {
        Ok(actor) => actor,
        Err(response) => return response,
    };
    let reason = change.reason.trim();
    if reason.is_empty()
        || reason.chars().count() > 1000
        || change.expected_version.is_some_and(|version| version < 1)
        || change
            .role
            .as_deref()
            .is_some_and(|role| !matches!(role, "admin" | "lead" | "operator"))
        || (change.role.is_none() && change.group.is_none())
    {
        return request_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ops_member_access_invalid",
        );
    }
    if change.role.is_some() && actor.member_ref == member_ref {
        return request_error(StatusCode::CONFLICT, "ops_member_role_self");
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    team_response(ops_team::access::save_access(database, &actor, member_ref, change).await)
}
