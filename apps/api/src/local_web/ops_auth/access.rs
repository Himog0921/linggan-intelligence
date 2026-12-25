//! Atomic role and group changes with a durable receipt for each accepted request.
use super::*;
use serde::Serialize;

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

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GroupChange {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    group_ref: Option<Uuid>,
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

struct AccessChange {
    request_id: Uuid,
    expected_version: Option<i64>,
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
    let result = async {
        let mut tx = database.pool().begin().await?;
        offboarding::lock_actor_and_target(&mut tx, actor.member_ref, member_ref).await?;
        if !lock_active_member(&mut tx, &actor).await? {
            return Ok::<_, sqlx::Error>(request_error(
                StatusCode::FORBIDDEN,
                "ops_auth_forbidden",
            ));
        }
        let result = apply_change(&mut tx, actor.member_ref, member_ref, &change, reason).await?;
        if result.status().is_success() {
            tx.commit().await?;
        }
        Ok(result)
    }
    .await;
    result.unwrap_or_else(|_| unavailable())
}

async fn apply_change(
    tx: &mut Transaction<'_, Postgres>,
    actor_ref: Uuid,
    member_ref: Uuid,
    change: &AccessChange,
    reason: &str,
) -> Result<Response, sqlx::Error> {
    let payload = json!({
        "expectedVersion": change.expected_version,
        "role": change.role,
        "group": change.group,
        "reason": reason,
    });
    if let Some(response) = replay_access_change(tx, change.request_id, member_ref, actor_ref, &payload).await? {
        return Ok(response);
    }

    let target = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT role, state, version FROM linggan_ops_member WHERE member_ref=$1",
    )
    .bind(member_ref)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((role, member_state, version)) = target else {
        return Ok(request_error(StatusCode::NOT_FOUND, "ops_member_not_found"));
    };
    if member_state == "disabled" {
        return Ok(request_error(StatusCode::CONFLICT, "ops_member_disabled"));
    }
    if change.expected_version.is_some_and(|expected| expected != version) {
        return Ok(management_json(
            StatusCode::CONFLICT,
            json!({"code":"ops_member_version_changed","currentVersion":version}),
        ));
    }

    let current_group = current_group(tx, member_ref).await?;
    let next_group = change.group.as_ref().map_or(current_group, |group| group.group_ref);
    if let Some(group_ref) = change.group.as_ref().and_then(|group| group.group_ref) {
        let active =
            sqlx::query_scalar::<_, bool>("SELECT state='active' FROM linggan_ops_group WHERE group_ref=$1 FOR SHARE")
                .bind(group_ref)
                .fetch_optional(&mut **tx)
                .await?;
        if active != Some(true) {
            return Ok(request_error(StatusCode::CONFLICT, "ops_group_unavailable"));
        }
    }

    let next_role = change.role.as_deref().unwrap_or(&role);
    let role_changed = role != next_role;
    let group_event = if current_group == next_group {
        None
    } else {
        next_group.map(|group_ref| (group_ref, "joined")).or_else(|| current_group.map(|group_ref| (group_ref, "left")))
    };
    let changed = role_changed || group_event.is_some();
    let next_version = version + i64::from(changed);
    let result = json!({
        "outcome": if changed { "accepted" } else { "unchanged" },
        "code": match (change.role.is_some(), change.group.is_some(), changed) {
            (true, false, true) => "ops_member_role_changed",
            (true, false, false) => "ops_member_role_unchanged",
            (_, _, true) => "ops_member_access_changed",
            (_, _, false) => "ops_member_access_unchanged",
        },
        "memberRef": member_ref,
        "role": next_role,
        "groupRef": next_group,
        "resultingVersion": next_version,
        "replayed": false,
    });
    let inserted = sqlx::query(
        "INSERT INTO linggan_ops_member_access_receipt
             (request_ref,member_ref,actor_member_ref,request_payload,result)
         VALUES($1,$2,$3,$4,$5) ON CONFLICT (request_ref) DO NOTHING",
    )
    .bind(change.request_id)
    .bind(member_ref)
    .bind(actor_ref)
    .bind(payload)
    .bind(&result)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Ok(request_error(StatusCode::CONFLICT, "ops_request_id_reused"));
    }

    if changed {
        let audit = AccessAudit { actor_ref, member_ref, request_id: change.request_id, reason };
        persist_access_change(tx, audit, &role, next_role, next_version, group_event).await?;
    }
    Ok(management_json(StatusCode::OK, result))
}

struct AccessAudit<'a> {
    actor_ref: Uuid,
    member_ref: Uuid,
    request_id: Uuid,
    reason: &'a str,
}

async fn persist_access_change(
    tx: &mut Transaction<'_, Postgres>,
    audit: AccessAudit<'_>,
    role: &str,
    next_role: &str,
    next_version: i64,
    group_event: Option<(Uuid, &str)>,
) -> Result<(), sqlx::Error> {
    let AccessAudit { member_ref, actor_ref, request_id, reason } = audit;
    sqlx::query("UPDATE linggan_ops_member SET role=$2, version=$3 WHERE member_ref=$1")
        .bind(member_ref)
        .bind(next_role)
        .bind(next_version)
        .execute(&mut **tx)
        .await?;
    if role != next_role {
        sqlx::query(
            "INSERT INTO linggan_ops_member_role_change
               (change_ref,member_ref,previous_role,next_role,changed_by_member_ref,reason,request_ref,resulting_version)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(Uuid::new_v4())
        .bind(member_ref)
        .bind(role)
        .bind(next_role)
        .bind(actor_ref)
        .bind(reason)
        .bind(request_id)
        .bind(next_version)
        .execute(&mut **tx)
        .await?;
    }
    if let Some((group_ref, action)) = group_event {
        sqlx::query(
            "INSERT INTO linggan_ops_group_membership_event
               (event_ref,group_ref,member_ref,action,acted_by_member_ref,reason,request_ref)
             VALUES($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(Uuid::new_v4())
        .bind(group_ref)
        .bind(member_ref)
        .bind(action)
        .bind(actor_ref)
        .bind(reason)
        .bind(request_id)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
async fn current_group(
    tx: &mut Transaction<'_, Postgres>,
    member_ref: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let latest = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT group_ref, action FROM linggan_ops_group_membership_event
          WHERE member_ref=$1 ORDER BY occurred_at DESC, event_ref DESC LIMIT 1",
    )
    .bind(member_ref)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(latest.and_then(|(group_ref, action)| (action == "joined").then_some(group_ref)))
}

async fn replay_access_change(
    tx: &mut Transaction<'_, Postgres>,
    request_id: Uuid,
    member_ref: Uuid,
    actor_ref: Uuid,
    payload: &Value,
) -> Result<Option<Response>, sqlx::Error> {
    let replay = sqlx::query_as::<_, (Uuid, Uuid, Value, Value)>(
        "SELECT member_ref, actor_member_ref, request_payload, result
           FROM linggan_ops_member_access_receipt WHERE request_ref=$1",
    )
    .bind(request_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((stored_member, stored_actor, stored_payload, mut result)) = replay {
        if (stored_member, stored_actor, &stored_payload) != (member_ref, actor_ref, payload) {
            return Ok(Some(request_error(StatusCode::CONFLICT, "ops_request_id_reused")));
        }
        result["replayed"] = Value::Bool(true);
        return Ok(Some(management_json(StatusCode::OK, result)));
    }
    Ok(None)
}
