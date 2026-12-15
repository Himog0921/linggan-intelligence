//! 发布记录页读数条 (OPS-HTTP-001 §3). Months are Beijing calendar months.

use linggan_storage_postgres::Database;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use super::{
    LATEST_VIEWS_CTE, OpsAsOf, OpsBusiness, OpsReadError, ensure_business, read_ops_as_of,
};
use crate::ops_ledger::XHS_HIT_VIEW_THRESHOLD;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsNotConnected {
    pub state: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsUnscoped {
    pub value: Option<i64>,
    pub scope: &'static str,
}

/// `as_of` remains historical-import provenance only. `native_data_present` tells the caller that
/// it may safely render recorded Operations facts even when no historical import has happened.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsSummary {
    pub as_of: Option<OpsAsOf>,
    pub native_data_present: bool,
    pub month: String,
    pub active_accounts: Option<i64>,
    pub ledger_accounts: Option<i64>,
    pub month_published: Option<i64>,
    pub effective_publication: OpsNotConnected,
    pub month_followers_gained: OpsUnscoped,
    pub month_hits: Option<i64>,
}

pub async fn read_ops_summary(
    database: &Database,
    business: OpsBusiness,
) -> Result<OpsSummary, OpsReadError> {
    read_ops_summary_scoped(database, business, None).await
}

pub async fn read_ops_summary_scoped(
    database: &Database,
    business: OpsBusiness,
    member_refs: Option<&[Uuid]>,
) -> Result<OpsSummary, OpsReadError> {
    ensure_business(database, business).await?;
    let as_of = read_ops_as_of(database).await?;
    let month: String =
        sqlx::query_scalar("SELECT to_char(now() AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM')")
            .fetch_one(database.pool())
            .await?;
    let not_connected = OpsNotConnected {
        state: "not_connected",
    };
    let native_data_present: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_ops_account \
                         WHERE source_system='linggan_native' AND native_record_state='active' \
                           AND ($1::uuid[] IS NULL OR current_responsible_member_ref=ANY($1))) \
             OR EXISTS (SELECT 1 FROM linggan_ops_publication \
                         WHERE source_system='linggan_native' AND native_record_state='active' \
                           AND ($1::uuid[] IS NULL OR native_publisher_member_ref=ANY($1) \
                                OR account_ref IN (SELECT account_ref FROM linggan_ops_account WHERE current_responsible_member_ref=ANY($1)))) \
             OR EXISTS (SELECT 1 FROM linggan_ops_daily_report \
                         WHERE source_system='linggan_native' AND missing_since_batch_ref IS NULL \
                           AND ($1::uuid[] IS NULL OR native_member_ref=ANY($1)))",
    )
    .bind(member_refs)
    .fetch_one(database.pool())
    .await?;
    if as_of.is_none() && !native_data_present {
        return Ok(OpsSummary {
            as_of,
            native_data_present,
            month,
            active_accounts: None,
            ledger_accounts: None,
            month_published: None,
            effective_publication: not_connected,
            month_followers_gained: OpsUnscoped {
                value: None,
                scope: "all_businesses",
            },
            month_hits: None,
        });
    }
    let accounts = sqlx::query(
        "SELECT count(*) FILTER (WHERE coalesce(operating.status,account.status) IN ('active', 'warming')) AS active, count(*) AS total \
           FROM linggan_ops_account account \
           LEFT JOIN linggan_ops_imported_account_status_current operating \
             ON operating.account_ref=account.account_ref AND account.source_system='content_workbench' \
          WHERE ((account.source_system='content_workbench' AND account.ledger_state='in_ledger') \
             OR (account.source_system='linggan_native' AND account.native_record_state='active')) \
            AND ($1::uuid IS NULL OR account.domain_ref = $1) \
            AND ($2::uuid[] IS NULL OR account.current_responsible_member_ref=ANY($2))",
    )
    .bind(business.domain_ref())
    .bind(member_refs)
    .fetch_one(database.pool())
    .await?;
    let identities = super::OPS_NOTE_IDENTITIES;
    let publications = sqlx::query(sqlx::AssertSqlSafe(format!(
        "WITH {LATEST_VIEWS_CTE}, {identities} \
         SELECT count(*) AS published, \
                count(*) FILTER (WHERE p.platform = 'xhs' AND lv.view_count >= $2) AS hits \
           FROM linggan_ops_publication p \
           LEFT JOIN linggan_ops_account a ON a.account_ref = p.account_ref \
           LEFT JOIN latest_views lv ON lv.publication_ref = p.publication_ref \
          WHERE NOT EXISTS (SELECT 1 FROM ops_note_rank dup WHERE dup.publication_ref=p.publication_ref AND dup.registration_rank>1) AND p.merged_into_ref IS NULL AND p.missing_since_batch_ref IS NULL \
            AND (p.source_system <> 'linggan_native' OR p.native_record_state = 'active') \
            AND ($1::uuid IS NULL OR a.domain_ref = $1) \
            AND to_char(coalesce(p.published_business_date,p.native_published_on), 'YYYY-MM') = $3 \
            AND ($4::uuid[] IS NULL OR (p.source_system='linggan_native' AND (p.native_publisher_member_ref=ANY($4) OR a.current_responsible_member_ref=ANY($4))) \
                 OR (p.source_system='content_workbench' AND (SELECT resolution.resolved_member_ref \
                      FROM linggan_ops_historical_owner_resolution resolution \
                     WHERE resolution.publication_ref=p.publication_ref \
                     ORDER BY resolution.decided_at DESC,resolution.resolution_ref DESC LIMIT 1)=ANY($4)))"
    )))
    .bind(business.domain_ref())
    .bind(XHS_HIT_VIEW_THRESHOLD)
    .bind(&month)
    .bind(member_refs)
    .fetch_one(database.pool())
    .await?;
    // Daily reports are kept per operator, not per business; with no row this month the sum is
    // unknown rather than zero.
    let followers: Option<i64> = sqlx::query_scalar(
        "SELECT sum(followers_gained)::bigint FROM linggan_ops_daily_report \
          WHERE missing_since_batch_ref IS NULL AND push_cards_count IS NULL AND to_char(business_date, 'YYYY-MM') = $1 \
            AND ($2::uuid[] IS NULL OR (source_system='linggan_native' AND native_member_ref=ANY($2)) \
                 OR (source_system='content_workbench' AND (SELECT resolution.resolved_member_ref \
                      FROM linggan_ops_historical_owner_resolution resolution \
                     WHERE resolution.daily_ref=linggan_ops_daily_report.daily_ref \
                     ORDER BY resolution.decided_at DESC,resolution.resolution_ref DESC LIMIT 1)=ANY($2)))",
    )
    .bind(&month)
    .bind(member_refs)
    .fetch_one(database.pool())
    .await?;
    Ok(OpsSummary {
        as_of,
        native_data_present,
        month,
        active_accounts: Some(accounts.try_get("active")?),
        ledger_accounts: Some(accounts.try_get("total")?),
        month_published: Some(publications.try_get("published")?),
        effective_publication: not_connected,
        month_followers_gained: OpsUnscoped {
            value: followers,
            scope: "all_businesses",
        },
        month_hits: Some(publications.try_get("hits")?),
    })
}
