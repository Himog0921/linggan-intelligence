//! Read models behind the 「运营」 pages (OPS-HTTP-001). Read-only: nothing here writes.
//! Only rows present in the latest export count; merged duplicate registrations only appear under
//! their kept record. Unknown stays `None`, never 0.

mod accounts;
mod creation_read;
mod daily;
mod overview;
mod publications;
mod summary;

use linggan_evidence::OPS_COLLECTED_PREVIEW_SQL as COLLECTED_PREVIEW;
use linggan_storage_postgres::Database;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

pub use accounts::{
    OpsAccountItem, OpsAccountPage, OpsResponsibleTab, read_ops_accounts,
    read_ops_accounts_filtered, read_ops_accounts_scoped,
};
pub use creation_read::{
    CreationPublication, creation_publication_directory_in, read_creation_publications,
};
pub use daily::{OpsDailyItem, OpsDailyPage, read_ops_daily, read_ops_daily_scoped};
pub use overview::{
    OpsOverview, OpsOverviewQuery, OpsOverviewTrend, OverviewSlice, read_ops_overview,
    read_ops_overview_trend,
};
pub use publications::{
    OpsPublicationFilter, OpsPublicationItem, OpsPublicationPage, OpsSyncCandidates, OpsViews,
    read_ops_publication_export, read_ops_publication_export_scoped, read_ops_publications,
    read_ops_publications_scoped, read_ops_sync_candidates_scoped,
};
pub use summary::{OpsSummary, read_ops_summary, read_ops_summary_scoped};

/// Lateral projection for publication p. Each reader supplies requested_fields
/// scoped to that publication and the field names it actually needs.
pub(crate) const PUBLICATION_FIELDS: &str = include_str!("read/publication_fields.sql");

/// Shared CTE: the latest view-count report per publication (`value` or `cleared`).
pub(crate) const LATEST_VIEWS_CTE: &str = "latest_views AS ( \
    SELECT DISTINCT ON (publication_ref) publication_ref, report_ref, view_count, \
           to_char(as_of AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS views_as_of \
      FROM linggan_ops_view_report \
     ORDER BY publication_ref, report_sequence DESC)";

/// The business selection of every operations read: all businesses or one domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpsBusiness {
    All,
    Domain(Uuid),
}

impl OpsBusiness {
    /// `None` and `all` mean every business; anything else must be a domain reference.
    pub fn parse(value: Option<&str>) -> Result<Self, OpsReadError> {
        match value.map(str::trim) {
            None | Some("") | Some("all") => Ok(Self::All),
            Some(text) => Uuid::parse_str(text)
                .map(Self::Domain)
                .map_err(|_| OpsReadError::InvalidParameter("domain")),
        }
    }

