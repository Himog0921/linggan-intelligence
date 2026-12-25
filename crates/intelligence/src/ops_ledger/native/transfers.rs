use super::*;

/// Transfer the current operational owner without touching imported attribution or historical
/// publication ownership.  A lead may move an account only within the group they currently
/// manage; only an administrator may leave it explicitly unassigned for later takeover.
pub async fn write_account_responsibility(
    database: &linggan_storage_postgres::Database,
    member: AuthenticatedMember,
    account_ref: Uuid,
    body: TransferAccountResponsibilityBody,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let raw_payload = raw_payload(&json!({ "accountRef": account_ref, "body": body }))?;
    let request_id = body.request_id;
    let reason = body.reason.trim().to_owned();
    if body.expected_version < 1 || reason.is_empty() || reason.len() > 1000 {
        return reject_invalid_input(
            database,
            &member,
            request_id,
            "account_responsibility_transfer",
            &raw_payload,
            "ops_native_responsibility_invalid",
        )
        .await;
    }
    let payload = digest(json!({
        "accountRef": account_ref,
        "nextMemberRef": body.next_member_ref,
        "expectedVersion": body.expected_version,
        "reason": reason,
    }));
    let command = WriteCommand::new(request_id, "account_responsibility_transfer", &member, &payload);
    let transaction = match begin_transfer(database, &command, body.next_member_ref).await? {
        WriteStart::Pending(tx) => tx,
        WriteStart::Replayed(receipt) => return Ok((replay_disposition(&receipt), receipt)),
    };
    apply_transfer(transaction, &command, account_ref, body, &reason).await
}

async fn begin_transfer(
    database: &linggan_storage_postgres::Database,
    command: &WriteCommand<'_>,
    next_member_ref: Option<Uuid>,
) -> Result<WriteStart, WriteError> {
    let member = command.member;
    let mut transaction = database.pool().begin().await.map_err(|_| WriteError::Unavailable)?;
    if let Some(next) = next_member_ref.filter(|next| *next != member.member_ref) {
        // Offboarding locks all affected members in UUID order before touching accounts.
        sqlx::query_scalar::<_, Uuid>(
            "SELECT member_ref FROM linggan_ops_member WHERE member_ref=ANY($1)
              ORDER BY member_ref FOR SHARE",
        )
        .bind(vec![member.member_ref, next])
        .fetch_all(&mut *transaction)
        .await
        .map_err(|_| WriteError::Unavailable)?;
    }
    command.check_replay(transaction).await
}

async fn can_transfer(
    transaction: &mut Transaction<'_, Postgres>,
    member: &AuthenticatedMember,
    previous_member_ref: Option<Uuid>,
    next_member_ref: Option<Uuid>,
) -> Result<bool, WriteError> {
    let allowed = if member.role == "admin" {
        true
    } else if member.role == "lead" {
        match (previous_member_ref, next_member_ref) {
            (Some(previous_member_ref), Some(next_member_ref)) => {
                same_active_group(transaction, member.member_ref, previous_member_ref).await?
                    && same_active_group(transaction, member.member_ref, next_member_ref).await?
            }
            _ => false,
        }
    } else {
        false
    };
    Ok(allowed)
}

async fn apply_transfer(
    mut transaction: Transaction<'_, Postgres>,
    command: &WriteCommand<'_>,
    account_ref: Uuid,
    body: TransferAccountResponsibilityBody,
    reason: &str,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let member = command.member;
    let request_id = command.request_ref;
    let target_state: Option<String> = if let Some(next_member_ref) = body.next_member_ref {
        sqlx::query_scalar("SELECT state FROM linggan_ops_member WHERE member_ref=$1 FOR SHARE")
            .bind(next_member_ref)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(|_| WriteError::Unavailable)?
    } else {
        None
    };
    let account: Option<(Option<Uuid>, i64)> = sqlx::query_as(
        "SELECT current_responsible_member_ref,responsibility_version \
         FROM linggan_ops_account \
         WHERE account_ref=$1 AND ((source_system='linggan_native' AND native_record_state='active') \
              OR (source_system='content_workbench' AND ledger_state='in_ledger')) \
         FOR UPDATE",
    )
    .bind(account_ref)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let Some((previous_member_ref, current_version)) = account else {
        return command
            .rejected(transaction, Some(account_ref), None, "ops_native_account_not_found", Disposition::Missing)
            .await;
    };
    if body.expected_version != current_version {
        return command
            .stale_for(transaction, account_ref, current_version, "ops_native_responsibility_version_stale")
            .await;
    }
    if body.next_member_ref.is_some() {
        match target_state.as_deref() {
            Some("active") => {}
            Some(_) => {
                return command
                    .rejected(
                        transaction,
                        Some(account_ref),
                        Some(current_version),
                        "ops_native_responsibility_target_inactive",
                        Disposition::Invalid,
                    )
                    .await;
            }
            None => {
                return command
                    .rejected(
                        transaction,
                        Some(account_ref),
                        Some(current_version),
                        "ops_native_responsibility_target_not_found",
                        Disposition::Missing,
                    )
                    .await;
            }
        }
    }
    if !can_transfer(&mut transaction, member, previous_member_ref, body.next_member_ref).await? {
        return command
            .rejected(
                transaction,
                Some(account_ref),
                Some(current_version),
                "ops_native_forbidden",
                Disposition::Forbidden,
            )
            .await;
    }
    if previous_member_ref == body.next_member_ref {
        let receipt = command.unchanged(account_ref, current_version, "ops_native_responsibility_unchanged");
        return finish_receipt(transaction, receipt, Disposition::Applied).await;
    }
    let resulting_version = persist_responsibility(
        &mut transaction,
        account_ref,
        previous_member_ref,
        body.next_member_ref,
        current_version,
        ResponsibilityAudit {
            actor_ref: member.member_ref,
            request_ref: request_id,
            reason,
            deactivation_request_ref: None,
        },
    )
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let receipt = command.accepted(account_ref, resulting_version);
    finish_receipt(transaction, receipt, Disposition::Applied).await
}
