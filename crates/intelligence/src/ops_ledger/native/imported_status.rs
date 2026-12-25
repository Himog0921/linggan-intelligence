use super::*;

const COMMAND: &str = "account_status_update";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatusUpdate {
    request_id: Uuid,
    expected_version: i64,
    status: String,
}

pub async fn write_status(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    account_ref: Uuid,
    body: StatusUpdate,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let StatusUpdate { request_id, expected_version, status } = body;
    let raw = raw_payload(&json!({
        "accountRef": account_ref,
        "body": { "requestId": request_id, "expectedVersion": expected_version, "status": status },
    }))?;
    if expected_version < 1 || !matches!(status.as_str(), "active" | "warming" | "paused") {
        return reject_invalid_input(database, &member, request_id, COMMAND, &raw, "ops_native_account_status_invalid")
            .await;
    }
    let payload = digest(json!({
        "accountRef": account_ref, "expectedVersion": expected_version, "status": status,
    }));
    let command = WriteCommand::new(request_id, COMMAND, &member, &payload);
    let mut tx = match command.begin(database).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };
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
        return command
            .rejected(tx, Some(account_ref), None, "ops_native_account_not_editable", Disposition::Missing)
            .await;
    };
    if !can_write_account(&mut tx, &member, account_ref).await? {
        return command.rejected(tx, Some(account_ref), None, "ops_native_forbidden", Disposition::Forbidden).await;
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
        return command.stale_for(tx, account_ref, version, "ops_native_version_stale").await;
    }
    if previous.as_deref() == Some(status.as_str()) {
        let receipt = command.unchanged(account_ref, version, "ops_native_account_status_unchanged");
        return finish_receipt(tx, receipt, Disposition::Applied).await;
    }
    let receipt = command.accepted(account_ref, version + 1);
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
    Ok((Disposition::Applied, receipt.receipt))
}