    pub(super) fn domain_ref(self) -> Option<Uuid> {
        match self {
            Self::All => None,
            Self::Domain(domain_ref) => Some(domain_ref),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OpsReadError {
    #[error("ops_parameter_invalid")]
    InvalidParameter(&'static str),
    #[error("ops_business_not_found")]
    BusinessNotFound,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// When the mirror was last refreshed: the latest applied import batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsAsOf {
    pub exported_at: String,
    /// The same instant in Beijing time, `YYYY-MM-DD HH:MM`: the side-bar foot drops the year,
    /// the CSV export keeps it.
    pub exported_at_beijing: String,
    pub batch_ref: Uuid,
}

/// A business with at least one active historical or native Operations account; only those can be
/// selected. A domain whose accounts were all deleted or archived is history, not a current
/// business.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpsBusinessOption {
    pub domain_ref: Uuid,
    pub name: String,
    pub account_count: i64,
}

pub async fn read_ops_businesses(
    database: &Database,
) -> Result<Vec<OpsBusinessOption>, OpsReadError> {
    read_ops_businesses_scoped(database, None).await
}

/// `None` is administrator scope; a member/lead receives the current group member refs.
/// The scope is supplied by the authenticated HTTP boundary, never by request parameters.
pub async fn read_ops_businesses_scoped(
    database: &Database,
    member_refs: Option<&[Uuid]>,
) -> Result<Vec<OpsBusinessOption>, OpsReadError> {
    list_ops_businesses(database, member_refs, false).await
}

/// Only active businesses already used in the Operations ledger are offered for account entry.
/// This list is independent of account visibility so a member can create their first account.
pub async fn read_ops_account_creation_businesses(
    database: &Database,
) -> Result<Vec<OpsBusinessOption>, OpsReadError> {
    list_ops_businesses(database, None, true).await
}

async fn list_ops_businesses(
    database: &Database,
    member_refs: Option<&[Uuid]>,
    active_only: bool,
) -> Result<Vec<OpsBusinessOption>, OpsReadError> {
    let rows = sqlx::query(
        "SELECT d.domain_ref, d.name, count(*) AS account_count \
           FROM observation_domain d \
           JOIN linggan_ops_account a \
             ON a.domain_ref = d.domain_ref \
            AND ((a.source_system='content_workbench' AND a.ledger_state='in_ledger') \
              OR (a.source_system='linggan_native' AND a.native_record_state='active')) \
            AND ($1::uuid[] IS NULL OR a.current_responsible_member_ref=ANY($1)) \
          WHERE (NOT $2 OR d.status='active') \
          GROUP BY d.domain_ref, d.name, d.created_at \
          ORDER BY d.created_at, d.domain_ref",
    )
    .bind(member_refs)
    .bind(active_only)
    .fetch_all(database.pool())
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(OpsBusinessOption {
                domain_ref: row.try_get("domain_ref")?,
                name: row.try_get("name")?,
                account_count: row.try_get("account_count")?,
            })
        })
        .collect()
}

pub async fn read_ops_as_of(database: &Database) -> Result<Option<OpsAsOf>, OpsReadError> {
    let row = sqlx::query(
        "SELECT batch_ref, to_char(exported_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS exported, \
                to_char(exported_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI') AS exported_beijing \
           FROM linggan_ops_import_batch ORDER BY applied_at DESC, batch_ref DESC LIMIT 1",
    )
    .fetch_optional(database.pool())
    .await?;
    row.map(|row| {
        Ok(OpsAsOf {
            exported_at: row.try_get("exported")?,
            exported_at_beijing: row.try_get("exported_beijing")?,
            batch_ref: row.try_get("batch_ref")?,
        })
    })
    .transpose()
}

/// Work identity never includes a share token. Older registrations can have no parsed ID.
/// Only full XHS note paths qualify, following xhs_note_id. Unknown IDs stay independent.
/// Rank before date filters so a later registration cannot enter a different period twice.
pub const OPS_NOTE_IDENTITIES: &str = r"
    ops_note_identity AS (
        SELECT p.publication_ref,p.account_ref,coalesce(p.published_business_date,p.native_published_on) AS registered,
               p.source_created_at,
               coalesce(p.platform_content_id,
                   (SELECT l.expected_content_id FROM linggan_ops_publication_execution_locator l
                     WHERE l.publication_ref=p.publication_ref AND l.publication_version=p.native_version
                     ORDER BY l.provided_at DESC,l.locator_ref DESC LIMIT 1),
                   substring(btrim(p.publication_url) FROM '^https?://(?:www\.)?xiaohongshu\.com/(?:explore|discovery/item)/([a-f0-9]{24})/*(?:[?#]|$)'),
                   substring(btrim(p.canonical_url) FROM '^https?://(?:www\.)?xiaohongshu\.com/(?:explore|discovery/item)/([a-f0-9]{24})/*(?:[?#]|$)')) AS note_id
          FROM linggan_ops_publication p
         WHERE p.platform='xhs' AND p.merged_into_ref IS NULL AND p.missing_since_batch_ref IS NULL
           AND p.native_record_state IS DISTINCT FROM 'revoked'
    ),
    ops_note_rank AS (
        SELECT publication_ref, row_number() OVER (
            PARTITION BY note_id ORDER BY registered,source_created_at,publication_ref
        ) AS registration_rank
        FROM ops_note_identity WHERE note_id IS NOT NULL
    ),
    ops_duplicate_notes AS (
        SELECT publication_ref FROM ops_note_rank WHERE registration_rank>1
    )";

/// The picker and the row see the same repair action. Links are matched by their full
/// digest, independently of the stable work identity used for deduplication.
pub fn publication_input_issues() -> String {
    let rejected = linggan_evidence::rejected_locator_predicate(
        "encode(coalesce(locator.locator_sha256, sha256(convert_to(p.publication_url,'UTF8'))),'hex')",
    );
    format!("LEFT JOIN ops_duplicate_notes duplicate_note ON duplicate_note.publication_ref=p.publication_ref
             LEFT JOIN LATERAL (
                 SELECT l.locator_sha256 FROM linggan_ops_publication_execution_locator l
                  WHERE l.publication_ref=p.publication_ref AND l.publication_version=p.native_version
                  ORDER BY l.provided_at DESC,l.locator_ref DESC LIMIT 1
             ) locator ON true
             CROSS JOIN LATERAL (
                SELECT CASE WHEN duplicate_note.publication_ref IS NOT NULL THEN 'ops_sync_duplicate_note'
                            WHEN p.platform='xhs' AND {rejected} THEN 'ops_sync_link_rejected'
                       END AS issue
             ) input_check")
}

/// Use one author-checked observation for the date and all three engagement counters.
/// Never borrow individual counters from an earlier observation.
pub const OPS_FIELD_EVIDENCE: &str = "
    LEFT JOIN LATERAL (
        SELECT max(f.value_instant) FILTER (WHERE f.field_name='published_at') AS platform_at,
               max(d.published_at_source_text) FILTER (
                   WHERE p.platform='douyin' AND f.field_name='published_at' AND f.value_instant IS NULL
                     AND d.published_at_source_kind='visible_text' AND d.published_at_source_field='发布时间'
                     AND d.published_at_source_text ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}$'
                     AND pg_input_is_valid(d.published_at_source_text, 'timestamp')
               ) AS publication_time_text,
               max(f.value_count) FILTER (WHERE f.field_name='like_count') AS platform_likes,
               max(f.value_count) FILTER (WHERE f.field_name='collect_count') AS platform_collects,
               max(f.value_count) FILTER (WHERE f.field_name='comment_count') AS platform_comments,
               max(f.observed_at::timestamptz) AS observed_at
          FROM linggan_ops_publication_field_adoption f
          LEFT JOIN linggan_material_content_detail d
            ON p.platform='douyin' AND f.field_name='published_at'
           AND d.package_ref=f.source_package_ref AND d.record_ordinal=f.source_record_ordinal
         WHERE f.projection_ref=observation.projection_ref AND f.source_kind='receipt_detail'
    ) evidence ON true";

/// Only the current order's author-checked image slots can advance its receipt or ledger state.
pub const OPS_SYNC_IMAGE_JOINS: &str = "
           LEFT JOIN collection_work_order_ops_publication_target target ON target.work_order_ref=item.work_order_ref
           LEFT JOIN LATERAL (
             SELECT jsonb_build_object(
               'observed',count(*), 'available',count(*) FILTER (WHERE file.ready),
               'pending',count(*) FILTER (WHERE NOT file.ready AND job.state='pending'),
               'downloading',count(*) FILTER (WHERE NOT file.ready AND job.state='leased'),
               'retrying',count(*) FILTER (WHERE NOT file.ready AND job.state='retry_wait'),
               'failed',count(*) FILTER (WHERE NOT file.ready AND job.state='terminal'),
               'unavailable',count(*) FILTER (WHERE NOT file.ready AND job.state='completed'),
               'collecting',work.queue_state IN ('queued','leased')
             ) AS counts
             FROM linggan_ops_publication_media_projection mp
             JOIN linggan_media_slot slot ON slot.slot_key=mp.slot_key AND slot.role IN ('cover','image')
             LEFT JOIN linggan_media_acquisition_work job ON job.observation_ref=mp.observation_ref
             CROSS JOIN LATERAL (SELECT EXISTS (
               SELECT 1 FROM linggan_media_download_attempt da
               JOIN linggan_media_materialization mat USING(download_attempt_ref)
               JOIN linggan_media_blob blob ON blob.sha256=mat.blob_sha256
               WHERE da.media_observation_ref=mp.observation_ref AND mat.verified_at IS NOT NULL
                 AND blob.mime_type IN ('image/jpeg','image/png','image/webp')
                 AND NOT EXISTS (SELECT 1 FROM linggan_current_material_media_disposition d
                                 WHERE d.slot_key=mp.slot_key OR d.materialization_ref=mat.materialization_ref
                                    OR d.blob_sha256=mat.blob_sha256)
             ) AS ready) file
             WHERE mp.work_order_ref=item.work_order_ref AND mp.publication_ref=item.publication_ref
               AND mp.publication_version=item.publication_version
           ) images ON target.acquire_media AND projection.content_public_ref IS NOT NULL";

/// Both the publication list and the receipt use this state. Terminal work without
/// a qualified projection cannot be waiting for a receipt or a new attempt.
pub const OPS_SYNC_STATE: &str = "CASE
    WHEN item.decision NOT IN ('accepted','existing') THEN 'not_submitted'
    WHEN projection.content_public_ref IS NOT NULL THEN 'material_projected'
    WHEN author_conflict.mismatched THEN 'author_mismatch'
    WHEN receipt.receipt_ref IS NOT NULL AND receipt.execution_effect='LOST_AUTHORITY' THEN 'receipt_lost_authority'
    WHEN work.queue_state='cancelled' THEN 'stopped'
    WHEN work.queue_state='completed' AND task.execution_state='unavailable'
         AND EXISTS (SELECT 1 FROM collection_work_order_lease_task_dispatch_failure failure
                     WHERE failure.task_id=task.task_id AND failure.failure_code='page_unavailable'
                       AND failure.failure_disposition='unavailable') THEN 'detail_page_unavailable'
    WHEN work.queue_state='completed' THEN 'no_qualified_result'
    WHEN receipt.receipt_ref IS NOT NULL AND receipt.execution_effect='COMPLETED_LIVE_STEP' THEN 'receipt_accepted_projection_pending'
    WHEN receipt.receipt_ref IS NOT NULL THEN 'receipt_accepted'
    WHEN package.package_ref IS NOT NULL THEN 'package_pending_receipt'
    WHEN attempt.attempt_id IS NOT NULL THEN 'collecting'
    WHEN task.execution_state='in_progress' THEN 'awaiting_collection'
    WHEN work.queue_state='queued' THEN 'queued'
    WHEN work.queue_state='leased' THEN 'waiting_execution'
    ELSE 'chain_unavailable'
END";

/// A follow-up lease may only contain media. Always trace the detail task, including
/// the author check, independently of later media leases for the same work order.
pub const OPS_SYNC_DETAIL_JOINS: &str = "
    LEFT JOIN collection_work_order work ON work.work_order_ref=item.work_order_ref
    LEFT JOIN LATERAL (
         SELECT lease_task.task_id,lease_task.execution_state
           FROM collection_work_order_lease lease
           JOIN collection_work_order_lease_task lease_task USING(lease_ref)
           JOIN linggan_runtime_task runtime ON runtime.task_id=lease_task.task_id
            AND runtime.task_spec->'capabilitiesRequested'->>0='content_detail'
          WHERE lease.work_order_ref=item.work_order_ref
          ORDER BY lease.issued_at DESC,lease_task.sequence_no ASC LIMIT 1
    ) task ON true
    LEFT JOIN LATERAL (
         SELECT attempt_id FROM linggan_runtime_attempt
          WHERE task_id=task.task_id ORDER BY started_at DESC,attempt_id DESC LIMIT 1
    ) attempt ON true
    LEFT JOIN linggan_runtime_capture_package package ON package.attempt_id=attempt.attempt_id
    LEFT JOIN linggan_runtime_submission_receipt receipt ON receipt.package_ref=package.package_ref
    LEFT JOIN linggan_ops_publication_material_projection projection ON projection.receipt_ref=receipt.receipt_ref
      AND projection.work_order_ref=item.work_order_ref AND projection.publication_ref=item.publication_ref
      AND projection.publication_version=item.publication_version
    LEFT JOIN LATERAL (
        SELECT true AS mismatched, nullif(btrim(detail.creator_display_name),'') AS observed_name
        FROM linggan_material_content_detail detail
        JOIN linggan_material_content content ON content.public_ref=detail.content_public_ref
        JOIN linggan_runtime_record_disposition record
          ON record.package_ref=detail.package_ref AND record.record_ordinal=detail.record_ordinal
        WHERE detail.package_ref=receipt.package_ref AND package.package_kind='content_detail'
          AND receipt.execution_effect='COMPLETED_LIVE_STEP' AND receipt.material_admission='ACCEPTED'
          AND record.disposition='accepted_for_library_content'
          AND record.reason NOT LIKE '%__beyond_task_maximum_quota'
          AND content.platform=item.platform AND content.content_external_id=item.expected_content_id
          AND detail.author_external_id<>item.expected_author_id
        ORDER BY detail.record_ordinal
        LIMIT 1
    ) author_conflict ON true";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpsCoverFile {
    pub storage_key: String,
    pub sha256: String,
    pub byte_size: i64,
    pub mime_type: String,
    pub materialization_ref: Option<Uuid>,
}

