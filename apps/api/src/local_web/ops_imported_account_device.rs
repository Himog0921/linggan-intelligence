use super::*;

const COMMAND: &str = "account_device_update";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DeviceUpdate {
    request_id: Uuid,
    expected_version: i64,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    device_code: Option<String>,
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
    let payload = digest(json!({
        "accountRef": account_ref, "expectedVersion": body.expected_version, "deviceCode": device_code,
    }));
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(|_| WriteError::Unavailable)?;
    require_current_writer(&mut tx, &member).await?;
    if let Some(receipt) = replay(&mut tx, request_id, COMMAND, &member, &payload).await? {
        tx.commit().await.map_err(|_| WriteError::Unavailable)?;
        return Ok((status_for(&receipt), receipt));
    }
    // The existing account row serializes device edits with account handovers.
    let base_code = sqlx::query_scalar::<_, Option<String>>(
        "SELECT device_code FROM linggan_ops_account WHERE account_ref=$1          AND source_system='content_workbench' AND ledger_state='in_ledger' FOR UPDATE",
    )
    .bind(account_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let Some(base_code) = base_code else {
        return rejected(
            tx,
            request_id,
            COMMAND,
            &member,
            &payload,
            Some(account_ref),
            None,
            "ops_native_account_not_editable",
            StatusCode::NOT_FOUND,
        )
        .await;
    };
    if !can_write_account(&mut tx, &member, account_ref).await? {
        return rejected(
            tx,
            request_id,
            COMMAND,
            &member,
            &payload,
            Some(account_ref),
            None,
            "ops_native_forbidden",
            StatusCode::FORBIDDEN,
        )
        .await;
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
        return stale_for(
            tx,
            request_id,
            COMMAND,
            &member,
            &payload,
            account_ref,
            version,
            "ops_native_version_stale",
        )
        .await;
    }
    if previous_code == device_code {
        let receipt = unchanged(
            request_id,
            COMMAND,
            &member,
            &payload,
            account_ref,
            version,
            "ops_native_account_device_unchanged",
        );
        insert_receipt(&mut tx, &receipt).await?;
        tx.commit().await.map_err(|_| WriteError::Unavailable)?;
        return Ok((StatusCode::OK, receipt.receipt));
    }
    let receipt = accepted(
        request_id,
        COMMAND,
        &member,
        &payload,
        account_ref,
        version + 1,
    );
    insert_receipt(&mut tx, &receipt).await?;
    sqlx::query(
        "INSERT INTO linggan_ops_imported_account_device_change          (account_ref,version,previous_device_code,device_code,request_ref) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(account_ref)
    .bind(version + 1)
    .bind(previous_code)
    .bind(device_code)
    .bind(request_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    tx.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((StatusCode::OK, receipt.receipt))
}
