//! Native Operations commands own the transaction, current session checks and receipts.
//! The HTTP adapter supplies the authenticated actor and translates the disposition.
use super::{account_profile, has_xhs_signature, xhs_author_id, xhs_note_id, xhs_profile_id};
use crate::{
    creation_assets,
    ops_team::{AuthenticatedMember, ResponsibilityAudit, lock_active_member, member_scope, persist_responsibility},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

mod accounts;
mod daily;
mod imported_device;
mod imported_status;
mod input;
mod locators;
mod publication_edit;
mod publications;
mod reports;
mod transfers;

pub use accounts::{write_account, write_account_lifecycle, write_account_update};
pub use daily::write_daily_report;
pub use imported_device::{DeviceUpdate, write_device};
pub use imported_status::{StatusUpdate, write_status};
pub use input::*;
pub use locators::write_execution_locator;
pub use publication_edit::{ChangeRequest, write_operator_edit};
pub use publications::{read_publication_link_checks, write_publication};
use publications::{xhs_note_conflict, xhs_publication_note};
use reports::{PublicationReport, insert_publication_report};
pub use reports::{write_cover_click_rate_report, write_view_report};
pub use transfers::write_account_responsibility;

#[derive(Clone, Copy)]
pub enum Disposition {
    Applied,
    Created,
    Missing,
    Forbidden,
    Conflict,
    Invalid,
    Unavailable,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandReceipt {
    request_ref: Uuid,
    outcome: String,
    code: String,
    record_ref: Option<Uuid>,
    resulting_version: Option<i64>,
    replayed: bool,
}

pub enum WriteError {
    SessionChanged,
    Invalid(&'static str),
    Unavailable,
}

impl CommandReceipt {
    pub fn invalid_row(request_ref: Uuid, code: &str) -> Self {
        Self {
            request_ref,
            outcome: "rejected".to_owned(),
            code: code.to_owned(),
            record_ref: None,
            resulting_version: None,
            replayed: false,
        }
    }
}

enum WriteStart {
    Pending(Transaction<'static, Postgres>),
    Replayed(CommandReceipt),
}

async fn require_current_writer(
    tx: &mut Transaction<'_, Postgres>,
    member: &AuthenticatedMember,
) -> Result<(), WriteError> {
    if !lock_active_member(tx, member).await.map_err(|_| WriteError::Unavailable)? {
        return Err(WriteError::SessionChanged);
    }
    Ok(())
}

async fn replay(
    transaction: &mut Transaction<'_, Postgres>,
    request_ref: Uuid,
    command_kind: &str,
    member: &AuthenticatedMember,
    payload: &[u8; 32],
) -> Result<Option<CommandReceipt>, WriteError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(request_ref.to_string())
        .execute(&mut **transaction)
        .await
        .map_err(|_| WriteError::Unavailable)?;
    type StoredReceiptRow = (Uuid, String, Uuid, Vec<u8>, String, Option<Uuid>, Option<i64>, String);
    let row: Option<StoredReceiptRow> = sqlx::query_as(
        "SELECT request_ref,command_kind,actor_member_ref,payload_sha256,outcome,record_ref,resulting_version,outcome_code \
         FROM linggan_ops_native_write_request WHERE request_ref=$1",
    )
    .bind(request_ref)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?;
    let Some(row) = row else { return Ok(None) };
    let (
        stored_request_ref,
        stored_command_kind,
        stored_actor_member_ref,
        stored_payload,
        outcome,
        record_ref,
        resulting_version,
        outcome_code,
    ) = row;
    if stored_command_kind != command_kind || stored_actor_member_ref != member.member_ref || stored_payload != payload
    {
        return Err(WriteError::Invalid("ops_native_request_conflict"));
    }
    Ok(Some(CommandReceipt {
        request_ref: stored_request_ref,
        outcome,
        code: outcome_code,
        record_ref,
        resulting_version,
        replayed: true,
    }))
}

struct WriteCommand<'a> {
    request_ref: Uuid,
    command_kind: &'static str,
    member: &'a AuthenticatedMember,
    payload: &'a [u8; 32],
}

impl<'a> WriteCommand<'a> {
    fn new(
        request_ref: Uuid,
        command_kind: &'static str,
        member: &'a AuthenticatedMember,
        payload: &'a [u8; 32],
    ) -> Self {
        Self { request_ref, command_kind, member, payload }
    }

    // Ordinary commands recheck the session before replay. Invalid input uses
    // the separate raw-payload replay path in reject_invalid_input.
    // Transfers lock both members in UUID order first, then call check_replay directly.
    async fn begin(&self, database: &linggan_storage_postgres::Database) -> Result<WriteStart, WriteError> {
        let tx = database.pool().begin().await.map_err(|_| WriteError::Unavailable)?;
        self.check_replay(tx).await
    }

    async fn check_replay(&self, mut tx: Transaction<'static, Postgres>) -> Result<WriteStart, WriteError> {
        let Self { request_ref, command_kind, member, payload } = *self;
        require_current_writer(&mut tx, member).await?;
        if let Some(receipt) = replay(&mut tx, request_ref, command_kind, member, payload).await? {
            tx.commit().await.map_err(|_| WriteError::Unavailable)?;
            return Ok(WriteStart::Replayed(receipt));
        }
        Ok(WriteStart::Pending(tx))
    }

    fn pending(
        &self,
        outcome: &str,
        code: &str,
        record_ref: Option<Uuid>,
        resulting_version: Option<i64>,
    ) -> PendingReceipt {
        PendingReceipt {
            receipt: CommandReceipt {
                request_ref: self.request_ref,
                outcome: outcome.to_owned(),
                code: code.to_owned(),
                record_ref,
                resulting_version,
                replayed: false,
            },
            command_kind: self.command_kind,
            actor_member_ref: self.member.member_ref,
            payload: *self.payload,
        }
    }

    fn accepted(&self, record: Uuid, version: i64) -> PendingReceipt {
        self.pending("accepted", "accepted", Some(record), Some(version))
    }

    fn unchanged(&self, record: Uuid, version: i64, code: &'static str) -> PendingReceipt {
        self.pending("unchanged", code, Some(record), Some(version))
    }

    async fn rejected(
        &self,
        tx: Transaction<'_, Postgres>,
        record: Option<Uuid>,
        version: Option<i64>,
        code: &'static str,
        status: Disposition,
    ) -> Result<(Disposition, CommandReceipt), WriteError> {
        finish_receipt(tx, self.pending("rejected", code, record, version), status).await
    }

    async fn stale_for(
        &self,
        tx: Transaction<'_, Postgres>,
        record: Uuid,
        version: i64,
        code: &'static str,
    ) -> Result<(Disposition, CommandReceipt), WriteError> {
        let receipt = self.pending("stale", code, Some(record), Some(version));
        finish_receipt(tx, receipt, Disposition::Conflict).await
    }
}

async fn finish_receipt(
    mut transaction: Transaction<'_, Postgres>,
    receipt: PendingReceipt,
    status: Disposition,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    insert_receipt(&mut transaction, &receipt).await?;
    transaction.commit().await.map_err(|_| WriteError::Unavailable)?;
    Ok((status, receipt.receipt))
}

struct PendingReceipt {
    receipt: CommandReceipt,
    command_kind: &'static str,
    actor_member_ref: Uuid,
    payload: [u8; 32],
}

async fn insert_receipt(
    transaction: &mut Transaction<'_, Postgres>,
    pending: &PendingReceipt,
) -> Result<(), WriteError> {
    sqlx::query(
        "INSERT INTO linggan_ops_native_write_request \
         (request_ref,command_kind,actor_member_ref,payload_sha256,outcome,record_ref,resulting_version,outcome_code) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(pending.receipt.request_ref)
    .bind(pending.command_kind)
    .bind(pending.actor_member_ref)
    .bind(pending.payload.as_slice())
    .bind(&pending.receipt.outcome)
    .bind(pending.receipt.record_ref)
    .bind(pending.receipt.resulting_version)
    .bind(&pending.receipt.code)
    .execute(&mut **transaction)
    .await
    .map_err(|error| {
        eprintln!(
            "ops native receipt unavailable: command_kind={} database_kind={:?}",
            pending.command_kind,
            error.as_database_error().and_then(|value| value.code())
        );
        WriteError::Unavailable
    })?;
    Ok(())
}

async fn reject_invalid_input(
    database: &linggan_storage_postgres::Database,
    member: &AuthenticatedMember,
    request_ref: Uuid,
    command_kind: &'static str,
    payload: &[u8; 32],
    code: &'static str,
) -> Result<(Disposition, CommandReceipt), WriteError> {
    let mut transaction = database.pool().begin().await.map_err(|_| WriteError::Unavailable)?;
    if let Some(receipt) = replay(&mut transaction, request_ref, command_kind, member, payload).await? {
        transaction.commit().await.map_err(|_| WriteError::Unavailable)?;
        return Ok((replay_disposition(&receipt), receipt));
    }
    WriteCommand::new(request_ref, command_kind, member, payload)
        .rejected(transaction, None, None, code, Disposition::Invalid)
        .await
}

async fn lock_platform_identity(
    transaction: &mut Transaction<'_, Postgres>,
    platform: &str,
    identity: &str,
) -> Result<(), WriteError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))")
        .bind(format!("ops-native-account:{platform}:{identity}"))
        .execute(&mut **transaction)
        .await
        .map_err(|_| WriteError::Unavailable)?;
    Ok(())
}

