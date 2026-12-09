use super::*;

#[derive(Clone, Copy)]
enum Field {
    Device,
    Status,
}

impl Field {
    fn receipt_fields(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Device => (
                "account_device_update",
                "deviceCode",
                "ops_native_account_device_invalid",
                "ops_native_account_device_unchanged",
            ),
            Self::Status => (
                "account_status_update",
                "status",
                "ops_native_account_status_invalid",
                "ops_native_account_status_unchanged",
            ),
        }
    }

    fn validate(self, value: Option<String>) -> Result<Option<String>, ()> {
        match self {
            Self::Device => optional(value, 512).map_err(|_| ()),
            Self::Status if matches!(value.as_deref(), Some("active" | "warming" | "paused")) => {
                Ok(value)
            }
            Self::Status => Err(()),
        }
    }
}

struct Edit {
    request_id: Uuid,
    expected_version: i64,
    value: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DeviceUpdate {
    request_id: Uuid,
    expected_version: i64,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    device_code: Option<String>,
}

pub(super) async fn update_device(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<DeviceUpdate>,
) -> Response {
    update(
        state,
        headers,
        account_ref,
        Field::Device,
        Edit {
            request_id: body.request_id,
            expected_version: body.expected_version,
            value: body.device_code,
        },
    )
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StatusUpdate {
    request_id: Uuid,
    expected_version: i64,
    status: String,
}

pub(super) async fn update_status(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<StatusUpdate>,
) -> Response {
    update(
        state,
        headers,
        account_ref,
        Field::Status,
        Edit {
            request_id: body.request_id,
            expected_version: body.expected_version,
            value: Some(body.status),
        },
    )
    .await
}

async fn update(
    state: LocalWebState,
    headers: HeaderMap,
    account_ref: Uuid,
    field: Field,
    edit: Edit,
) -> Response {
    let member = match super::super::ops_auth::current_member(&state, &headers).await {
        Ok(member) => member,
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return super::super::ops_api::not_connected();
    };
    match write(database, member, account_ref, field, edit).await {
        Ok((status, receipt)) => receipt_response(status, receipt),
        Err(error) => write_error(error),
    }
}

async fn write(
    database: &linggan_storage_postgres::Database,
    member: super::super::ops_auth::AuthenticatedMember,
    account_ref: Uuid,
    field: Field,
    edit: Edit,
) -> Result<(StatusCode, CommandReceipt), WriteError> {
    let (command, key, invalid_code, unchanged_code) = field.receipt_fields();
    let Edit {
        request_id,
        expected_version,
        value,
    } = edit;
    let raw = raw_payload(&json!({
        "accountRef": account_ref,
        "body": { "requestId": request_id, "expectedVersion": expected_version, (key): value },
    }))?;
    let value = match field.validate(value) {
        Ok(value) if expected_version >= 1 => value,
        _ => {
            return reject_invalid_input(database, &member, request_id, command, &raw, invalid_code)
                .await;
        }
    };
    let payload = digest(json!({
        "accountRef": account_ref, "expectedVersion": expected_version, (key): value,
    }));
    let mut tx = database
        .pool()
        .begin()
        .await
        .map_err(|_| WriteError::Unavailable)?;
    require_current_writer(&mut tx, &member).await?;
    if let Some(receipt) = replay(&mut tx, request_id, command, &member, &payload).await? {
        tx.commit().await.map_err(|_| WriteError::Unavailable)?;
        return Ok((status_for(&receipt), receipt));
    }
    // The account row serializes both edits with account handovers.
    let base = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT device_code,status FROM linggan_ops_account WHERE account_ref=$1 \
         AND source_system='content_workbench' AND ledger_state='in_ledger' FOR UPDATE",
    )
    .bind(account_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let Some((base_device, base_status)) = base else {
        return rejected(
            tx,
            request_id,
            command,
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
            command,
            &member,
            &payload,
            Some(account_ref),
            None,
            "ops_native_forbidden",
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    let (base_value, read_sql, insert_sql) = match field {
        Field::Device => (
            base_device,
            "SELECT version,device_code FROM linggan_ops_imported_account_device_change WHERE account_ref=$1 ORDER BY version DESC LIMIT 1",
            "INSERT INTO linggan_ops_imported_account_device_change (account_ref,version,previous_device_code,device_code,request_ref) VALUES($1,$2,$3,$4,$5)",
        ),
        Field::Status => (
            base_status,
            "SELECT version,status FROM linggan_ops_imported_account_status_current WHERE account_ref=$1",
            "INSERT INTO linggan_ops_imported_account_status_change (account_ref,version,previous_status,status,request_ref) VALUES($1,$2,$3,$4,$5)",
        ),
    };
    let (version, previous) = sqlx::query_as::<_, (i64, Option<String>)>(read_sql)
        .bind(account_ref)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| WriteError::Unavailable)?
        .unwrap_or((1, base_value));
    if version != expected_version {
        return stale_for(
            tx,
            request_id,
            command,
            &member,
            &payload,
            account_ref,
            version,
            "ops_native_version_stale",
        )
        .await;
    }
    if previous == value {
        let receipt = unchanged(
            request_id,
            command,
            &member,
            &payload,
            account_ref,
            version,
            unchanged_code,
        );
        insert_receipt(&mut tx, &receipt).await?;
        tx.commit().await.map_err(|_| WriteError::Unavailable)?;
        return Ok((StatusCode::OK, receipt.receipt));
    }
    let receipt = accepted(
        request_id,
        command,
        &member,
        &payload,
        account_ref,
        version + 1,
    );
    insert_receipt(&mut tx, &receipt).await?;
    sqlx::query(insert_sql)
        .bind(account_ref)
        .bind(version + 1)
        .bind(previous)
        .bind(value)
        .bind(request_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| WriteError::Unavailable)?;
    tx.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((StatusCode::OK, receipt.receipt))
}
