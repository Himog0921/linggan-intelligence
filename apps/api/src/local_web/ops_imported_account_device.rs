use super::*;

const COMMAND: &str = "account_device_update";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DeviceUpdate {
    request_id: Uuid,
    expected_version: i64,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    device_code: Option<String>,
    #[serde(
        default,
        deserialize_with = "provided_profile",
        skip_serializing_if = "Option::is_none"
    )]
    profile_url: Option<Option<String>>,
}

fn provided_profile<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

pub(super) async fn update(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<DeviceUpdate>,
) -> Response {
    let member = match super::super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::super::ops_api::not_connected();
    };
    match write(database, member, account_ref, body).await {
        Ok((status, receipt)) => receipt_response(status, receipt),
        Err(error) => write_error(error),
    }
}

async fn write(
    database: &linggan_storage_postgres::Database,
    member: super::super::ops_auth::AuthenticatedMember,
    account_ref: Uuid,
    body: DeviceUpdate,
) -> Result<(StatusCode, CommandReceipt), WriteError> {
    let raw = raw_payload(&json!({ "accountRef": account_ref, "body": body }))?;
    let request_id = body.request_id;
    let device_code = match optional(body.device_code, 512) {
        Ok(code) if body.expected_version >= 1 => code,
        _ => {
            return reject_invalid_input(
                database,
                &member,
                request_id,
                COMMAND,
                &raw,
                "ops_native_account_device_invalid",
            )
            .await;
        }
    };
    let mut command_payload = json!({
        "accountRef": account_ref, "expectedVersion": body.expected_version, "deviceCode": device_code,
    });
    if let Some(profile) = &body.profile_url {
        command_payload["profileUrl"] = json!(profile);
    }
    let payload = digest(command_payload);
    let command = WriteCommand::new(request_id, COMMAND, &member, &payload);
    let mut tx = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((status_for(&receipt), receipt)),
    };
    // The account row serializes the imported details command with handovers.
    let base = sqlx::query_as::<_, (Option<String>, Option<String>, String, Option<String>)>(
        "SELECT account.device_code, \
                CASE WHEN profile.version IS NULL THEN account.profile_url ELSE profile.profile_url END, \
                account.platform, account.platform_user_id \
           FROM linggan_ops_account account \
           LEFT JOIN linggan_ops_imported_account_profile_current profile USING (account_ref) \
          WHERE account.account_ref=$1 AND account.source_system='content_workbench' \
            AND account.ledger_state='in_ledger' FOR UPDATE OF account",
    )
    .bind(account_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let Some((base_code, previous_profile, platform, platform_user_id)) = base else {
        return command
            .rejected(tx, Some(account_ref), None, "ops_native_account_not_editable", StatusCode::NOT_FOUND)
            .await;
    };
    if !can_write_account(&mut tx, &member, account_ref).await? {
        return command.rejected(tx, Some(account_ref), None, "ops_native_forbidden", StatusCode::FORBIDDEN).await;
    }
    let (version, previous_code) = sqlx::query_as::<_, (i64, Option<String>)>(
        "SELECT version,device_code FROM linggan_ops_imported_account_device_change          WHERE account_ref=$1 ORDER BY version DESC LIMIT 1",
    )
    .bind(account_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?
    .unwrap_or((1, base_code));
    if version != body.expected_version {
        return command.stale_for(tx, account_ref, version, "ops_native_version_stale").await;
    }
    let profile =
        match updated_profile(body.profile_url, &platform, platform_user_id.as_deref(), previous_profile.as_deref())
            .await
        {
            Ok(profile) => profile,
            Err((code, status)) => return command.rejected(tx, Some(account_ref), Some(version), code, status).await,
        };
    let profile_changed = profile != previous_profile;
    if previous_code == device_code && !profile_changed {
        let receipt = command.unchanged(account_ref, version, "ops_native_account_device_unchanged");
        return finish_receipt(tx, receipt, StatusCode::OK).await;
    }
    let receipt = command.accepted(account_ref, version + 1);
    insert_receipt(&mut tx, &receipt).await?;
    sqlx::query(
        "INSERT INTO linggan_ops_imported_account_device_change \
         (account_ref,version,previous_device_code,device_code,request_ref,profile_changed,previous_profile_url,profile_url) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(account_ref)
    .bind(version + 1)
    .bind(previous_code)
    .bind(device_code)
    .bind(request_id)
    .bind(profile_changed)
    .bind(previous_profile.filter(|_| profile_changed))
    .bind(profile.filter(|_| profile_changed))
    .execute(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    tx.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((StatusCode::OK, receipt.receipt))
}

async fn updated_profile(
    input: Option<Option<String>>,
    platform: &str,
    platform_user_id: Option<&str>,
    previous_profile: Option<&str>,
) -> Result<Option<String>, (&'static str, StatusCode)> {
    let profile = if let Some(input) = input {
        let result = match optional_url(input) {
            Ok(url) => account_profile::profile_for_save(platform, url).await,
            Err(_) => Err("ops_native_account_profile_invalid"),
        };
        match result {
            Ok(value)
                if platform != "xhs" || value.is_none() || value.as_deref().and_then(xhs_profile_id).is_some() =>
            {
                value
            }
            failure => {
                return Err((
                    failure.err().unwrap_or("ops_xhs_profile_link_invalid"),
                    StatusCode::UNPROCESSABLE_ENTITY,
                ));
            }
        }
    } else {
        previous_profile.map(str::to_owned)
    };
    let profile_changed = profile.as_deref() != previous_profile;
    if profile_changed
        && platform == "xhs"
        && let (Some(current_id), Some(profile_id)) = (platform_user_id, profile.as_deref().and_then(xhs_profile_id))
        && current_id != profile_id
    {
        return Err(("ops_native_platform_identity_conflict", StatusCode::CONFLICT));
    }
    Ok(profile)
}