async fn account_for_publication(
    transaction: &mut Transaction<'_, Postgres>,
    account_ref: Uuid,
) -> Result<Option<(String, Uuid, bool, Option<Uuid>)>, WriteError> {
    sqlx::query_as(
        "SELECT platform,domain_ref,(source_system='linggan_native' AND native_record_state='active') \
         OR (source_system='content_workbench' AND ledger_state='in_ledger') AS active, \
         current_responsible_member_ref \
         FROM linggan_ops_account WHERE account_ref=$1 FOR SHARE",
    )
    .bind(account_ref)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)
}

async fn can_write_account(
    transaction: &mut Transaction<'_, Postgres>,
    member: &AuthenticatedMember,
    account_ref: Uuid,
) -> Result<bool, WriteError> {
    if member.role == "admin" {
        return Ok(true);
    }
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT current_responsible_member_ref FROM linggan_ops_account WHERE account_ref=$1 FOR SHARE",
    )
    .bind(account_ref)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)?
    .flatten();
    let Some(owner) = owner else { return Ok(false) };
    if owner == member.member_ref {
        return Ok(true);
    }
    if member.role != "lead" {
        return Ok(false);
    }
    same_active_group(transaction, member.member_ref, owner).await
}

async fn same_active_group(
    transaction: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    owner: Uuid,
) -> Result<bool, WriteError> {
    sqlx::query_scalar(
        "WITH latest AS (SELECT DISTINCT ON (member_ref) member_ref,group_ref,action \
                         FROM linggan_ops_group_membership_event WHERE member_ref IN ($1,$2) \
                         ORDER BY member_ref,occurred_at DESC,event_ref DESC) \
         SELECT EXISTS (SELECT 1 FROM latest a JOIN latest o ON a.group_ref=o.group_ref \
                        JOIN linggan_ops_group g ON g.group_ref=a.group_ref \
                        JOIN linggan_ops_member current_owner ON current_owner.member_ref=o.member_ref AND current_owner.state='active' \
                        WHERE a.member_ref=$1 AND o.member_ref=$2 AND a.action='joined' \
                          AND o.action='joined' AND g.state='active')",
    )
    .bind(actor)
    .bind(owner)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|_| WriteError::Unavailable)
}

fn replay_disposition(receipt: &CommandReceipt) -> Disposition {
    match receipt.outcome.as_str() {
        "accepted" | "unchanged" => Disposition::Applied,
        "stale" => Disposition::Conflict,
        "rejected" if receipt.code == "ops_native_forbidden" => Disposition::Forbidden,
        "rejected" if receipt.code.ends_with("not_found") => Disposition::Missing,
        "rejected" if receipt.code.ends_with("conflict") => Disposition::Conflict,
        "rejected" => Disposition::Invalid,
        _ => Disposition::Unavailable,
    }
}

fn digest(value: Value) -> [u8; 32] {
    Sha256::digest(value.to_string().as_bytes()).into()
}

fn raw_payload<T: Serialize>(body: &T) -> Result<[u8; 32], WriteError> {
    serde_json::to_value(body).map(digest).map_err(|_| WriteError::Unavailable)
}