pub async fn read_ops_cover(
    database: &Database,
    publication_ref: Uuid,
) -> Result<Option<OpsCoverFile>, OpsReadError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT coalesce(cover.storage_key, preview.storage_key) AS storage_key,
                coalesce(cover.content_sha256, preview.sha256) AS content_sha256,
                coalesce(cover.byte_size, preview.byte_size) AS byte_size,
                coalesce(cover.mime_type, preview.mime_type) AS mime_type,
                preview.materialization_ref
         FROM linggan_ops_publication kept
         LEFT JOIN linggan_ops_publication_cover cover USING(publication_ref)
         LEFT JOIN LATERAL ({COLLECTED_PREVIEW}) preview ON cover.publication_ref IS NULL
         WHERE kept.publication_ref=$1
           AND (cover.publication_ref IS NOT NULL OR preview.materialization_ref IS NOT NULL)"
    )))
    .bind(publication_ref)
    .fetch_optional(database.pool())
    .await?;
    row.map(|row| {
        Ok(OpsCoverFile {
            storage_key: row.try_get("storage_key")?,
            sha256: row.try_get("content_sha256")?,
            byte_size: row.try_get("byte_size")?,
            mime_type: row.try_get("mime_type")?,
            materialization_ref: row.try_get("materialization_ref")?,
        })
    })
    .transpose()
}

