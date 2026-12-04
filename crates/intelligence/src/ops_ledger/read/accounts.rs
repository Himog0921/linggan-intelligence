//! 账号管理 list (OPS-HTTP-001 §3): accounts in the ledger, ordered like the workbench.

use linggan_storage_postgres::Database;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use super::{OpsAsOf, OpsBusiness, OpsReadError, ensure_business, read_ops_as_of};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OpsHealth {
    /// Account health is filled in by operators (Mog 2026-10-13); nothing is filled before D4b.
    pub state: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsAccountItem {
    pub r#ref: Uuid,
    pub source_id: String,
    /// `imported` records came from the historical workbench export; `native` records were
    /// created in Operations.  Keep provenance visible instead of making them look identical.
    pub source: &'static str,
    pub platform: String,
    pub name: String,
    pub profile_url: Option<String>,
    pub device_code: Option<String>,
    pub follower_count: Option<i64>,
    pub ip_location: Option<String>,
    /// The Linggan member responsible now. This is deliberately separate from the historical
    /// workbench operator name below, which stays immutable provenance on imported rows.
    pub current_responsible_member_ref: Option<Uuid>,
    pub current_responsible_name: Option<String>,
    pub pending_from_member_ref: Option<Uuid>,
    pub responsibility_version: i64,
    /// Native writes use this compare-and-swap version; imported rows intentionally have none.
    pub native_version: Option<i64>,
    /// An archived native row remains visible for an explicit, receipt-bound restore.
    pub native_state: Option<String>,
    pub handle: Option<String>,
    pub operator: Option<String>,
    pub status: Option<String>,
    pub health: OpsHealth,
    pub is_retained: Option<bool>,
    pub notes: Option<String>,
}

/// A person tab on 账号管理: an active member who is currently responsible for at least one
/// listed account. Tabs carry the member ref because display names are not unique.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsResponsibleTab {
    pub member_ref: Uuid,
    pub display_name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsAccountPage {
    pub as_of: Option<OpsAsOf>,
    /// Counts follow the same business, responsible-member and pending filters as `items`
    /// (Mog 2026-12-04: 计数跟着页签走).
    pub total: i64,
    /// 运营中: status `active` on a usable row. 养号中 is its own status and is not counted here,
    /// so this number matches the status column (Mog 2026-12-04: 统一叫运营中).
    pub active: i64,
    pub responsibles: Vec<OpsResponsibleTab>,
    pub items: Vec<OpsAccountItem>,
}

pub async fn read_ops_accounts(
    database: &Database,
    business: OpsBusiness,
    responsible: Option<Uuid>,
) -> Result<OpsAccountPage, OpsReadError> {
    read_ops_accounts_scoped(database, business, responsible, None).await
}

pub async fn read_ops_accounts_scoped(
    database: &Database,
    business: OpsBusiness,
    responsible: Option<Uuid>,
    member_refs: Option<&[Uuid]>,
) -> Result<OpsAccountPage, OpsReadError> {
    read_ops_accounts_filtered(database, business, responsible, member_refs, None).await
}

pub async fn read_ops_accounts_filtered(
    database: &Database,
    business: OpsBusiness,
    responsible: Option<Uuid>,
    member_refs: Option<&[Uuid]>,
    pending_from: Option<Uuid>,
) -> Result<OpsAccountPage, OpsReadError> {
    ensure_business(database, business).await?;
    let scope = sqlx::query(
        "SELECT count(*) AS total, count(*) FILTER (WHERE a.status = 'active'
               AND (a.source_system='content_workbench' OR a.native_record_state='active')) AS active
           FROM linggan_ops_account a
           LEFT JOIN linggan_ops_member responsible ON responsible.member_ref=a.current_responsible_member_ref
          WHERE ((a.source_system='content_workbench' AND a.ledger_state='in_ledger') OR a.source_system='linggan_native')
            AND ($1::uuid IS NULL OR a.domain_ref=$1)
            AND ($2::uuid[] IS NULL OR (responsible.state='active' AND responsible.member_ref=ANY($2)))
            AND ($3::uuid IS NULL OR (responsible.state='disabled' AND responsible.member_ref=$3
              AND (a.source_system='content_workbench' OR a.native_record_state='active')))
            AND ($4::uuid IS NULL OR (responsible.state='active' AND responsible.member_ref=$4))",
    )
    .bind(business.domain_ref())
    .bind(member_refs)
    .bind(pending_from)
    .bind(responsible)
    .fetch_one(database.pool())
    .await?;
    let rows = sqlx::query(
        "SELECT account.account_ref, account.source_record_id, account.source_system, account.platform, account.account_name, \
                account.profile_url, account.device_code, account.follower_count, account.ip_location, \
                CASE WHEN responsible.state='active' THEN responsible.member_ref END AS current_responsible_member_ref, \
                CASE WHEN responsible.state='active' THEN responsible.display_name END AS current_responsible_name, \
                CASE WHEN responsible.state='disabled' THEN responsible.member_ref END AS pending_from_member_ref, \
                account.responsibility_version, account.native_version, account.native_record_state, account.handle, \
                account.operator_name, account.status, account.is_retained, account.notes \
           FROM linggan_ops_account account \
           LEFT JOIN linggan_ops_member responsible \
             ON responsible.member_ref=account.current_responsible_member_ref \
          WHERE ((account.source_system='content_workbench' AND account.ledger_state='in_ledger') \
             OR account.source_system='linggan_native') \
            AND ($1::uuid IS NULL OR account.domain_ref = $1) \
            AND ($2::uuid IS NULL OR (responsible.state='active' AND responsible.member_ref = $2)) \
            AND ($3::uuid[] IS NULL OR (responsible.state='active' AND responsible.member_ref=ANY($3))) \
            AND ($4::uuid IS NULL OR (responsible.state='disabled' AND responsible.member_ref=$4 \
              AND (account.source_system='content_workbench' OR account.native_record_state='active'))) \
          ORDER BY CASE WHEN responsible.state='active' THEN responsible.display_name END NULLS LAST, \
                   account.platform, account.account_name, account.account_ref",
    )
    .bind(business.domain_ref())
    .bind(responsible)
    .bind(member_refs)
    .bind(pending_from)
    .fetch_all(database.pool())
    .await?;
    let items = rows
        .into_iter()
        .map(|row| {
            Ok(OpsAccountItem {
                r#ref: row.try_get("account_ref")?,
                source_id: row.try_get("source_record_id")?,
                source: source(row.try_get("source_system")?)?,
                platform: row.try_get("platform")?,
                name: row.try_get("account_name")?,
                profile_url: row.try_get("profile_url")?,
                device_code: row.try_get("device_code")?,
                follower_count: row.try_get("follower_count")?,
                ip_location: row.try_get("ip_location")?,
                current_responsible_member_ref: row.try_get("current_responsible_member_ref")?,
                current_responsible_name: row.try_get("current_responsible_name")?,
                pending_from_member_ref: row.try_get("pending_from_member_ref")?,
                responsibility_version: row.try_get("responsibility_version")?,
                native_version: row.try_get("native_version")?,
                native_state: row.try_get("native_record_state")?,
                handle: row.try_get("handle")?,
                operator: row.try_get("operator_name")?,
                status: row.try_get("status")?,
                health: OpsHealth {
                    state: "not_filled",
                },
                is_retained: row.try_get("is_retained")?,
                notes: row.try_get("notes")?,
            })
        })
        .collect::<Result<Vec<_>, OpsReadError>>()?;
    // Tabs list who is responsible now, within the same business/scope/pending filters but
    // ignoring the selected tab itself, so every person stays reachable after a handover.
    let responsibles = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT DISTINCT responsible.member_ref, responsible.display_name FROM linggan_ops_account a \
            JOIN linggan_ops_member responsible ON responsible.member_ref=a.current_responsible_member_ref \
              AND responsible.state='active' \
          WHERE ((a.source_system='content_workbench' AND a.ledger_state='in_ledger') \
             OR a.source_system='linggan_native') \
            AND ($1::uuid IS NULL OR a.domain_ref = $1) \
            AND ($2::uuid[] IS NULL OR responsible.member_ref=ANY($2)) \
            AND $3::uuid IS NULL \
          ORDER BY 2, 1",
    )
    .bind(business.domain_ref())
    .bind(member_refs)
    .bind(pending_from)
    .fetch_all(database.pool())
    .await?
    .into_iter()
    .map(|(member_ref, display_name)| OpsResponsibleTab { member_ref, display_name })
    .collect();
    Ok(OpsAccountPage {
        as_of: read_ops_as_of(database).await?,
        total: scope.try_get("total")?,
        active: scope.try_get("active")?,
        responsibles,
        items,
    })
}

fn source(source_system: String) -> Result<&'static str, OpsReadError> {
    match source_system.as_str() {
        "content_workbench" => Ok("imported"),
        "linggan_native" => Ok("native"),
        _ => Err(OpsReadError::InvalidParameter("account_source")),
    }
}
