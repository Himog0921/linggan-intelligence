use super::*;

const COMMAND: &str = "account_status_update";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StatusUpdate {
    request_id: Uuid,
    expected_version: i64,
    status: String,
}

pub(super) async fn update(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Path(account_ref): Path<Uuid>,
    Json(body): Json<StatusUpdate>,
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
    body: StatusUpdate,
) -> Result<(StatusCode, CommandReceipt), WriteError> {
    let StatusUpdate {
        request_id,
        expected_version,
        status,
    } = body;
    let raw = raw_payload(&json!({
        "accountRef": account_ref,
        "body": { "requestId": request_id, "expectedVersion": expected_version, "status": status },
    }))?;
    if expected_version < 1 || !matches!(status.as_str(), "active" | "warming" | "paused") {
        return reject_invalid_input(
            database,
            &member,
            request_id,
            COMMAND,
            &raw,
            "ops_native_account_status_invalid",
        )
        .await;
    }
    let payload = digest(json!({
        "accountRef": account_ref, "expectedVersion": expected_version, "status": status,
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
    // The account row serializes status edits with account handovers.
    let base = sqlx::query_scalar::<_, Option<String>>(
        "SELECT status FROM linggan_ops_account WHERE account_ref=$1 \
         AND source_system='content_workbench' AND ledger_state='in_ledger' FOR UPDATE",
    )
    .bind(account_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let Some(base_status) = base else {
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
    let (version, previous) = sqlx::query_as::<_, (i64, Option<String>)>(
        "SELECT version,status FROM linggan_ops_imported_account_status_current WHERE account_ref=$1",
    )
        .bind(account_ref)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| WriteError::Unavailable)?
        .unwrap_or((1, base_status));
    if version != expected_version {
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
    if previous.as_deref() == Some(status.as_str()) {
        let receipt = unchanged(
            request_id,
            COMMAND,
            &member,
            &payload,
            account_ref,
            version,
            "ops_native_account_status_unchanged",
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
        "INSERT INTO linggan_ops_imported_account_status_change \
         (account_ref,version,previous_status,status,request_ref) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(account_ref)
    .bind(version + 1)
    .bind(previous)
    .bind(status)
    .bind(request_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    tx.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((StatusCode::OK, receipt.receipt))
}