/// A selected domain must own at least one active historical or native Operations account;
/// otherwise the selection is refused instead of silently showing an empty business.
pub(super) async fn ensure_business(
    database: &Database,
    business: OpsBusiness,
) -> Result<(), OpsReadError> {
    let Some(domain_ref) = business.domain_ref() else {
        return Ok(());
    };
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_ops_account \
                         WHERE domain_ref = $1 \
                           AND ((source_system='content_workbench' AND ledger_state='in_ledger') \
                             OR (source_system='linggan_native' AND native_record_state='active')))",
    )
    .bind(domain_ref)
    .fetch_one(database.pool())
    .await?;
    if known {
        Ok(())
    } else {
        Err(OpsReadError::BusinessNotFound)
    }
}

/// Distinct names for operator tabs, already sorted by the database.
pub(super) fn names(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<String>, OpsReadError> {
    rows.into_iter()
        .map(|row| Ok(row.try_get::<String, _>(0)?))
        .collect()
}

/// Escapes `%`, `_` and `\` so that a user's text is matched literally inside `ILIKE`.
pub(super) fn like_contains(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 2);
    escaped.push('%');
    for character in text.chars() {
        if matches!(character, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped.push('%');
    escaped
}

#[cfg(test)]
mod tests {
    use super::{OpsBusiness, like_contains};
    use uuid::Uuid;

    #[test]
    fn business_selection_accepts_all_or_a_domain_reference_only() {
        assert_eq!(OpsBusiness::parse(None).unwrap(), OpsBusiness::All);
        assert_eq!(OpsBusiness::parse(Some("all")).unwrap(), OpsBusiness::All);
        let domain = Uuid::new_v4();
        assert_eq!(
            OpsBusiness::parse(Some(&domain.to_string())).unwrap(),
            OpsBusiness::Domain(domain)
        );
        assert!(OpsBusiness::parse(Some("ADHD")).is_err());
    }

    #[test]
    fn account_search_matches_the_typed_text_literally() {
        assert_eq!(like_contains("a_b%c\\"), "%a\\_b\\%c\\\\%");
        assert_eq!(like_contains("账号"), "%账号%");
    }
}
