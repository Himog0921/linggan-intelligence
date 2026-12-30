//! COLLECTION-001 · Persisting the four-stage acquisition chain.
//!
//! Request → Authorization → Admission → Work Order. Each stage is written separately so
//! that no earlier stage can be read as a later one having succeeded (INV-36).
//!
//! Nothing here reaches a platform. A Work Order row is a written instruction; execution is
//! a later stage that does not exist yet.

use crate::collection_control::{
    CapacitySelection, evaluate_capacity_in, ready_batch_claim_slots_in, required_capabilities_for,
};
use crate::directory_boundary::directory_proven_sql;
use crate::qualified_detail::qualified_detail_missing_sql;
use crate::work_order_lease::{
    IssuedLease, LeaseError, issue_work_order_lease_in_transaction, lease_schema_is_ready,
};
use linggan_contracts::{
    AdmissionFacts, AdmissionOutcome, AuthorizationBoundaryFailure, Capacity, decide_admission,
};
use linggan_storage_postgres::Database;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum AcquisitionChainError {
    #[error("acquisition chain schema is not applied")]
    SchemaUnavailable,
    #[error("no observation target with that reference")]
    UnknownTarget,
    /// 目标还没归属任何领域。**采集不能在这种状态下开始**：领域决定材料写进本行业证据侧
    /// 还是跨行业参照侧，没有它就只能靠「回落成本领域」来猜，而猜错的后果是参照物混进
    /// 证据、且此后任何读证据的地方都不会再提醒。2026-09-11 因此误写过 413 条。
    ///
    /// 目标本身允许先无领域地存在——浏览器上报与插件推送都发现得到目标却不知道领域，
    /// 让它们建候选是对的。闸设在这里：**要开始花平台访问额度之前，人必须先说清它属于
    /// 哪个领域。**
    #[error(
        "that target has no observation domain yet, so acquisition cannot decide where its material belongs"
    )]
    TargetDomainUnassigned,
    #[error("that target is not in a state where deep archiving can be requested: {state}")]
    TargetNotRequestable { state: String },
    #[error("a keyword must complete its search archive and details before patrol can start")]
    KeywordArchiveIncomplete,
    #[error("material deepening needs between 1 and 200 distinct content targets")]
    InvalidMaterialTargets,
    #[error("the frozen Operations publication locator does not define this exact execution scope")]
    InvalidOpsPublicationScope,
    #[error(
        "progressive creator archiving requires an authorization that permits 200 works; current bound is {current_bound}"
    )]
    ProgressiveArchiveAuthorizationTooSmall { current_bound: i32 },
    #[error("progressive creator archiving requires an active matching authorization")]
    ProgressiveArchiveAuthorizationMissing,
    #[error("the existing progressive creator archive has a different purpose")]
    ProgressiveArchivePurposeMismatch,
    #[error("the progressive creator archive cannot advance: {reason}")]
    ProgressiveArchiveNotReady { reason: &'static str },
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// What a request produced, all the way through admission.
#[derive(Debug)]
pub struct RequestOutcome {
    pub request_ref: Uuid,
    pub decision_ref: Uuid,
    pub outcome: AdmissionOutcome,
    /// Closed machine reason persisted on the Admission decision. Callers must not collapse a
    /// capacity, purpose or authorization boundary into a generic refusal.
    pub reason_code: &'static str,
    /// Present for a newly admitted Work Order or for a Request merged into an existing one.
    /// A merge result points to the shared Work Order without creating another instruction.
    pub work_order_ref: Option<Uuid>,
}

#[derive(Debug, thiserror::Error)]
pub enum RequestLeaseError {
    #[error(transparent)]
    Acquisition(#[from] AcquisitionChainError),
    #[error(transparent)]
    Lease(#[from] LeaseError),
}

#[derive(Debug)]
pub struct RequestLeaseOutcome {
    pub request: RequestOutcome,
    pub lease: Option<IssuedLease>,
}

#[derive(Debug, Default)]
pub struct ProgressiveArchiveTickSummary {
    /// Newly admitted deep-archive batches waiting in the common browser-work queue.
    pub queued: Vec<Uuid>,
    /// Historical field retained for callers built before batch work entered the shared queue.
    /// New code never records a browser dispatch here; only an eligible installation can do so.
    pub dispatched: Vec<Uuid>,
    pub skipped: Vec<(Uuid, String)>,
}

impl ProgressiveArchiveTickSummary {
    /// 这一步在账本上该怎么记。这一步不数「考虑过多少」——留空，不写 0 冒充。
    pub fn step_outcome(&self) -> crate::step_report::StepOutcome {
        crate::step_report::StepOutcome::Ok {
            considered: None,
            produced: Some(i64::try_from(self.queued.len()).unwrap_or(i64::MAX)),
            skipped: Some(i64::try_from(self.skipped.len()).unwrap_or(i64::MAX)),
        }
    }
}

const PROGRESSIVE_ARCHIVE_VERSION: i32 = 1;
const PROGRESSIVE_ARCHIVE_DIRECTORY_LIMIT: i32 = 200;
const PROGRESSIVE_ARCHIVE_BATCH_SIZE: i64 = 3;
const PROGRESSIVE_ARCHIVE_MAX_GENERATION_PER_TICK: usize = 100;
const CREATOR_FOLLOW_RESERVED_GENERATION_PER_TICK: usize = 20;
const CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE: &str = "巡查新增作品自动详情补采";

/// The person's saved opt-in is the authority for ongoing patrol follow-up.  Materialize
/// a bounded grant from that durable choice so the ordinary Request -> Admission -> Work
/// Order chain keeps its audit record.  An active rule is rechecked before every batch;
/// an expired ledger grant can be renewed only while a person-authored opt-in remains active.
async fn ensure_creator_follow_rule_authorization(
    database: &Database,
    domain_ref: Option<Uuid>,
) -> Result<(), AcquisitionChainError> {
    let mut transaction = database.pool().begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(20261012, 113)")
        .execute(&mut *transaction)
        .await?;
    let opted_in: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM collection_observation_target target \
         JOIN collection_monitor_rule rule ON rule.target_ref=target.target_ref \
         JOIN collection_monitor_rule_revision revision \
           ON revision.rule_revision_ref=rule.active_revision_ref \
         WHERE ($1::uuid IS NULL OR EXISTS (SELECT 1 FROM observation_domain_target membership JOIN observation_domain domain USING(domain_ref) WHERE membership.target_ref=target.target_ref AND membership.domain_ref=$1 AND membership.role='primary' AND domain.status='active')) AND target.platform='xhs' AND target.target_kind='creator' \
           AND target.lifecycle_state='monitoring' AND target.monitoring_enabled \
           AND rule.retired_at IS NULL AND revision.automatic_enabled \
           AND revision.creator_follow_details \
           AND (SELECT person_choice.creator_follow_details \
                FROM collection_monitor_rule_revision person_choice \
                WHERE person_choice.rule_ref=rule.rule_ref \
                  AND person_choice.created_by='person' \
                ORDER BY person_choice.revision DESC LIMIT 1) IS TRUE)",
    )
    .bind(domain_ref)
    .fetch_one(&mut *transaction)
    .await?;
    if opted_in {
        let has_sufficient_grant: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM collection_acquisition_authorization auth \
             WHERE auth.platform='xhs' AND auth.target_kind='creator' \
               AND auth.lane='deep_archive' AND auth.purpose=$1 \
               AND auth.revoked_at IS NULL AND auth.expires_at>scope_001_now() \
               AND 'material_deepening'=ANY(auth.allowed_task_templates) \
               AND 'batch'=ANY(auth.allowed_dispatch_lanes) \
               AND (auth.max_works_per_target IS NULL OR auth.max_works_per_target>=3) \
               AND auth.max_work_units>=3)",
        )
        .bind(CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE)
        .fetch_one(&mut *transaction)
        .await?;
        if !has_sufficient_grant {
            sqlx::query(
                "INSERT INTO collection_acquisition_authorization \
                 (authorization_ref,platform,target_kind,lane,purpose,max_targets, \
                  max_works_per_target,allowed_task_templates,allowed_dispatch_lanes, \
                  max_work_units,granted_by,expires_at) \
                 VALUES ($1,'xhs','creator','deep_archive',$2,NULL,3, \
                         ARRAY['material_deepening'],ARRAY['batch'],3,'person', \
                         scope_001_now()+interval '365 days')",
            )
            .bind(Uuid::new_v4())
            .bind(CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE)
            .execute(&mut *transaction)
            .await?;
        }
    }
    transaction.commit().await?;
    Ok(())
}

/// One already-admitted material identity that a person has explicitly selected for deepening.
///
/// This is deliberately not a discovery remainder.  Supplying the identities here is the act
/// that prevents a normal profile scan from silently fanning out into detail/comment/media work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialDeepeningTarget {
    pub content_public_ref: Uuid,
    pub comment_limit: i32,
    pub reply_expand_limit: i32,
    pub acquire_media: bool,
    pub allow_ocr: bool,
    pub allow_asr: bool,
}

/// The one legal Collection scope for an explicitly selected Operations publication.
///
/// This is intentionally not a `MaterialDeepeningTarget`: a registered Operations post has
/// not yet been captured, so representing it as a Material would fabricate discovery evidence.
/// The immutable locator tuple is the complete, detail-only execution boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpsPublicationExactTarget {
    pub publication_ref: Uuid,
    pub publication_version: i64,
    pub locator_ref: Uuid,
    pub content_external_id: String,
    pub author_external_id: String,
}

/// 一条笔记的详情读默认带回来的东西（ADR-0002 的固定窗口）。
///
/// 它不是「评论采集」这个独立动作的额度，而是详情页**已经打开着**时顺手读回来的上界：
/// 一次打开最多 30 条评论（含回复），每条主评论最多 2 条回复。创建者观察与关键词观察同口径——
/// 「单篇详情采集」是一件有确定形状的事，不该按入口各表一套。媒体不在此列：它是一次
/// 独立的、范围更大的决定（下载字节、OCR、转录），由 `acquire_media` 单独授权。
pub const DETAIL_WINDOW_COMMENT_LIMIT: i32 = 30;
pub const DETAIL_WINDOW_REPLY_EXPAND_LIMIT: i32 = 2;

/// 一张深化工单要覆盖的 canonical 材料范围。
#[derive(Clone, Copy)]
pub(crate) struct DeepeningScope<'scope> {
    pub material: &'scope [MaterialDeepeningTarget],
    direct: bool,
}

impl<'scope> DeepeningScope<'scope> {
    /// 没有冻结任何作品：一次普通的发现请求。
    const EMPTY: Self = Self {
        material: &[],
        direct: false,
    };

    fn is_empty(&self) -> bool {
        !self.direct && self.material.is_empty()
    }

    fn len(&self) -> usize {
        self.material.len() + usize::from(self.direct)
    }

    fn wants_comments(&self) -> bool {
        self.material.iter().any(|target| target.comment_limit > 0)
    }

    fn wants_replies(&self) -> bool {
        self.material
            .iter()
            .any(|target| target.reply_expand_limit > 0)
    }

    fn wants_media(&self) -> bool {
        self.direct || self.material.iter().any(|target| target.acquire_media)
    }
}

pub async fn acquisition_chain_schema_is_ready(database: &Database) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        "SELECT to_regclass('collection_acquisition_authorization') IS NOT NULL \
             AND to_regclass('collection_acquisition_request') IS NOT NULL \
             AND to_regclass('collection_admission_decision') IS NOT NULL \
             AND to_regclass('collection_work_order') IS NOT NULL \
             AND to_regclass('observation_domain_target') IS NOT NULL \
             AND to_regclass('collection_work_order_domain_usage') IS NOT NULL \
             AND to_regclass('linggan_material_domain_usage') IS NOT NULL \
             AND EXISTS (SELECT 1 FROM pg_trigger \
                         WHERE tgrelid=to_regclass('collection_work_order_domain_usage') \
                           AND tgname='collection_work_order_domain_usage_only_before_first_claim' \
                           AND NOT tgisinternal) \
             AND EXISTS (SELECT 1 FROM pg_trigger \
                         WHERE tgrelid=to_regclass('collection_work_order_domain_usage') \
                           AND tgname='collection_work_order_domain_usage_is_append_only' \
                           AND NOT tgisinternal)",
    )
    .fetch_one(database.pool())
    .await
}

/// Grant an acquisition authorization. Only a person may do this.
///
/// The grant covers a *class* of targets. Asking a person to approve every individual
/// creator would turn the control into a rubber stamp — the bounds are what keep a class
/// grant meaningful.
#[derive(Debug, Clone)]
pub struct AuthorizationGrant<'a> {
    pub platform: &'a str,
    pub target_kind: &'a str,
    pub lane: &'a str,
    /// Why this is being granted. Without it, admission cannot later check whether a request
    /// is still inside the approved purpose.
    pub purpose: &'a str,
    pub max_targets: Option<i32>,
    pub max_works_per_target: Option<i32>,
    /// Expiry is required, not optional: an unbounded-in-time grant is indistinguishable
    /// from no control at all.
    pub valid_for_days: i32,
}

pub async fn grant_authorization(
    database: &Database,
    grant: &AuthorizationGrant<'_>,
) -> Result<Uuid, AcquisitionChainError> {
    if !acquisition_chain_schema_is_ready(database).await? {
        return Err(AcquisitionChainError::SchemaUnavailable);
    }
    let authorization_ref = Uuid::new_v4();
    let task_templates = authorization_task_templates(grant.target_kind, grant.lane);
    let dispatch_lanes = authorization_dispatch_lanes(grant.lane);
    let max_work_units = grant.max_works_per_target.unwrap_or(DEFAULT_MAX_WORKS);
    sqlx::query(
        "INSERT INTO collection_acquisition_authorization \
             (authorization_ref, platform, target_kind, lane, purpose, max_targets, \
              max_works_per_target, allowed_task_templates,allowed_dispatch_lanes,max_work_units, \
              granted_by, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7,$8,$9,$10, \
                 'person', scope_001_now() + make_interval(days => $11))",
    )
    .bind(authorization_ref)
    .bind(grant.platform)
    .bind(grant.target_kind)
    .bind(grant.lane)
    .bind(grant.purpose)
    .bind(grant.max_targets)
    .bind(grant.max_works_per_target)
    .bind(task_templates)
    .bind(dispatch_lanes)
    .bind(max_work_units)
    .bind(grant.valid_for_days)
    .execute(database.pool())
    .await?;
    Ok(authorization_ref)
}

/// Request an acquisition and run it through admission in one transaction.
///
/// The request is recorded **whatever admission concludes** — including refusal. A refused
/// request that leaves no trace cannot later answer "why didn't this ever run".
pub async fn request_and_admit(
    database: &Database,
    target_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
) -> Result<RequestOutcome, AcquisitionChainError> {
    request_and_admit_inner(database, target_ref, lane, purpose, requested_by, &[], None).await
}

/// Request one acquisition for an explicitly selected Domain.
///
/// This is the product-facing path for APIs that accept a Domain selection. The common
/// transaction verifies that the Domain is active and that the Target is currently assigned to
/// it before freezing the Request's role snapshot.
pub async fn request_and_admit_for_domain(
    database: &Database,
    target_ref: Uuid,
    domain_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
) -> Result<RequestOutcome, AcquisitionChainError> {
    if !acquisition_chain_schema_is_ready(database).await? {
        return Err(AcquisitionChainError::SchemaUnavailable);
    }
    let mut transaction = database.pool().begin().await?;
    let outcome = request_and_admit_in_transaction_scoped(
        &mut transaction,
        target_ref,
        lane,
        purpose,
        requested_by,
        Some(domain_ref),
        &[],
        None,
        None,
        false,
    )
    .await?;
    transaction.commit().await?;
    Ok(outcome)
}

/// Admit one Operations-selected publication into the ordinary Collection chain.
///
/// The scope is exact and immutable: this writes the same Request → Admission → Work Order
/// records as every other collection action, but never creates a discovery finding, Package, or
/// Material.  A control-only creator Target is created only when the frozen author identity has
/// no Target yet; it is not advanced into `archiving`, because this order is not a profile
/// archive.
pub async fn request_and_admit_exact_ops_publication_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain_ref: Uuid,
    purpose: &str,
    target: &OpsPublicationExactTarget,
) -> Result<RequestOutcome, AcquisitionChainError> {
    let schema_ready: bool = sqlx::query_scalar(
        "SELECT to_regclass('collection_work_order_ops_publication_target') IS NOT NULL \
                AND to_regclass('linggan_ops_publication_execution_locator') IS NOT NULL",
    )
    .fetch_one(&mut **transaction)
    .await?;
    if !schema_ready {
        return Err(AcquisitionChainError::SchemaUnavailable);
    }

    // Re-read the protected source relation inside the write transaction.  The caller may have
    // used a snapshot to decide eligibility, but the chain must not trust a detached tuple.
    let platform = sqlx::query_scalar::<_, String>(
        "SELECT locator.platform FROM linggan_ops_publication_execution_locator locator
         JOIN linggan_ops_publication publication ON publication.publication_ref=locator.publication_ref
           AND publication.platform=locator.platform
         WHERE locator.locator_ref=$1 AND locator.publication_ref=$2
           AND locator.publication_version=$3 AND locator.expected_content_id=$4
           AND locator.expected_author_id=$5
           AND ((locator.platform='xhs' AND locator.validation_state='accepted_xhs_signed_locator')
             OR (locator.platform='douyin' AND locator.validation_state='accepted_douyin_detail'))",
    )
    .bind(target.locator_ref)
    .bind(target.publication_ref)
    .bind(target.publication_version)
    .bind(&target.content_external_id)
    .bind(&target.author_external_id)
    .fetch_optional(&mut **transaction)
    .await?
    .ok_or(AcquisitionChainError::InvalidOpsPublicationScope)?;

    let domain_active: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM observation_domain \
         WHERE domain_ref=$1 AND status='active' FOR SHARE)",
    )
    .bind(domain_ref)
    .fetch_one(&mut **transaction)
    .await?;
    if !domain_active {
        return Err(AcquisitionChainError::TargetDomainUnassigned);
    }

    let proposed_target_ref = Uuid::new_v4();
    let inserted_target: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO collection_observation_target \
             (target_ref,platform,target_kind,identity_key,display_name,source,purpose_kind) \
         VALUES($1,$3,'creator',$2,NULL,'manual','ops_publication_sync') \
         ON CONFLICT(platform,target_kind,identity_key) DO NOTHING \
         RETURNING target_ref",
    )
    .bind(proposed_target_ref)
    .bind(&target.author_external_id)
    .bind(&platform)
    .fetch_optional(&mut **transaction)
    .await?;
    let target_ref: Uuid = sqlx::query_scalar(
        "SELECT target_ref FROM collection_observation_target \
         WHERE platform=$2 AND target_kind='creator' AND identity_key=$1 FOR UPDATE",
    )
    .bind(&target.author_external_id)
    .bind(&platform)
    .fetch_one(&mut **transaction)
    .await?;
    if inserted_target.is_some() {
        sqlx::query(
            "INSERT INTO collection_observation_target_transition \
                 (transition_ref,target_ref,from_state,to_state,actor,reason_code,reason) \
             VALUES($1,$2,NULL,'pending_decision','person','ops_publication_sync_control_target', \
                    '由已冻结的运营发布同步请求建立；不是发现或归档结果')",
        )
        .bind(Uuid::new_v4())
        .bind(target_ref)
        .execute(&mut **transaction)
        .await?;
    }

    // Do not rewrite an existing creator's primary Domain.  An exact sync may legitimately use
    // a reference membership in the publication's own Domain; the Request freezes that role.
    let relation_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM observation_domain_target \
         WHERE domain_ref=$1 AND target_ref=$2 FOR UPDATE)",
    )
    .bind(domain_ref)
    .bind(target_ref)
    .fetch_one(&mut **transaction)
    .await?;
    if !relation_exists {
        let has_other_primary: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM observation_domain_target \
             WHERE target_ref=$1 AND domain_ref<>$2 AND role='primary' FOR SHARE)",
        )
        .bind(target_ref)
        .bind(domain_ref)
        .fetch_one(&mut **transaction)
        .await?;
        sqlx::query(
            "INSERT INTO observation_domain_target(domain_ref,target_ref,role) \
             VALUES($1,$2,$3)",
        )
        .bind(domain_ref)
        .bind(target_ref)
        .bind(if has_other_primary {
            "reference"
        } else {
            "primary"
        })
        .execute(&mut **transaction)
        .await?;
    }

    let lifecycle_state: String = sqlx::query_scalar(
        "SELECT lifecycle_state FROM collection_observation_target WHERE target_ref=$1",
    )
    .bind(target_ref)
    .fetch_one(&mut **transaction)
    .await?;
    if lifecycle_state == "dismissed" {
        return Err(AcquisitionChainError::TargetNotRequestable {
            state: lifecycle_state,
        });
    }

    let request_ref = Uuid::new_v4();
    let observation_role: String = sqlx::query_scalar(
        "SELECT role FROM observation_domain_target WHERE domain_ref=$1 AND target_ref=$2",
    )
    .bind(domain_ref)
    .bind(target_ref)
    .fetch_one(&mut **transaction)
    .await?;
    sqlx::query(
        "INSERT INTO collection_acquisition_request \
             (request_ref,target_ref,domain_ref,observation_role,lane,purpose,requested_by) \
         VALUES($1,$2,$3,$4,'deep_archive',$5,'person')",
    )
    .bind(request_ref)
    .bind(target_ref)
    .bind(domain_ref)
    .bind(&observation_role)
    .bind(purpose)
    .execute(&mut **transaction)
    .await?;

    // The optional installation suffix is valid only for a single exact publication.
    // Resolve it by exact match, never as a wildcard or an unscoped shared grant.
    let authorization: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT a.authorization_ref,pin.installation_ref FROM collection_acquisition_authorization a \
         LEFT JOIN plugin_installation pin ON $1='douyin' AND pin.superseded_at IS NULL \
           AND a.purpose=$2 || ':installation:' || pin.installation_ref::text \
           AND a.max_targets=1 AND a.max_works_per_target=1 AND a.max_work_units=1 \
         WHERE a.platform=$1 AND a.target_kind='creator' AND a.lane='deep_archive' \
           AND ($1<>'douyin' OR a.purpose='ops_publication_sync' OR a.purpose=$2 OR pin.installation_ref IS NOT NULL) \
           AND revoked_at IS NULL AND expires_at>scope_001_now() \
           AND 'ops_publication_sync'=ANY(allowed_task_templates) \
           AND 'batch'=ANY(allowed_dispatch_lanes) \
           AND (max_works_per_target IS NULL OR max_works_per_target>=1) \
           AND max_work_units>=1 \
         ORDER BY (pin.installation_ref IS NOT NULL) DESC,expires_at DESC,authorization_ref LIMIT 1 FOR UPDATE OF a",
    )
    .bind(&platform)
    .bind(format!("ops_publication_sync:{}", target.publication_ref))
    .fetch_optional(&mut **transaction)
    .await?;
    let authorization_ref = authorization.map(|(id, _)| id);
    let mut required_installation = authorization.and_then(|(_, installation)| installation);
    let mut capacity = Capacity::Queueable;
    if platform == "douyin"
        && authorization_ref.is_some()
        && let Some(station) = crate::collection_control::douyin_station_ref()
    {
        // Freeze the same installation for the detail and media queues. An
        // explicit per-note grant cannot be redirected to another installation.
        required_installation = sqlx::query_scalar(
            "SELECT i.installation_ref FROM plugin_installation i
             JOIN execution_station s USING(station_ref)
             WHERE s.station_ref::text=$1 AND s.retired_at IS NULL AND i.superseded_at IS NULL
               AND ($2::uuid IS NULL OR i.installation_ref=$2)",
        )
        .bind(station)
        .bind(required_installation)
        .fetch_optional(&mut **transaction)
        .await?;
        if required_installation.is_none() {
            capacity = Capacity::NoStaffedStation;
        }
    }
    let authorization_failure = if authorization_ref.is_some() {
        None
    } else {
        let status: (bool, bool, bool, bool) = sqlx::query_as(
            "SELECT \
             EXISTS (SELECT 1 FROM collection_acquisition_authorization \
                     WHERE platform=$1 AND target_kind='creator' AND lane='deep_archive' \
                       AND revoked_at IS NULL AND expires_at>scope_001_now()), \
             EXISTS (SELECT 1 FROM collection_acquisition_authorization \
                     WHERE platform=$1 AND target_kind='creator' AND lane='deep_archive' \
                       AND revoked_at IS NULL AND expires_at>scope_001_now() \
                       AND 'ops_publication_sync'=ANY(allowed_task_templates) \
                       AND 'batch'=ANY(allowed_dispatch_lanes)), \
             EXISTS (SELECT 1 FROM collection_acquisition_authorization \
                     WHERE platform=$1 AND target_kind='creator' AND lane='deep_archive' \
                       AND revoked_at IS NULL AND expires_at>scope_001_now() \
                       AND 'ops_publication_sync'=ANY(allowed_task_templates) \
                       AND 'batch'=ANY(allowed_dispatch_lanes) \
                       AND (max_works_per_target IS NULL OR max_works_per_target>=1) \
                       AND max_work_units>=1), \
             EXISTS (SELECT 1 FROM collection_acquisition_authorization \
                     WHERE platform=$1 AND target_kind='creator' AND lane='deep_archive')",
        )
        .bind(&platform)
        .fetch_one(&mut **transaction)
        .await?;
        Some(if status.0 && !status.1 {
            AuthorizationBoundaryFailure::ScopeMismatch
        } else if status.1 && !status.2 {
            AuthorizationBoundaryFailure::WorkUnitLimitReached
        } else if status.3 {
            AuthorizationBoundaryFailure::ExpiredOrRevoked
        } else {
            AuthorizationBoundaryFailure::Missing
        })
    };

    let merge_work_order_ref = if let Some(authorization_ref) = authorization_ref
        && capacity == Capacity::Queueable
    {
        sqlx::query_scalar(
            "SELECT work_order.work_order_ref \
             FROM collection_work_order work_order \
             JOIN collection_admission_decision decision ON decision.decision_ref=work_order.decision_ref \
             JOIN collection_work_order_ops_publication_target scope \
               ON scope.work_order_ref=work_order.work_order_ref \
             WHERE work_order.target_ref=$1 AND work_order.lane='deep_archive' \
               AND work_order.dispatch_lane='batch' AND work_order.queue_state='queued' \
               AND decision.authorization_ref=$2 \
               AND (work_order.stop_conditions #>> '{opsPublicationSync,requiredInstallationRef}') IS NOT DISTINCT FROM $6::uuid::text
               AND scope.publication_ref=$3 AND scope.publication_version=$4 AND scope.locator_ref=$5 \
               AND NOT EXISTS (SELECT 1 FROM collection_work_order_material_target material \
                               WHERE material.work_order_ref=work_order.work_order_ref) \
               AND NOT EXISTS (SELECT 1 FROM collection_work_order_lease lease \
                               WHERE lease.work_order_ref=work_order.work_order_ref) \
               AND NOT EXISTS (SELECT 1 FROM collection_work_order_domain_usage usage \
                               JOIN observation_domain domain USING(domain_ref) \
                               WHERE usage.work_order_ref=work_order.work_order_ref \
                                 AND domain.status<>'active') \
             ORDER BY work_order.created_at,work_order.work_order_ref LIMIT 1",
        )
        .bind(target_ref)
        .bind(authorization_ref)
        .bind(target.publication_ref)
        .bind(target.publication_version)
        .bind(target.locator_ref)
        .bind(required_installation)
        .fetch_optional(&mut **transaction)
        .await?
    } else {
        None
    };
    let facts = AdmissionFacts {
        authorization_ref: authorization_ref.map(|value| value.to_string()),
        authorization_failure,
        mergeable_work_order_exists: merge_work_order_ref.is_some(),
        need_already_satisfied: false,
        capacity,
        stop_conditions_expressible: true,
    };
    let outcome = decide_admission(&facts);
    let decision_reason_code = reason_code(&outcome, &facts);
    let decision_ref = Uuid::new_v4();
    let decision_authorization = match &outcome {
        AdmissionOutcome::Admitted { authorization_ref } => Uuid::parse_str(authorization_ref).ok(),
        _ => None,
    };
    sqlx::query(
        "INSERT INTO collection_admission_decision \
             (decision_ref,request_ref,outcome,unanswered_question,reason_code,reason,authorization_ref, \
              target_ref,station_ref,installation_ref,account_ref,eligibility_ref,monitor_rule_revision_ref) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,NULL,NULL,NULL,NULL,NULL)",
    )
    .bind(decision_ref)
    .bind(request_ref)
    .bind(outcome.code())
    .bind(outcome.unanswered_question().map(|question| question.number()))
    .bind(decision_reason_code)
    .bind(reason_text(&outcome))
    .bind(decision_authorization)
    .bind(target_ref)
    .execute(&mut **transaction)
    .await?;

    let work_order_ref = match outcome {
        AdmissionOutcome::Admitted { .. } => {
            let work_order_ref = Uuid::new_v4();
            let dedupe_key = format!(
                "batch:{target_ref}:ops_publication_sync:{}:{}:{}:{request_ref}",
                target.publication_ref, target.publication_version, target.locator_ref
            );
            sqlx::query(
                "INSERT INTO collection_work_order \
                     (work_order_ref,decision_ref,target_ref,lane,max_works,station_ref,installation_ref,account_ref, \
                      eligibility_ref,monitor_rule_revision_ref,stop_conditions,dispatch_lane,queue_state,scheduled_for, \
                      dedupe_key,estimated_work_units,dispatch_group_key,retry_not_before_at,execution_input_frozen_at) \
                 VALUES($1,$2,$3,'deep_archive',1,NULL,NULL,NULL,NULL,NULL,$4,'batch','queued', \
                        scope_001_now(),$5,1,$6,scope_001_now(),scope_001_now())",
            )
            .bind(work_order_ref)
            .bind(decision_ref)
            .bind(target_ref)
            .bind({
                let mut scope = json!({
                    "maximumQuota": 1,
                    "stopOn": ["exact_publication_detail_complete", "risk_stop", "time_budget"],
                    "opsPublicationSync": {"publicationRef": target.publication_ref, "publicationVersion": target.publication_version}
                });
                if let Some(installation) = required_installation {
                    scope["opsPublicationSync"]["requiredInstallationRef"] = json!(installation);
                }
                scope
            })
            .bind(dedupe_key)
            .bind(format!("target:{target_ref}"))
            .execute(&mut **transaction)
            .await?;
            sqlx::query(
                "INSERT INTO collection_work_order_domain_usage \
                     (work_order_ref,request_ref,domain_ref,role,basis_kind) \
                 VALUES($1,$2,$3,$4,'admitted')",
            )
            .bind(work_order_ref)
            .bind(request_ref)
            .bind(domain_ref)
            .bind(&observation_role)
            .execute(&mut **transaction)
            .await?;
            sqlx::query(
                "INSERT INTO collection_work_order_ops_publication_target \
                     (work_order_ref,publication_ref,publication_version,locator_ref,content_external_id,author_external_id,ordinal,acquire_media) \
                 VALUES($1,$2,$3,$4,$5,$6,1,true)",
            )
            .bind(work_order_ref)
            .bind(target.publication_ref)
            .bind(target.publication_version)
            .bind(target.locator_ref)
            .bind(&target.content_external_id)
            .bind(&target.author_external_id)
            .execute(&mut **transaction)
            .await?;
            Some(work_order_ref)
        }
        AdmissionOutcome::Merge { .. } => {
            let work_order_ref = merge_work_order_ref.ok_or_else(|| {
                sqlx::Error::Protocol(
                    "merge outcome has no exact Ops publication Work Order".to_owned(),
                )
            })?;
            sqlx::query(
                "INSERT INTO collection_work_order_domain_usage \
                     (work_order_ref,request_ref,domain_ref,role,basis_kind) \
                 VALUES($1,$2,$3,$4,'merged')",
            )
            .bind(work_order_ref)
            .bind(request_ref)
            .bind(domain_ref)
            .bind(&observation_role)
            .execute(&mut **transaction)
            .await?;
            Some(work_order_ref)
        }
        _ => None,
    };
    Ok(RequestOutcome {
        request_ref,
        decision_ref,
        outcome,
        reason_code: decision_reason_code,
        work_order_ref,
    })
}

/// Legacy convenience path that additionally tries to claim the just-created queued Work Order.
///
/// New browser work must normally stop after `request_and_admit`: the eligible plugin claims the
/// shared Work Order later.  This helper remains for the bounded progressive-archive callers while
/// they are migrated; it still materialises the same Work Order first and then explicitly changes
/// it to `leased` in the same transaction.
pub async fn request_admit_and_lease(
    database: &Database,
    target_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
    valid_for_minutes: i32,
) -> Result<RequestLeaseOutcome, RequestLeaseError> {
    request_admit_and_lease_inner(
        database,
        target_ref,
        lane,
        purpose,
        requested_by,
        &[],
        None,
        valid_for_minutes,
    )
    .await
}

/// Start or resume the creator dossier contract used by the Observation Target page.
///
/// This is deliberately separate from the generic deep-archive request.  The visible action
/// promises a 200-Work directory ceiling and subsequent bounded detail batches, so a narrower
/// grant must be reported instead of silently turning that promise into 10 or 20 Works.  It
/// writes an admitted **batch** Work Order and stops there; a plugin installation claims it later
/// through the same fairness and eligibility path as every other browser task.
pub async fn request_progressive_archive(
    database: &Database,
    target_ref: Uuid,
    purpose: &str,
    requested_by: &str,
) -> Result<RequestOutcome, RequestLeaseError> {
    Ok(request_progressive_archive_inner(
        database,
        target_ref,
        None,
        purpose,
        requested_by,
        0,
        false,
    )
    .await?
    .request)
}

/// Start or resume a creator dossier under the explicitly selected Domain.
pub async fn request_progressive_archive_for_domain(
    database: &Database,
    target_ref: Uuid,
    domain_ref: Uuid,
    purpose: &str,
    requested_by: &str,
) -> Result<RequestOutcome, RequestLeaseError> {
    Ok(request_progressive_archive_inner(
        database,
        target_ref,
        Some(domain_ref),
        purpose,
        requested_by,
        0,
        false,
    )
    .await?
    .request)
}

/// Legacy convenience path that immediately attaches current capacity after writing a Work
/// Order.  Product routes must use [`request_progressive_archive`] instead so batch work cannot
/// bypass the common queue.  It remains temporarily for protocol-compatibility test fixtures.
pub async fn request_progressive_archive_and_lease(
    database: &Database,
    target_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    valid_for_minutes: i32,
) -> Result<RequestLeaseOutcome, RequestLeaseError> {
    request_progressive_archive_inner(
        database,
        target_ref,
        None,
        purpose,
        requested_by,
        valid_for_minutes,
        true,
    )
    .await
}

async fn request_progressive_archive_inner(
    database: &Database,
    target_ref: Uuid,
    explicit_domain_ref: Option<Uuid>,
    purpose: &str,
    requested_by: &str,
    valid_for_minutes: i32,
    issue_lease: bool,
) -> Result<RequestLeaseOutcome, RequestLeaseError> {
    if !acquisition_chain_schema_is_ready(database)
        .await
        .map_err(AcquisitionChainError::from)?
        || !lease_schema_is_ready(database)
            .await
            .map_err(AcquisitionChainError::from)?
    {
        return Err(AcquisitionChainError::SchemaUnavailable.into());
    }
    let mut transaction = database
        .pool()
        .begin()
        .await
        .map_err(AcquisitionChainError::from)?;
    // Every progressive path locks Target before Authorization. The worker uses the same order;
    // keeping it here prevents a person clicking Continue from deadlocking the minute tick.
    let target: Option<(String, String)> = sqlx::query_as(
        "SELECT platform,target_kind FROM collection_observation_target \
         WHERE target_ref=$1 FOR UPDATE",
    )
    .bind(target_ref)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(AcquisitionChainError::from)?;
    let Some((platform, target_kind)) = target else {
        return Err(AcquisitionChainError::UnknownTarget.into());
    };
    let qualifying_authorization =
        match progressive_authorization_in_transaction(&mut transaction, &platform, &target_kind)
            .await
            .map_err(AcquisitionChainError::from)?
        {
            ProgressiveAuthorization::Qualified(authorization_ref) => authorization_ref,
            ProgressiveAuthorization::TooSmall(current_bound) => {
                transaction
                    .rollback()
                    .await
                    .map_err(AcquisitionChainError::from)?;
                return Err(
                    AcquisitionChainError::ProgressiveArchiveAuthorizationTooSmall {
                        current_bound,
                    }
                    .into(),
                );
            }
            ProgressiveAuthorization::Missing => {
                transaction
                    .rollback()
                    .await
                    .map_err(AcquisitionChainError::from)?;
                return Err(AcquisitionChainError::ProgressiveArchiveAuthorizationMissing.into());
            }
        };
    if let Some((root_work_order_ref, root_purpose)) =
        canonical_progressive_root_in_transaction(&mut transaction, target_ref)
            .await
            .map_err(AcquisitionChainError::from)?
    {
        match progressive_root_directory_state_in_transaction(&mut transaction, root_work_order_ref)
            .await
            .map_err(AcquisitionChainError::from)?
        {
            ProgressiveRootDirectoryState::Ready => {
                if root_purpose != purpose {
                    transaction
                        .rollback()
                        .await
                        .map_err(AcquisitionChainError::from)?;
                    return Err(AcquisitionChainError::ProgressiveArchivePurposeMismatch.into());
                }
                let monitoring_enabled: bool = sqlx::query_scalar(
                    "SELECT monitoring_enabled FROM collection_observation_target WHERE target_ref=$1",
                )
                .bind(target_ref)
                .fetch_one(&mut *transaction)
                .await
                .map_err(AcquisitionChainError::from)?;
                let result = match advance_progressive_archive_in_transaction(
                    &mut transaction,
                    target_ref,
                    root_work_order_ref,
                    qualifying_authorization,
                    explicit_domain_ref,
                    purpose,
                    requested_by,
                    monitoring_enabled,
                    valid_for_minutes,
                    issue_lease,
                )
                .await?
                {
                    ProgressiveAdvance::Outcome(outcome) => outcome,
                    ProgressiveAdvance::Skipped(reason) => {
                        transaction
                            .rollback()
                            .await
                            .map_err(AcquisitionChainError::from)?;
                        return Err(
                            AcquisitionChainError::ProgressiveArchiveNotReady { reason }.into()
                        );
                    }
                    ProgressiveAdvance::Completed => {
                        transaction
                            .commit()
                            .await
                            .map_err(AcquisitionChainError::from)?;
                        return Err(AcquisitionChainError::ProgressiveArchiveNotReady {
                            reason: "archive_baseline_complete",
                        }
                        .into());
                    }
                };
                transaction
                    .commit()
                    .await
                    .map_err(AcquisitionChainError::from)?;
                return Ok(result);
            }
            ProgressiveRootDirectoryState::InProgress => {
                if root_purpose != purpose {
                    transaction
                        .rollback()
                        .await
                        .map_err(AcquisitionChainError::from)?;
                    return Err(AcquisitionChainError::ProgressiveArchivePurposeMismatch.into());
                }
                transaction
                    .rollback()
                    .await
                    .map_err(AcquisitionChainError::from)?;
                return Err(AcquisitionChainError::ProgressiveArchiveNotReady {
                    reason: "detail_batch_in_flight",
                }
                .into());
            }
            ProgressiveRootDirectoryState::RebuildRequired => {
                // Keep the old root and its Packages immutable.  It never proved the bounded
                // homepage directory, so the next admitted root is a normal first directory
                // collection, not a continuation of its partial detail batches.
            }
        }
    }
    let request = request_and_admit_in_transaction_with_progressive_resume(
        &mut transaction,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        explicit_domain_ref,
        &[],
        Some(qualifying_authorization),
        true,
    )
    .await?;
    let lease = if let Some(work_order_ref) = request.work_order_ref {
        write_progressive_marker(
            &mut transaction,
            work_order_ref,
            work_order_ref,
            PROGRESSIVE_ARCHIVE_DIRECTORY_LIMIT,
        )
        .await
        .map_err(AcquisitionChainError::from)?;
        if issue_lease {
            assign_current_capacity_to_queued_work_order(
                &mut transaction,
                work_order_ref,
                target_ref,
                "deep_archive",
                &[],
            )
            .await?;
            Some(
                issue_work_order_lease_in_transaction(
                    &mut transaction,
                    work_order_ref,
                    valid_for_minutes,
                )
                .await?,
            )
        } else {
            None
        }
    } else {
        None
    };
    transaction
        .commit()
        .await
        .map_err(AcquisitionChainError::from)?;
    Ok(RequestLeaseOutcome { request, lease })
}

/// Admit one exact, person-selected set of existing materials for bounded deepening.
///
/// It shares the ordinary authorization/admission/work-order chain.  The only extra fact is the
/// exact content set written in the same transaction as the Work Order; no later scheduler query
/// is allowed to replace it with "whatever is newest now".
pub async fn request_and_admit_material_targets(
    database: &Database,
    target_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
) -> Result<RequestOutcome, AcquisitionChainError> {
    validate_material_targets(material_targets)?;
    request_and_admit_inner(
        database,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        material_targets,
        None,
    )
    .await
}

/// Admit an exact material set for one explicitly selected Domain.
pub async fn request_and_admit_material_targets_for_domain(
    database: &Database,
    target_ref: Uuid,
    domain_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
) -> Result<RequestOutcome, AcquisitionChainError> {
    validate_material_targets(material_targets)?;
    if !acquisition_chain_schema_is_ready(database).await? {
        return Err(AcquisitionChainError::SchemaUnavailable);
    }
    let mut transaction = database.pool().begin().await?;
    let outcome = request_and_admit_in_transaction_scoped(
        &mut transaction,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        Some(domain_ref),
        material_targets,
        None,
        None,
        false,
    )
    .await?;
    transaction.commit().await?;
    Ok(outcome)
}

/// Topic research composes its frozen round slots with ordinary Collection admission atomically.
/// The caller holds its purpose/round lock; this helper still runs all existing authorization,
/// capacity and domain gates and never issues an execution lease or visits a platform.
pub async fn request_and_admit_material_targets_for_domain_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    domain_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
) -> Result<RequestOutcome, AcquisitionChainError> {
    validate_material_targets(material_targets)?;
    request_and_admit_in_transaction_scoped(
        transaction,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        Some(domain_ref),
        material_targets,
        None,
        None,
        false,
    )
    .await
}

/// Explicit temporary search uses the same authorization, capacity and domain admission gates.
pub async fn request_and_admit_keyword_search_for_domain_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    domain_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    authorization_ref: Uuid,
) -> Result<RequestOutcome, AcquisitionChainError> {
    request_and_admit_in_transaction_scoped(
        transaction,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        Some(domain_ref),
        &[],
        Some(authorization_ref),
        None,
        false,
    )
    .await
}

/// A person explicitly requests the current creator-directory gaps, including accepted patrol
/// additions. Freeze that exact scope in a new ordinary material request; never reopen a root.
pub async fn request_creator_directory_gaps(
    database: &Database,
    target_ref: Uuid,
    purpose: &str,
    requested_by: &str,
) -> Result<RequestOutcome, AcquisitionChainError> {
    request_creator_directory_gaps_inner(database, target_ref, None, purpose, requested_by, None)
        .await
}

pub async fn request_creator_directory_gaps_for_domain(
    database: &Database,
    target_ref: Uuid,
    domain_ref: Uuid,
    purpose: &str,
    requested_by: &str,
) -> Result<RequestOutcome, AcquisitionChainError> {
    request_creator_directory_gaps_inner(
        database,
        target_ref,
        Some(domain_ref),
        purpose,
        requested_by,
        None,
    )
    .await
}

async fn request_creator_directory_gaps_inner(
    database: &Database,
    target_ref: Uuid,
    explicit_domain_ref: Option<Uuid>,
    purpose: &str,
    requested_by: &str,
    required_authorization_ref: Option<Uuid>,
) -> Result<RequestOutcome, AcquisitionChainError> {
    let mut transaction = database.pool().begin().await?;
    let kind: Option<String> = sqlx::query_scalar(
        "SELECT target_kind FROM collection_observation_target WHERE target_ref=$1 FOR UPDATE",
    )
    .bind(target_ref)
    .fetch_optional(&mut *transaction)
    .await?;
    if kind.as_deref() != Some("creator") {
        return Err(AcquisitionChainError::UnknownTarget);
    }
    let follow_rule_revision_ref: Option<Uuid> =
        if requested_by == "agent" && purpose == CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE {
            let revision: Option<Uuid> = sqlx::query_scalar(
                "SELECT revision.rule_revision_ref FROM collection_observation_target target \
             JOIN collection_monitor_rule rule ON rule.target_ref=target.target_ref \
             JOIN collection_monitor_rule_revision revision \
               ON revision.rule_revision_ref=rule.active_revision_ref \
             WHERE target.target_ref=$1 AND target.lifecycle_state='monitoring' \
               AND target.monitoring_enabled AND rule.retired_at IS NULL \
               AND revision.automatic_enabled AND revision.creator_follow_details \
               AND (SELECT person_choice.creator_follow_details \
                    FROM collection_monitor_rule_revision person_choice \
                    WHERE person_choice.rule_ref=rule.rule_ref \
                      AND person_choice.created_by='person' \
                    ORDER BY person_choice.revision DESC LIMIT 1) IS TRUE \
             ORDER BY rule.created_at,rule.rule_ref LIMIT 1",
            )
            .bind(target_ref)
            .fetch_optional(&mut *transaction)
            .await?;
            Some(
                revision.ok_or(AcquisitionChainError::ProgressiveArchiveNotReady {
                    reason: "auto_detail_rule_disabled",
                })?,
            )
        } else {
            None
        };
    let candidate_domains: Vec<Uuid> = sqlx::query_scalar(
        "SELECT relation.domain_ref FROM observation_domain_target relation \
         JOIN observation_domain domain USING(domain_ref) \
         WHERE relation.target_ref=$1 AND domain.status='active' \
           AND (NOT $3::bool OR relation.role='primary') \
           AND (($2::uuid IS NOT NULL AND relation.domain_ref=$2) \
                OR ($2::uuid IS NULL AND relation.role='primary')) \
         ORDER BY domain.created_at,domain.domain_ref LIMIT 2 FOR SHARE OF relation,domain",
    )
    .bind(target_ref)
    .bind(explicit_domain_ref)
    .bind(explicit_domain_ref.is_some() && follow_rule_revision_ref.is_some())
    .fetch_all(&mut *transaction)
    .await?;
    let Some(domain_ref) = (if explicit_domain_ref.is_some() || candidate_domains.len() == 1 {
        candidate_domains.into_iter().next()
    } else {
        None
    }) else {
        return Err(AcquisitionChainError::TargetDomainUnassigned);
    };
    let gaps: Vec<(Uuid, bool, bool, bool, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(concat!(
        "WITH ", crate::archive_ledger::directory_works_sql!("target.target_ref=$1", "true"),
        r#" SELECT directory_work.content_public_ref, NOT directory_work.has_detail AS needs_detail,
            (directory_work.has_detail AND $3='person' AND comment_need.needs_comments) AS needs_comments, EXISTS (
            SELECT 1 FROM collection_work_order scoped_order
            JOIN collection_work_order_material_target scope USING(work_order_ref)
            JOIN collection_work_order_domain_usage scoped_usage USING(work_order_ref)
            LEFT JOIN collection_work_order_lease lease USING(work_order_ref)
            WHERE scoped_order.target_ref=$1
              AND scoped_usage.domain_ref=$2
              AND scope.content_public_ref=directory_work.content_public_ref
              AND (scoped_order.queue_state IN ('queued','leased')
                   OR (lease.released_at IS NULL AND lease.expires_at>scope_001_now()))) AS in_flight,
            (/*executable*/ AND ($3='person' OR (
              NOT /*already_stopped*/ AND NOT /*budget_blocked*/
            ))) AS schedulable
          FROM directory_work
          JOIN linggan_material_content content ON content.public_ref=directory_work.content_public_ref
          LEFT JOIN LATERAL (
            SELECT detail.comment_count_state,detail.comment_count
            FROM linggan_material_content_detail detail
            JOIN linggan_runtime_capture_package detail_package ON detail_package.package_ref=detail.package_ref
            JOIN linggan_runtime_submission_receipt detail_receipt ON detail_receipt.package_ref=detail.package_ref
            JOIN linggan_runtime_record_disposition detail_disposition
              ON detail_disposition.package_ref=detail.package_ref
             AND detail_disposition.record_ordinal=detail.record_ordinal
            WHERE detail.content_public_ref=directory_work.content_public_ref
              AND detail_receipt.material_admission='ACCEPTED'
              AND detail_disposition.disposition<>'quarantined'
            ORDER BY detail_package.accepted_at DESC,detail.created_at DESC LIMIT 1
          ) latest_detail ON true
          LEFT JOIN LATERAL (
            SELECT comment_package.package_ref,
                   comment_package.coverage#>'{target,commentCollection}' AS receipt,
                   EXISTS (SELECT 1 FROM linggan_material_comment admitted_comment
                           WHERE admitted_comment.package_ref=comment_package.package_ref
                             AND admitted_comment.content_public_ref=directory_work.content_public_ref
                             AND NOT admitted_comment.is_reply) AS has_comment_material
            FROM linggan_runtime_capture_package comment_package
            JOIN linggan_runtime_submission_receipt comment_receipt
              ON comment_receipt.package_ref=comment_package.package_ref
            WHERE comment_package.package_kind='comments'
              AND comment_package.platform=content.platform
              AND comment_package.coverage#>>'{target,contentExternalId}'=content.content_external_id
              AND comment_receipt.material_admission='ACCEPTED'
            ORDER BY comment_package.accepted_at DESC LIMIT 1
          ) latest_comments ON true
          CROSS JOIN LATERAL (SELECT (
              ((latest_comments.package_ref IS NULL
                OR NOT COALESCE(latest_comments.has_comment_material,false))
               AND latest_detail.comment_count_state='KNOWN'
               AND latest_detail.comment_count>0)
              OR (latest_comments.receipt->>'state'='partial'
                  AND latest_comments.receipt->>'stopReason' IN
                      ('comment_area_end','no_progress','collector_stopped_without_target'))
              OR (latest_detail.comment_count_state='UNKNOWN'
                  AND latest_comments.receipt->>'state'='complete'
                  AND latest_comments.receipt->>'stopReason'='no_progress'
                  AND latest_comments.receipt->>'pageCommentCount'='0'
                  AND latest_comments.receipt->>'uniqueCollectedCount'='0')
          ) AS needs_comments) comment_need
          WHERE (NOT directory_work.has_detail OR ($3='person' AND directory_work.has_detail AND comment_need.needs_comments))
            AND NOT directory_work.is_retired
            AND ($3='person' OR (
              EXISTS (SELECT 1 FROM ledger_patrol_packages patrol
                      JOIN linggan_material_discovery_finding finding
                        ON finding.package_ref=patrol.package_ref
                      WHERE patrol.target_ref=directory_work.target_ref
                        AND finding.content_public_ref=directory_work.content_public_ref)
              AND NOT EXISTS (SELECT 1 FROM ledger_registered_packages root
                              JOIN linggan_material_discovery_finding finding
                                ON finding.package_ref=root.package_ref
                              WHERE root.target_ref=directory_work.target_ref
                                AND root.lane='deep_archive'
                                AND EXISTS (SELECT 1 FROM linggan_runtime_record_disposition disposition
                                            WHERE disposition.package_ref=finding.package_ref
                                              AND disposition.record_ordinal=finding.record_ordinal
                                              AND disposition.disposition='accepted_for_library_discovery')
                                AND finding.content_public_ref=directory_work.content_public_ref)
            ))
            AND EXISTS (SELECT 1 FROM linggan_material_domain_usage usage
                        WHERE usage.content_public_ref=directory_work.content_public_ref
                          AND usage.domain_ref=$2)
          ORDER BY directory_work.content_public_ref"#,
    )
    .replace(
        "/*executable*/",
        &crate::execution_input_eligibility::has_executable_locator_predicate(
            "content.content_external_id",
        ),
    )
    .replace(
        "/*already_stopped*/",
        &crate::execution_input_eligibility::unchanged_input_block_predicate(
            "$1",
            "own_domain",
            "material_content",
            "directory_work.content_public_ref",
            "content.content_external_id",
        ),
    )
    .replace(
        "/*budget_blocked*/",
        &crate::execution_input_eligibility::budget_blocks_new_work_predicate(
            "$1",
            "own_domain",
            "material_content",
            "directory_work.content_public_ref",
        ),
    )))
    .bind(target_ref)
    .bind(domain_ref)
    .bind(requested_by)
    .fetch_all(&mut *transaction)
    .await?;
    if gaps.is_empty() {
        return Err(AcquisitionChainError::ProgressiveArchiveNotReady {
            reason: if requested_by == "agent" {
                "no_eligible_follow_work"
            } else {
                "no_missing_accepted_work"
            },
        });
    }
    let mut materials: Vec<MaterialDeepeningTarget> = gaps
        .iter()
        .filter(|(_, _, _, in_flight, schedulable)| !in_flight && *schedulable)
        .take(if requested_by == "agent" { 3 } else { 200 })
        .map(
            |(content_public_ref, needs_detail, needs_comments, _, _)| MaterialDeepeningTarget {
                content_public_ref: *content_public_ref,
                comment_limit: if *needs_detail || *needs_comments {
                    30
                } else {
                    0
                },
                reply_expand_limit: if *needs_detail || *needs_comments {
                    2
                } else {
                    0
                },
                acquire_media: *needs_detail,
                allow_ocr: *needs_detail,
                allow_asr: *needs_detail,
            },
        )
        .collect();
    if materials.is_empty() {
        return Err(AcquisitionChainError::ProgressiveArchiveNotReady {
            reason: if requested_by == "agent" {
                "no_eligible_follow_work"
            } else if gaps.iter().all(|(_, _, _, in_flight, _)| *in_flight) {
                "detail_batch_in_flight"
            } else {
                "detail_gap_not_schedulable"
            },
        });
    }
    // Freeze the actual accepted discovery package that introduced each selected work.
    // Automatic follow-up batches stay within one patrol round, so their detail tasks belong
    // to that readable user record. Explicit supplements retain their distinct request.
    let refs: Vec<Uuid> = materials.iter().map(|m| m.content_public_ref).collect();
    let origins:Vec<(Uuid,Uuid,Uuid)>=sqlx::query_as("SELECT DISTINCT ON(f.content_public_ref) f.content_public_ref,w.work_order_ref,p.package_ref FROM linggan_material_discovery_finding f JOIN linggan_runtime_capture_package p USING(package_ref) JOIN linggan_runtime_submission_receipt receipt USING(package_ref) JOIN collection_work_order_lease_task task ON task.task_id=p.task_id JOIN collection_work_order_lease lease USING(lease_ref) JOIN collection_work_order w USING(work_order_ref) WHERE f.content_public_ref=ANY($1) AND w.target_ref=$2 AND receipt.material_admission='ACCEPTED' AND ($4<>'agent' OR w.lane='patrol') AND EXISTS(SELECT 1 FROM collection_work_order_domain_usage u WHERE u.work_order_ref=w.work_order_ref AND u.domain_ref=$3) ORDER BY f.content_public_ref,p.accepted_at DESC,p.package_ref")
      .bind(&refs).bind(target_ref).bind(domain_ref).bind(requested_by).fetch_all(&mut *transaction).await?;
    let parent = if requested_by == "agent" && purpose == CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE {
        origins.first().map(|o| o.1)
    } else {
        None
    };
    if let Some(parent) = parent {
        materials.retain(|m| {
            origins
                .iter()
                .any(|o| o.0 == m.content_public_ref && o.1 == parent)
        });
    }
    if materials.is_empty() {
        return Err(AcquisitionChainError::ProgressiveArchiveNotReady {
            reason: "no_eligible_follow_work",
        });
    }
    if follow_rule_revision_ref.is_some() {
        let required = required_capabilities_for("creator", "deep_archive", true, true, true, true);
        let (ready_claimants, multiplier) =
            ready_batch_claim_slots_in(&mut transaction, "xhs", &required).await?;
        let ready_cap = ready_claimants.saturating_mul(i64::from(multiplier));
        let active_group_work: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM collection_work_order \
             WHERE dispatch_lane='batch' AND dispatch_group_key=$1 \
               AND queue_state IN ('queued','leased')",
        )
        .bind(format!("target:{target_ref}"))
        .fetch_one(&mut *transaction)
        .await?;
        if ready_cap == 0 || active_group_work >= ready_cap {
            return Err(AcquisitionChainError::ProgressiveArchiveNotReady {
                reason: "auto_detail_capacity_full",
            });
        }
    }
    let authorization_ref =
        if requested_by == "agent" && purpose == CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE {
            // The scope is now frozen. Pick a grant for this exact purpose that can cover it;
            // selecting a grant before knowing the number of works can strand a valid batch.
            let work_count = i32::try_from(materials.len()).unwrap_or(i32::MAX);
            Some(
                sqlx::query_scalar(
                    "SELECT authorization_ref FROM collection_acquisition_authorization \
                 WHERE platform='xhs' AND target_kind='creator' AND lane='deep_archive' \
                   AND purpose=$1 AND revoked_at IS NULL AND expires_at>scope_001_now() \
                   AND 'material_deepening'=ANY(allowed_task_templates) \
                   AND 'batch'=ANY(allowed_dispatch_lanes) \
                   AND (max_works_per_target IS NULL OR max_works_per_target >= $2) \
                   AND max_work_units >= $2 \
                 ORDER BY expires_at DESC,authorization_ref LIMIT 1 FOR UPDATE",
                )
                .bind(purpose)
                .bind(work_count)
                .fetch_optional(&mut *transaction)
                .await?
                .ok_or(AcquisitionChainError::ProgressiveArchiveNotReady {
                    reason: "auto_detail_authorization_scope_insufficient",
                })?,
            )
        } else {
            required_authorization_ref
        };
    let outcome = request_and_admit_in_transaction_scoped(
        &mut transaction,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        explicit_domain_ref,
        &materials,
        authorization_ref,
        follow_rule_revision_ref,
        false,
    )
    .await?;
    if let Some(order) = outcome.work_order_ref {
        if matches!(outcome.outcome, AdmissionOutcome::Admitted { .. }) {
            let origins:Vec<serde_json::Value>=origins.iter().filter(|o|materials.iter().any(|m|m.content_public_ref==o.0)).map(|o|serde_json::json!({"contentPublicRef":o.0,"workOrderRef":o.1,"discoveryPackageRef":o.2})).collect();
            sqlx::query("UPDATE collection_work_order SET stop_conditions=stop_conditions||jsonb_build_object('collectionUserOrigins',$2::jsonb,'collectionUserParentRef',$3::uuid) WHERE work_order_ref=$1 AND queue_state='queued' AND NOT EXISTS(SELECT 1 FROM collection_work_order_lease WHERE work_order_ref=$1)").bind(order).bind(serde_json::json!(origins)).bind(parent).execute(&mut *transaction).await?;
        }
    }
    transaction.commit().await?;
    Ok(outcome)
}

pub async fn request_admit_material_targets_and_lease(
    database: &Database,
    target_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
    valid_for_minutes: i32,
) -> Result<RequestLeaseOutcome, RequestLeaseError> {
    validate_material_targets(material_targets)?;
    request_admit_and_lease_inner(
        database,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        material_targets,
        None,
        valid_for_minutes,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn request_admit_and_lease_inner(
    database: &Database,
    target_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
    required_authorization_ref: Option<Uuid>,
    valid_for_minutes: i32,
) -> Result<RequestLeaseOutcome, RequestLeaseError> {
    if !acquisition_chain_schema_is_ready(database)
        .await
        .map_err(AcquisitionChainError::from)?
        || !lease_schema_is_ready(database)
            .await
            .map_err(AcquisitionChainError::from)?
    {
        return Err(AcquisitionChainError::SchemaUnavailable.into());
    }
    let mut transaction = database
        .pool()
        .begin()
        .await
        .map_err(AcquisitionChainError::from)?;
    let request = request_and_admit_in_transaction(
        &mut transaction,
        target_ref,
        lane,
        purpose,
        requested_by,
        material_targets,
        required_authorization_ref,
    )
    .await?;
    let lease = if let Some(work_order_ref) = request.work_order_ref {
        assign_current_capacity_to_queued_work_order(
            &mut transaction,
            work_order_ref,
            target_ref,
            lane,
            material_targets,
        )
        .await?;
        Some(
            issue_work_order_lease_in_transaction(
                &mut transaction,
                work_order_ref,
                valid_for_minutes,
            )
            .await?,
        )
    } else {
        None
    };
    if requested_by == "agent" && lane == "patrol" && lease.is_some() {
        sqlx::query(
            "UPDATE collection_observation_target \
             SET last_patrol_dispatched_at=scope_001_now() WHERE target_ref=$1",
        )
        .bind(target_ref)
        .execute(&mut *transaction)
        .await
        .map_err(AcquisitionChainError::from)?;
    }
    transaction
        .commit()
        .await
        .map_err(AcquisitionChainError::from)?;
    Ok(RequestLeaseOutcome { request, lease })
}

/// Admit one frozen material set under the exact authorization already linked to that material.
///
/// This is intentionally narrower than ordinary admission: a reobservation may not discover a
/// second, broader grant for the same target class and use it as an authorization fallback.
pub async fn request_and_admit_material_targets_under_authorization(
    database: &Database,
    target_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
    authorization_ref: Uuid,
) -> Result<RequestOutcome, AcquisitionChainError> {
    validate_material_targets(material_targets)?;
    request_and_admit_inner(
        database,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        material_targets,
        Some(authorization_ref),
    )
    .await
}

/// The transaction-aware form used when the caller must make admission and the next durable
/// execution step indivisible.  Reobservation is such an operation: committing a new Work Order
/// before its Lease exists leaves a window in which another request cannot distinguish a pending
/// instruction from an executable scope.
///
/// The caller owns the surrounding transaction and must have checked the schema before it began.
/// This keeps the target row lock acquired below through the subsequent lease issue.
pub(crate) async fn request_and_admit_material_targets_under_authorization_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
    authorization_ref: Uuid,
) -> Result<RequestOutcome, AcquisitionChainError> {
    validate_material_targets(material_targets)?;
    request_and_admit_in_transaction(
        transaction,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        material_targets,
        Some(authorization_ref),
    )
    .await
}

pub(crate) async fn request_and_admit_material_targets_under_authorization_for_domain_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    domain_ref: Uuid,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
    authorization_ref: Uuid,
) -> Result<RequestOutcome, AcquisitionChainError> {
    validate_material_targets(material_targets)?;
    request_and_admit_in_transaction_scoped(
        transaction,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        Some(domain_ref),
        material_targets,
        Some(authorization_ref),
        None,
        false,
    )
    .await
}

async fn request_and_admit_inner(
    database: &Database,
    target_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
    required_authorization_ref: Option<Uuid>,
) -> Result<RequestOutcome, AcquisitionChainError> {
    if !acquisition_chain_schema_is_ready(database).await? {
        return Err(AcquisitionChainError::SchemaUnavailable);
    }
    let mut transaction = database.pool().begin().await?;

    let outcome = request_and_admit_in_transaction(
        &mut transaction,
        target_ref,
        lane,
        purpose,
        requested_by,
        material_targets,
        required_authorization_ref,
    )
    .await?;
    transaction.commit().await?;
    Ok(outcome)
}

pub(crate) async fn request_and_admit_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
    material_targets: &[MaterialDeepeningTarget],
    required_authorization_ref: Option<Uuid>,
) -> Result<RequestOutcome, AcquisitionChainError> {
    request_and_admit_in_transaction_with_progressive_resume(
        transaction,
        target_ref,
        lane,
        purpose,
        requested_by,
        None,
        material_targets,
        required_authorization_ref,
        false,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn request_and_admit_in_transaction_with_progressive_resume(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
    explicit_domain_ref: Option<Uuid>,
    material_targets: &[MaterialDeepeningTarget],
    required_authorization_ref: Option<Uuid>,
    allow_progressive_resume: bool,
) -> Result<RequestOutcome, AcquisitionChainError> {
    request_and_admit_in_transaction_scoped(
        transaction,
        target_ref,
        lane,
        purpose,
        requested_by,
        explicit_domain_ref,
        material_targets,
        required_authorization_ref,
        None,
        allow_progressive_resume,
    )
    .await
}

/// 与上面同一件事，接受规范材料作用域。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn request_and_admit_in_transaction_scoped(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
    explicit_domain_ref: Option<Uuid>,
    material_targets: &[MaterialDeepeningTarget],
    required_authorization_ref: Option<Uuid>,
    // 调度按规则算到期，它知道是哪一条该跑；其余入口传 `None`，沿用目标行上的当前规则。
    frozen_rule_revision_ref: Option<Uuid>,
    allow_progressive_resume: bool,
) -> Result<RequestOutcome, AcquisitionChainError> {
    admit_scoped(
        transaction,
        target_ref,
        lane,
        purpose,
        requested_by,
        explicit_domain_ref,
        material_targets,
        required_authorization_ref,
        frozen_rule_revision_ref,
        allow_progressive_resume,
        false,
    )
    .await
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(crate) async fn admit_scoped(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    lane: &str,
    purpose: &str,
    requested_by: &str,
    explicit_domain_ref: Option<Uuid>,
    material_targets: &[MaterialDeepeningTarget],
    required_authorization_ref: Option<Uuid>,
    // 调度按规则算到期，它知道是哪一条该跑；其余入口传 `None`，沿用目标行上的当前规则。
    frozen_rule_revision_ref: Option<Uuid>,
    allow_progressive_resume: bool,
    direct: bool,
) -> Result<RequestOutcome, AcquisitionChainError> {
    let scope = DeepeningScope {
        material: material_targets,
        direct,
    };
    let target: Option<(String, String, String)> = sqlx::query_as(
        "SELECT platform, target_kind, lifecycle_state \
         FROM collection_observation_target WHERE target_ref = $1 FOR UPDATE",
    )
    .bind(target_ref)
    .fetch_optional(&mut **transaction)
    .await?;
    let Some((platform, target_kind, lifecycle_state)) = target else {
        return Err(AcquisitionChainError::UnknownTarget);
    };
    // A Request freezes one active primary Domain purpose. Unassigned and reference-only targets
    // cannot be scheduled automatically; a separately selected Domain entry point may request
    // reference work explicitly.
    let candidate_domains: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT relation.domain_ref, relation.role \
         FROM observation_domain_target relation \
         JOIN observation_domain domain USING(domain_ref) \
         WHERE relation.target_ref=$1 AND domain.status='active' \
           AND (($2::uuid IS NOT NULL AND relation.domain_ref=$2) \
                OR ($2::uuid IS NULL AND relation.role='primary')) \
         ORDER BY domain.created_at, relation.domain_ref LIMIT 2 \
         FOR SHARE OF domain",
    )
    .bind(target_ref)
    .bind(explicit_domain_ref)
    .fetch_all(&mut **transaction)
    .await?;
    let request_domain = if explicit_domain_ref.is_some() || candidate_domains.len() == 1 {
        candidate_domains.into_iter().next()
    } else {
        None
    };
    let Some((domain_ref, observation_role)) = request_domain else {
        return Err(AcquisitionChainError::TargetDomainUnassigned);
    };
    // 前置状态按 lane 分开。
    //
    // **深度建档是一次性的**：只有待决的目标能申请，否则同一个博主会被反复全量建档。
    // **巡检本来就要反复申请**：它的前置是「已经建过档」，因此允许 archiving 与
    // monitoring。产品规则明写「深度建档必须完成之后才能启用监控」，两者的前置本就不同。
    //
    // 此前这里对所有 lane 一律要求 pending_decision，结果是巡检**永远派不出去**——
    // 目标一旦进入 archiving 就再也无法申请。这个缺陷由第一轮 tick 当场暴露。
    let legacy_keyword_baseline_repairable =
        if lane == "deep_archive" && target_kind == "keyword" && scope.is_empty() {
            match crate::collection_control::keyword_archive_baseline_in(transaction, target_ref)
                .await?
            {
                crate::collection_control::KeywordArchiveBaseline::Missing => true,
                crate::collection_control::KeywordArchiveBaseline::Qualified => false,
                crate::collection_control::KeywordArchiveBaseline::Unavailable => {
                    return Err(AcquisitionChainError::SchemaUnavailable);
                }
            }
        } else {
            false
        };
    let requestable = match lane {
        // A fixed material set is a follow-up to an admitted baseline.  It may deepen an archived
        // or monitored creator, but it still uses the existing deep-archive authorization class.
        // 关键词的详情补采也走这一支，但它的前置状态多一个 `pending_decision`：
        // `0042` 的 CHECK 禁止关键词进入 `archiving`/`archived`，所以一个刚建完档的
        // 关键词仍然停在 `pending_decision`。
        "deep_archive" if target_kind == "keyword" && !material_targets.is_empty() => {
            matches!(
                lifecycle_state.as_str(),
                "pending_decision" | "archiving" | "archived" | "monitoring" | "paused"
            )
        }
        "deep_archive" if !scope.is_empty() => matches!(
            lifecycle_state.as_str(),
            "pending_decision" | "archiving" | "archived" | "monitoring" | "paused"
        ),
        "deep_archive" if allow_progressive_resume && target_kind == "creator" => matches!(
            lifecycle_state.as_str(),
            "pending_decision" | "archiving" | "archived" | "monitoring" | "paused"
        ),
        // Keywords may carry historical patrol state from before the archive-first rule.  Only a
        // missing qualified search baseline may be repaired here.  A target with a baseline but
        // pending details must use its material-scoped continuation, and a complete target must
        // not scan the whole surface again. Patrol itself stays blocked by its completion gate.
        "deep_archive" if target_kind == "keyword" => {
            legacy_keyword_baseline_repairable
                && matches!(
                    lifecycle_state.as_str(),
                    "pending_decision" | "monitoring" | "paused"
                )
        }
        // `archiving` is accepted only so the scheduler can recover an expired bounded baseline.
        // Admission merges only an exact never-claimed order; the scheduler also caps batch work.
        "deep_archive" => matches!(lifecycle_state.as_str(), "pending_decision" | "archiving"),
        // Manual observation is an ordinary bounded observation of a resolved
        // target. It may be useful before historical archiving is complete; only
        // an explicitly dismissed target is out of scope.
        "patrol" if requested_by == "person" => lifecycle_state != "dismissed",
        // The scheduler reaches this only through an enabled due rule. The
        // lifecycle check keeps a stopped or dismissed target from running.
        "patrol" => lifecycle_state == "monitoring",
        _ => matches!(lifecycle_state.as_str(), "archiving" | "monitoring"),
    };
    if !requestable {
        return Err(AcquisitionChainError::TargetNotRequestable {
            state: lifecycle_state,
        });
    }
    // This is the non-bypassable patrol gate.  Rules, scheduler ticks and manual observation
    // all create patrol through this chain; enforcing it here means none can create a Work Order
    // until the keyword's accepted search archive and detail material are complete.
    if lane == "patrol" && target_kind == "keyword" {
        match crate::collection_control::keyword_archive_completion_in(transaction, target_ref)
            .await?
        {
            crate::collection_control::KeywordArchiveCompletion::Complete => {}
            crate::collection_control::KeywordArchiveCompletion::Incomplete => {
                return Err(AcquisitionChainError::KeywordArchiveIncomplete);
            }
            crate::collection_control::KeywordArchiveCompletion::Unavailable => {
                return Err(AcquisitionChainError::SchemaUnavailable);
            }
        }
    }

    let request_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_acquisition_request \
             (request_ref, target_ref, domain_ref, observation_role, lane, purpose, requested_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(request_ref)
    .bind(target_ref)
    .bind(domain_ref)
    .bind(&observation_role)
    .bind(lane)
    .bind(purpose)
    .bind(requested_by)
    .execute(&mut **transaction)
    .await?;

    ensure_material_targets_belong_to_platform(&mut *transaction, &platform, material_targets)
        .await?;
    let facts = gather_facts(
        &mut *transaction,
        &platform,
        &target_kind,
        lane,
        purpose,
        requested_by,
        target_ref,
        scope,
        required_authorization_ref,
        allow_progressive_resume,
        frozen_rule_revision_ref,
    )
    .await?;
    let outcome = decide_admission(&facts.admission);
    let decision_reason_code = reason_code(&outcome, &facts.admission);

    let decision_ref = Uuid::new_v4();
    let authorization_ref = match &outcome {
        AdmissionOutcome::Admitted { authorization_ref } => Uuid::parse_str(authorization_ref).ok(),
        // A merge points at an existing Work Order rather than creating a new authorization
        // decision.  The persisted decision contract therefore requires this field to remain
        // empty; strict matching is done against that live Work Order's authorization and its
        // complete frozen material scope before `decide_admission` is called.
        _ => None,
    };
    sqlx::query(
        "INSERT INTO collection_admission_decision \
             (decision_ref, request_ref, outcome, unanswered_question, reason_code, reason, \
              authorization_ref,target_ref,station_ref,installation_ref,account_ref,eligibility_ref,monitor_rule_revision_ref) \
         VALUES ($1, $2, $3, $4, $5, $6, $7,$8,$9,$10,$11,$12,$13)",
    )
    .bind(decision_ref)
    .bind(request_ref)
    .bind(outcome.code())
    .bind(outcome.unanswered_question().map(|q| q.number()))
    .bind(decision_reason_code)
    .bind(reason_text(&outcome))
    .bind(authorization_ref)
    .bind(target_ref)
    // A Request/Decision records no fictional assigned station.  Station, account,
    // quota, risk and capability are facts of the later atomic claim.
    .bind(Option::<Uuid>::None)
    .bind(Option::<Uuid>::None)
    .bind(Option::<Uuid>::None)
    .bind(Option::<Uuid>::None)
    .bind(facts.monitor_rule_revision_ref)
    .execute(&mut **transaction)
    .await?;

    let work_order_ref = if outcome.permits_work_order() {
        let work_order_ref = write_work_order(
            &mut *transaction,
            decision_ref,
            request_ref,
            target_ref,
            lane,
            authorization_ref,
            facts.monitor_rule_revision_ref,
            requested_by,
            facts.dispatch_lane,
            facts.task_template,
            facts.estimated_work_units,
            purpose,
            scope,
        )
        .await?;
        sqlx::query(
            "INSERT INTO collection_work_order_domain_usage \
             (work_order_ref,request_ref,domain_ref,role,basis_kind) \
             VALUES($1,$2,$3,$4,'admitted')",
        )
        .bind(work_order_ref)
        .bind(request_ref)
        .bind(domain_ref)
        .bind(&observation_role)
        .execute(&mut **transaction)
        .await?;
        write_material_targets(&mut *transaction, work_order_ref, material_targets).await?;
        // 工单写下的就是这一次要执行的输入，所以输入冻结在这里发生：停过而输入真的变了的
        // 对象，在这里把当前资格交还给它（同一个 epoch 的当前行就地更新，并指回停过的那一行）。
        // 返回值不入调用方契约——「这一次为什么又能跑了」的可追溯性住在台账行上，不靠一个计数转述。
        let _reconciled =
            crate::execution_input_eligibility::open_successors_for_reopened_inputs_in_transaction(
                &mut *transaction,
                target_ref,
                &material_targets
                    .iter()
                    .map(|target| target.content_public_ref)
                    .collect::<Vec<_>>(),
            )
            .await?;
        Some(work_order_ref)
    } else if matches!(&outcome, AdmissionOutcome::Merge { .. }) {
        let work_order_ref = facts.merge_work_order_ref.ok_or_else(|| {
            sqlx::Error::Protocol("merge outcome has no compatible queued Work Order".to_owned())
        })?;
        sqlx::query(
            "INSERT INTO collection_work_order_domain_usage \
             (work_order_ref,request_ref,domain_ref,role,basis_kind) \
             VALUES($1,$2,$3,$4,'merged')",
        )
        .bind(work_order_ref)
        .bind(request_ref)
        .bind(domain_ref)
        .bind(&observation_role)
        .execute(&mut **transaction)
        .await?;
        Some(work_order_ref)
    } else {
        None
    };

    if matches!(outcome, AdmissionOutcome::Reuse { .. }) {
        insert_reuse_domain_usage(
            &mut *transaction,
            request_ref,
            domain_ref,
            &observation_role,
            material_targets,
        )
        .await?;
    }

    Ok(RequestOutcome {
        request_ref,
        decision_ref,
        outcome,
        reason_code: decision_reason_code,
        work_order_ref,
    })
}

async fn insert_reuse_domain_usage(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    request_ref: Uuid,
    domain_ref: Uuid,
    role: &str,
    targets: &[MaterialDeepeningTarget],
) -> Result<(), AcquisitionChainError> {
    for target in targets {
        let package_ref: Option<Uuid> = sqlx::query_scalar(
            "SELECT finding.package_ref \
             FROM linggan_material_discovery_finding finding \
             JOIN linggan_runtime_capture_package package USING(package_ref) \
             JOIN linggan_runtime_submission_receipt receipt USING(package_ref) \
             JOIN linggan_runtime_record_disposition disposition \
               ON disposition.package_ref=finding.package_ref \
              AND disposition.record_ordinal=finding.record_ordinal \
             WHERE finding.content_public_ref=$1 \
               AND disposition.disposition='accepted_for_library_discovery' \
               AND receipt.material_admission='ACCEPTED' \
             ORDER BY package.accepted_at DESC,package.package_ref DESC LIMIT 1",
        )
        .bind(target.content_public_ref)
        .fetch_optional(&mut **transaction)
        .await?;
        let Some(package_ref) = package_ref else {
            continue;
        };
        sqlx::query(
            "INSERT INTO linggan_material_domain_usage \
             (usage_ref,content_public_ref,domain_ref,role,basis_kind,request_ref,package_ref) \
             VALUES($1,$2,$3,$4,'admission_reuse',$5,$6) \
             ON CONFLICT (content_public_ref,domain_ref,request_ref) \
             WHERE basis_kind='admission_reuse' DO NOTHING",
        )
        .bind(Uuid::new_v4())
        .bind(target.content_public_ref)
        .bind(domain_ref)
        .bind(role)
        .bind(request_ref)
        .bind(package_ref)
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}

fn validate_material_targets(
    material_targets: &[MaterialDeepeningTarget],
) -> Result<(), AcquisitionChainError> {
    if material_targets.is_empty() || material_targets.len() > 200 {
        return Err(AcquisitionChainError::InvalidMaterialTargets);
    }
    let mut identities = std::collections::HashSet::new();
    if material_targets.iter().any(|target| {
        !identities.insert(target.content_public_ref)
            || !(0..=30).contains(&target.comment_limit)
            || !(0..=2).contains(&target.reply_expand_limit)
            || (target.comment_limit == 0 && target.reply_expand_limit != 0)
    }) {
        return Err(AcquisitionChainError::InvalidMaterialTargets);
    }
    Ok(())
}

async fn ensure_material_targets_belong_to_platform(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    platform: &str,
    material_targets: &[MaterialDeepeningTarget],
) -> Result<(), AcquisitionChainError> {
    if material_targets.is_empty() {
        return Ok(());
    }
    let refs: Vec<Uuid> = material_targets
        .iter()
        .map(|target| target.content_public_ref)
        .collect();
    let matched: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_content \
         WHERE public_ref = ANY($1) AND platform = $2",
    )
    .bind(&refs)
    .bind(platform)
    .fetch_one(&mut **transaction)
    .await?;
    if usize::try_from(matched).ok() != Some(material_targets.len()) {
        return Err(AcquisitionChainError::InvalidMaterialTargets);
    }
    Ok(())
}

async fn write_material_targets(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    work_order_ref: Uuid,
    material_targets: &[MaterialDeepeningTarget],
) -> Result<(), sqlx::Error> {
    for (index, target) in material_targets.iter().enumerate() {
        sqlx::query(
            "INSERT INTO collection_work_order_material_target \
             (work_order_ref,content_public_ref,ordinal,comment_limit,reply_expand_limit, \
              acquire_media,allow_ocr,allow_asr) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(work_order_ref)
        .bind(target.content_public_ref)
        .bind(i32::try_from(index + 1).unwrap_or(i32::MAX))
        .bind(target.comment_limit)
        .bind(target.reply_expand_limit)
        .bind(target.acquire_media)
        .bind(target.allow_ocr)
        .bind(target.allow_asr)
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}

/// Collect only facts the server can actually establish.
struct GatheredFacts {
    admission: AdmissionFacts,
    merge_work_order_ref: Option<Uuid>,
    monitor_rule_revision_ref: Option<Uuid>,
    dispatch_lane: &'static str,
    task_template: &'static str,
    estimated_work_units: i32,
}

async fn gather_facts(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    platform: &str,
    target_kind: &str,
    lane: &str,
    purpose: &str,
    requested_by: &str,
    target_ref: Uuid,
    scope: DeepeningScope<'_>,
    required_authorization_ref: Option<Uuid>,
    progressive_archive: bool,
    // 调度指定了到期的是哪一条规则时，冻这一条；`None` 才回落到目标行上的当前规则。
    frozen_rule_revision_ref: Option<Uuid>,
) -> Result<GatheredFacts, sqlx::Error> {
    let dispatch_lane = dispatch_lane_for(lane, requested_by);
    let task_template = task_template_for(target_kind, lane, !scope.is_empty());
    let estimated_work_units = estimated_work_units_for(task_template, scope.len());
    let authorization: Option<(Uuid, Option<i32>)> = sqlx::query_as(
        "SELECT auth.authorization_ref,auth.max_targets FROM collection_acquisition_authorization auth \
         WHERE platform = $1 AND target_kind = $2 AND lane = $3 \
           AND revoked_at IS NULL AND expires_at > scope_001_now() \
           AND $4=ANY(allowed_task_templates) AND $5=ANY(allowed_dispatch_lanes) \
           AND ($6::uuid IS NULL OR authorization_ref=$6) \
           AND (auth.purpose NOT LIKE 'insights_comments:%' OR ($6 IS NOT NULL AND $11='agent' \
             AND EXISTS (SELECT 1 FROM collection_observation_target t JOIN observation_domain_target u USING(target_ref) \
               WHERE t.target_ref=$12 AND t.source='scheduled' AND t.purpose_kind='single_run' \
                 AND auth.purpose='insights_comments:' || u.domain_ref::text))) \
           AND ($7::integer=0 OR max_works_per_target IS NULL OR max_works_per_target >= $7) \
           AND max_work_units >= $8 \
           AND (auth.purpose<>$9 OR ($10=$9 AND $11='agent' AND EXISTS ( \
             SELECT 1 FROM collection_observation_target target \
             JOIN collection_monitor_rule rule ON rule.target_ref=target.target_ref \
             JOIN collection_monitor_rule_revision revision \
               ON revision.rule_revision_ref=rule.active_revision_ref \
             WHERE target.target_ref=$12 AND target.lifecycle_state='monitoring' \
               AND target.monitoring_enabled AND rule.retired_at IS NULL \
               AND revision.rule_revision_ref=$13 AND revision.automatic_enabled \
               AND revision.creator_follow_details \
               AND (SELECT person_choice.creator_follow_details \
                    FROM collection_monitor_rule_revision person_choice \
                    WHERE person_choice.rule_ref=rule.rule_ref \
                      AND person_choice.created_by='person' \
                    ORDER BY person_choice.revision DESC LIMIT 1) IS TRUE))) \
         ORDER BY expires_at DESC LIMIT 1 FOR UPDATE",
    )
    .bind(platform)
    .bind(target_kind)
    .bind(lane)
    .bind(task_template)
    .bind(dispatch_lane)
    .bind(required_authorization_ref)
    .bind(i32::try_from(scope.len()).unwrap_or(i32::MAX))
    .bind(estimated_work_units)
    .bind(CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE)
    .bind(purpose)
    .bind(requested_by)
    .bind(target_ref)
    .bind(frozen_rule_revision_ref)
    .fetch_optional(&mut **transaction)
    .await?;

    // 目标数量上限不再判定（Mog 2026-09-08 决定）。
    //
    // 授权的价值在于「谁批的、批了什么范围、到哪天为止、可以随时撤销」，这几样都留着。
    // 数量上限则是另一回事：它挡住的不是越权，而是「同一类观察多了一个对象」——而
    // 一份授权本就覆盖一类目标，多观察一个同类对象并没有越过人当初批准的范围。
    //
    // 它在真实运行里也只制造了阻塞：线上 8 次 `authorization_target_limit_reached`
    // 全部来自关键词巡查那份 `max_targets=1` 的 canary 遗留授权，而创作者两条通道
    // （`max_targets` 分别是 5 和无限）三个月来从未因它被拒过一次。
    //
    // `max_targets` 列与 `TargetLimitReached` 变体都保留：线上有 8 行历史决定的
    // reason_code 是它，删掉这个概念会让那 8 行无法解释。
    let (authorization_ref, authorization_failure) = if let Some((
        authorization_ref,
        _max_targets,
    )) = authorization
    {
        (Some(authorization_ref), None)
    } else {
        let status: (bool, bool, bool, bool) = sqlx::query_as(
                "SELECT \
                 EXISTS (SELECT 1 FROM collection_acquisition_authorization \
                         WHERE platform=$1 AND target_kind=$2 AND lane=$3 \
                           AND revoked_at IS NULL AND expires_at>scope_001_now() \
                           AND ($4::uuid IS NULL OR authorization_ref=$4)), \
                 EXISTS (SELECT 1 FROM collection_acquisition_authorization \
                         WHERE platform=$1 AND target_kind=$2 AND lane=$3 \
                           AND revoked_at IS NULL AND expires_at>scope_001_now() \
                           AND $5=ANY(allowed_task_templates) AND $6=ANY(allowed_dispatch_lanes) \
                           AND ($4::uuid IS NULL OR authorization_ref=$4) \
                           AND ($7::integer=0 OR max_works_per_target IS NULL OR max_works_per_target >= $7)), \
                 EXISTS (SELECT 1 FROM collection_acquisition_authorization \
                         WHERE platform=$1 AND target_kind=$2 AND lane=$3 \
                           AND revoked_at IS NULL AND expires_at>scope_001_now() \
                           AND $5=ANY(allowed_task_templates) AND $6=ANY(allowed_dispatch_lanes) \
                           AND ($4::uuid IS NULL OR authorization_ref=$4) \
                           AND ($7::integer=0 OR max_works_per_target IS NULL OR max_works_per_target >= $7) \
                           AND max_work_units >= $8), \
                 EXISTS (SELECT 1 FROM collection_acquisition_authorization \
                         WHERE platform=$1 AND target_kind=$2 AND lane=$3 \
                           AND ($4::uuid IS NULL OR authorization_ref=$4))",
            )
            .bind(platform)
            .bind(target_kind)
            .bind(lane)
            .bind(required_authorization_ref)
            .bind(task_template)
            .bind(dispatch_lane)
            .bind(i32::try_from(scope.len()).unwrap_or(i32::MAX))
            .bind(estimated_work_units)
            .fetch_one(&mut **transaction)
            .await?;
        let failure = if status.0 && !status.1 {
            AuthorizationBoundaryFailure::ScopeMismatch
        } else if status.1 && !status.2 {
            AuthorizationBoundaryFailure::WorkUnitLimitReached
        } else if status.3 {
            AuthorizationBoundaryFailure::ExpiredOrRevoked
        } else {
            AuthorizationBoundaryFailure::Missing
        };
        (None, Some(failure))
    };

    // 巡检面的工单一律冻结目标当前的活跃规则版本，**不分是人点的还是调度发的**。
    //
    // 此前只有 `agent` 发的才绑规则，人点「观察一次」发出的工单规则版本为空。采样口径
    // （排序、下拉次数、取前 N、发布时间窗）住在规则版本上，规则版本为空就等于口径整个
    // 丢失，插件只好按自己的默认走。2026-09-08 实测：同一个「考研自习」目标，定时巡检
    // 下发了 `ranking=most_liked`，人点那次下发的只有一个光秃秃的 `query`——于是「综合
    // 排序」和「最多点赞」两条规则手点出来的结果一模一样。**人点一次要的是「照这条规则
    // 现在跑一遍」，不是「按插件默认跑一遍」。**
    //
    // 绑上规则不会让人点的工单被规则闸门拦住：`reject_if_rule_changed` 里那几条
    // （规则变更、规则缺失、巡检暂停）都只对 `agent` 生效——自动巡检停了，人仍然可以手动
    // 观察一次，这正是这个按钮存在的意义。
    //
    // **调度必须说清是哪一条规则到期了。** 一个关键词可以同时盯综合榜和点赞榜，两条规则
    // 各有各的口径与周期（`0076`）。从目标行上读「当前规则」只在一个目标一条规则的年代
    // 成立：现在点赞榜那一轮到期时，冻进工单的可能是综合榜的口径，插件于是按错误的排序、
    // 错误的取样上限去采——而回执、覆盖度、材料全都自洽，没有任何一处看得出来。
    let monitor_rule_revision_ref = match (lane, frozen_rule_revision_ref) {
        (_, Some(revision_ref)) => Some(revision_ref),
        // 人工「观察一次」没有指定规则。它仍然必须绑一条——取样口径（排序、下拉次数、
        // 取前 N）住在规则上，不绑就等于让插件按自己的默认跑。
        //
        // 一个目标有几条规则时按哪一条跑，**是个还没做的产品决定**；这里取最早建的那条，
        // 与暂停／恢复挑规则的方式一致，至少两处说法相同。单规则目标（博主永远如此）
        // 行为与从前完全一样。
        ("patrol", None) => sqlx::query_scalar(
            "SELECT rule.active_revision_ref FROM collection_monitor_rule rule \
                 WHERE rule.target_ref=$1 AND rule.retired_at IS NULL \
                 ORDER BY rule.created_at,rule.rule_ref LIMIT 1",
        )
        .bind(target_ref)
        .fetch_optional(&mut **transaction)
        .await?
        .flatten(),
        _ => None,
    };

    // Merge is permitted only under the exact live grant selected for this Request. An
    // unscoped/expired/insufficient grant can never borrow another Request's authorization.
    let merge_work_order_ref = if let Some(authorization_ref) = authorization_ref {
        find_merge_work_order_in_transaction(
            transaction,
            target_ref,
            lane,
            dispatch_lane,
            authorization_ref,
            monitor_rule_revision_ref,
            purpose,
            progressive_archive,
            estimated_work_units,
            scope,
        )
        .await?
    } else {
        None
    };

    Ok(GatheredFacts {
        admission: AdmissionFacts {
            authorization_ref: authorization_ref.map(|value| value.to_string()),
            authorization_failure,
            mergeable_work_order_exists: merge_work_order_ref.is_some(),
            // No archive exists yet, so no need can already be satisfied. This becomes a real
            // query once archiving produces results.
            need_already_satisfied: false,
            // The Work Order is queued without selecting a station.  Claim is
            // the atomic point that tests live account/station/risk/quota facts.
            capacity: Capacity::Queueable,
            stop_conditions_expressible: true,
        },
        merge_work_order_ref,
        monitor_rule_revision_ref,
        dispatch_lane,
        task_template,
        estimated_work_units,
    })
}

fn normalized_material_scope(
    material_targets: &[MaterialDeepeningTarget],
) -> Vec<MaterialDeepeningTarget> {
    let mut normalized = material_targets.to_vec();
    normalized.sort_by_key(|target| target.content_public_ref);
    normalized
}

/// A Request can join a Work Order only while it is still queued and has never had a Lease.
/// Target is already locked by the caller, which serializes this comparison with the first
/// claim. Exact purpose equality is the V1 compatibility rule until freshness, retention, and
/// risk constraints are represented as separate structured fields.
async fn find_merge_work_order_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    lane: &str,
    dispatch_lane: &str,
    authorization_ref: Uuid,
    monitor_rule_revision_ref: Option<Uuid>,
    purpose: &str,
    progressive_archive: bool,
    estimated_work_units: i32,
    requested_scope: DeepeningScope<'_>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let candidates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT work_order.work_order_ref \
         FROM collection_work_order work_order \
         JOIN collection_admission_decision decision \
           ON decision.decision_ref=work_order.decision_ref \
         WHERE work_order.target_ref=$1 AND work_order.lane=$2 \
           AND work_order.dispatch_lane=$3 \
           AND decision.authorization_ref=$4 \
           AND work_order.monitor_rule_revision_ref IS NOT DISTINCT FROM $5 \
           AND work_order.estimated_work_units=$8 \
           AND work_order.queue_state='queued' \
           AND (work_order.stop_conditions ? 'progressiveArchive')=$7 \
           AND EXISTS (SELECT 1 FROM collection_work_order_domain_usage usage \
                       WHERE usage.work_order_ref=work_order.work_order_ref) \
           AND NOT EXISTS (SELECT 1 FROM collection_work_order_lease lease \
                           WHERE lease.work_order_ref=work_order.work_order_ref) \
           AND NOT EXISTS (SELECT 1 \
                           FROM collection_work_order_domain_usage usage \
                           JOIN observation_domain domain USING(domain_ref) \
                           WHERE usage.work_order_ref=work_order.work_order_ref \
                             AND domain.status <> 'active') \
           AND NOT EXISTS (SELECT 1 \
                           FROM collection_work_order_domain_usage usage \
                           JOIN collection_acquisition_request existing_request \
                             USING(request_ref) \
                           WHERE usage.work_order_ref=work_order.work_order_ref \
                             AND existing_request.purpose IS DISTINCT FROM $6) \
         ORDER BY work_order.created_at,work_order.work_order_ref",
    )
    .bind(target_ref)
    .bind(lane)
    .bind(dispatch_lane)
    .bind(authorization_ref)
    .bind(monitor_rule_revision_ref)
    .bind(purpose)
    .bind(progressive_archive)
    .bind(estimated_work_units)
    .fetch_all(&mut **transaction)
    .await?;

    let requested_material = normalized_material_scope(requested_scope.material);
    for work_order_ref in candidates {
        let material_rows: Vec<(Uuid, i32, i32, bool, bool, bool)> = sqlx::query_as(
            "SELECT content_public_ref,comment_limit,reply_expand_limit, \
                    acquire_media,allow_ocr,allow_asr \
             FROM collection_work_order_material_target \
             WHERE work_order_ref=$1 ORDER BY ordinal",
        )
        .bind(work_order_ref)
        .fetch_all(&mut **transaction)
        .await?;
        let material_scope = material_rows
            .into_iter()
            .map(
                |(
                    content_public_ref,
                    comment_limit,
                    reply_expand_limit,
                    acquire_media,
                    allow_ocr,
                    allow_asr,
                )| MaterialDeepeningTarget {
                    content_public_ref,
                    comment_limit,
                    reply_expand_limit,
                    acquire_media,
                    allow_ocr,
                    allow_asr,
                },
            )
            .collect::<Vec<_>>();
        if normalized_material_scope(&material_scope) != requested_material {
            continue;
        }

        return Ok(Some(work_order_ref));
    }
    Ok(None)
}

/// 只读地问一次第 5 问。不写任何东西，也不产生任何决定。
///
/// 执行工位页用它回答「系统现在有没有能力接活」。**页面与准入必须读同一个
/// `establish_capacity`**：两处各写一份判据，正是旧项目「页面显示已达上限但仍在派单」
/// 的成因，配额那段 SQL 已经因为同一个理由只留了一份。
///
/// 事务开了又回滚，不是浪费：`establish_capacity` 的签名要求事务内的一致快照，四个分项
/// 必须读同一个瞬间——否则页面可能显示「有在岗工位」的同时显示「因为没有工位而接不了活」。
pub async fn read_capacity(
    database: &Database,
    platform: &str,
    target_kind: &str,
    lane: &str,
) -> Result<Capacity, sqlx::Error> {
    let mut transaction = database.pool().begin().await?;
    let capacity = establish_capacity(
        &mut transaction,
        platform,
        target_kind,
        lane,
        None,
        DeepeningScope::EMPTY,
    )
    .await?;
    transaction.rollback().await?;
    Ok(capacity.capacity)
}

/// Answer question 5 against real rows: staffed station, capabilities, budget, risk pause.
///
/// Asked in that order on purpose. A missing station makes the capability question moot, and
/// reporting "quota exhausted" when nothing is even installed would send the reader to the
/// wrong place.
async fn establish_capacity(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    platform: &str,
    target_kind: &str,
    lane: &str,
    target_ref: Option<Uuid>,
    scope: DeepeningScope<'_>,
) -> Result<CapacitySelection, sqlx::Error> {
    let required = required_capabilities_for(
        target_kind,
        lane,
        !scope.is_empty(),
        scope.wants_comments(),
        scope.wants_replies(),
        scope.wants_media(),
    );
    evaluate_capacity_in(
        transaction,
        platform,
        target_kind,
        lane,
        &required,
        target_ref,
    )
    .await
}

/// Transitional compatibility for callers that still ask for immediate leasing.
/// The durable instruction is already queued at this point; this helper makes a
/// separate, explicit claim decision before the old lease materialisation API is
/// called. Normal manual and scheduled flows intentionally do not use it.
async fn assign_current_capacity_to_queued_work_order(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    work_order_ref: Uuid,
    target_ref: Uuid,
    lane: &str,
    material_targets: &[MaterialDeepeningTarget],
) -> Result<(), LeaseError> {
    let (platform, target_kind): (String, String) = sqlx::query_as(
        "SELECT platform,target_kind FROM collection_observation_target WHERE target_ref=$1",
    )
    .bind(target_ref)
    .fetch_one(&mut **transaction)
    .await?;
    let selection = establish_capacity(
        transaction,
        &platform,
        &target_kind,
        lane,
        Some(target_ref),
        DeepeningScope {
            material: material_targets,
            direct: false,
        },
    )
    .await?;
    let (Some(station_ref), Some(installation_ref)) =
        (selection.station_ref, selection.installation_ref)
    else {
        return Err(LeaseError::ControlBlocked {
            reason_code: selection.capacity.reason_code().to_owned(),
        });
    };
    let changed = sqlx::query(
        "UPDATE collection_work_order SET station_ref=$2,installation_ref=$3,account_ref=$4, \
             eligibility_ref=$5,queue_state='leased' \
         WHERE work_order_ref=$1 AND queue_state='queued'",
    )
    .bind(work_order_ref)
    .bind(station_ref)
    .bind(installation_ref)
    .bind(selection.account_ref)
    .bind(selection.eligibility_ref)
    .execute(&mut **transaction)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(LeaseError::AlreadyLeased);
    }
    Ok(())
}

async fn max_works_for(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    authorization_ref: Option<Uuid>,
) -> Result<i32, sqlx::Error> {
    let Some(authorization_ref) = authorization_ref else {
        return Ok(DEFAULT_MAX_WORKS);
    };
    let bound: Option<i32> = sqlx::query_scalar(
        "SELECT max_works_per_target FROM collection_acquisition_authorization \
         WHERE authorization_ref = $1",
    )
    .bind(authorization_ref)
    .fetch_optional(&mut **transaction)
    .await?
    .flatten();
    Ok(bound.unwrap_or(DEFAULT_MAX_WORKS))
}

/// The deep-archive ceiling from the product rules (§3.1): an upper bound, never a target.
const DEFAULT_MAX_WORKS: i32 = 200;

/// Authorizations name stable execution scope. `purpose` stays on the request
/// and grant for audit; it is not a fragile exact-match switch for scheduling.
fn authorization_task_templates(target_kind: &str, lane: &str) -> Vec<&'static str> {
    match (target_kind, lane) {
        ("creator", "patrol") => vec!["creator_patrol"],
        ("keyword", "patrol") => vec!["keyword_patrol"],
        ("creator", "deep_archive") => vec!["creator_archive", "material_deepening"],
        _ => vec!["keyword_archive", "material_deepening"],
    }
}

fn authorization_dispatch_lanes(lane: &str) -> Vec<&'static str> {
    match lane {
        "patrol" => vec!["immediate", "scheduled"],
        _ => vec!["immediate", "batch"],
    }
}

fn dispatch_lane_for(lane: &str, requested_by: &str) -> &'static str {
    match (lane, requested_by) {
        ("patrol", "agent") => "scheduled",
        ("deep_archive", "agent") => "batch",
        _ => "immediate",
    }
}

fn task_template_for(target_kind: &str, lane: &str, has_material_targets: bool) -> &'static str {
    if has_material_targets {
        return "material_deepening";
    }
    match (target_kind, lane) {
        ("creator", "patrol") => "creator_patrol",
        ("keyword", "patrol") => "keyword_patrol",
        ("creator", "deep_archive") => "creator_archive",
        _ => "keyword_archive",
    }
}

fn estimated_work_units_for(task_template: &str, material_count: usize) -> i32 {
    match task_template {
        // Profile identity + one bounded profile-discovery scan. It is not an
        // implicit historic archive.
        "creator_patrol" => 2,
        "material_deepening" => i32::try_from(material_count).unwrap_or(i32::MAX).max(1),
        _ => 1,
    }
}

fn reason_code(outcome: &AdmissionOutcome, facts: &AdmissionFacts) -> &'static str {
    match outcome {
        AdmissionOutcome::Admitted { .. } => "within_authorization",
        AdmissionOutcome::Reuse { .. } => "need_already_satisfied",
        AdmissionOutcome::Merge { .. } => "in_flight_work_covers_it",
        AdmissionOutcome::Defer { .. } => facts.capacity.reason_code(),
        AdmissionOutcome::Refuse { .. } => facts
            .authorization_failure
            .map(AuthorizationBoundaryFailure::as_str)
            .unwrap_or("authorization_missing"),
        AdmissionOutcome::DecisionRequired { .. } => "question_unanswerable",
    }
}

fn reason_text(outcome: &AdmissionOutcome) -> String {
    match outcome {
        AdmissionOutcome::Admitted { .. } => "在有效授权范围内".to_owned(),
        AdmissionOutcome::Reuse { reason }
        | AdmissionOutcome::Merge { reason }
        | AdmissionOutcome::Defer { reason }
        | AdmissionOutcome::Refuse { reason }
        | AdmissionOutcome::DecisionRequired { reason, .. } => reason.clone(),
    }
}

/// Write the bounded instruction and, for a creator root archive, move the target into archiving.
///
/// A material-scoped follow-up may run before a root archive; its Work Order must not
/// claim that the creator baseline has started.
async fn write_work_order(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    decision_ref: Uuid,
    request_ref: Uuid,
    target_ref: Uuid,
    lane: &str,
    authorization_ref: Option<Uuid>,
    monitor_rule_revision_ref: Option<Uuid>,
    requested_by: &str,
    dispatch_lane: &str,
    task_template: &str,
    estimated_work_units: i32,
    purpose: &str,
    scope: DeepeningScope<'_>,
) -> Result<Uuid, sqlx::Error> {
    let work_order_ref = Uuid::new_v4();
    let max_works = max_works_for(transaction, authorization_ref).await?;
    // Cross-Request coalescing belongs to `find_merge_work_order_in_transaction` under the Target
    // lock. Include this Request identity so a later Request may create a fresh Work Order after
    // the earlier one has been claimed; the active unique index remains a per-Request safeguard.
    let dedupe_key = format!(
        "{dispatch_lane}:{target_ref}:{task_template}:{}:{}:{}:{}:{}",
        monitor_rule_revision_ref.unwrap_or(Uuid::nil()),
        scope_dedupe_fragment(scope),
        authorization_ref.unwrap_or(Uuid::nil()),
        Sha256::digest(purpose.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        request_ref,
    );
    let dispatch_group_key = (dispatch_lane == "batch").then(|| format!("target:{target_ref}"));
    // 建单这一刻就是**冻结执行输入**的时刻。台账上的失败预算按需求范围跨工单累计，而它的
    // 判据是「这些失败试的是不是同一份输入」——那句话只有冻过输入的工单证明得了（`0097`）。
    // 本表建立之前的工单这一列如实为空：不补造历史，它们的失败只记进
    // `prior_failures_unverified`，不进预算、也不构成对一篇作品的封禁。
    sqlx::query(
        "INSERT INTO collection_work_order \
             (work_order_ref, decision_ref, target_ref, lane, max_works, station_ref, \
             installation_ref,account_ref,eligibility_ref,monitor_rule_revision_ref,stop_conditions, \
             dispatch_lane,queue_state,scheduled_for,dedupe_key,estimated_work_units, \
             dispatch_group_key,retry_not_before_at,execution_input_frozen_at) \
         VALUES ($1, $2, $3, $4, $5, NULL, NULL,NULL,NULL,$6,$7,$8,'queued', \
                 scope_001_now(),$9,$10,$11,scope_001_now(),scope_001_now())",
    )
    .bind(work_order_ref)
    .bind(decision_ref)
    .bind(target_ref)
    .bind(lane)
    .bind(max_works)
    .bind(monitor_rule_revision_ref)
    .bind(json!({
        "maximumQuota": max_works,
        // A quota's shortfall is not a set of real objects (contract §3.1), so the order
        // states what stops it rather than what it expects to find.
        "stopOn": ["maximum_quota", "surface_ended", "risk_stop", "time_budget"],
    }))
    .bind(dispatch_lane)
    .bind(dedupe_key)
    .bind(estimated_work_units)
    .bind(dispatch_group_key)
    .execute(&mut **transaction)
    .await?;

    // 只有创作者整批建档会推进生命周期。详情补采即使复用 deep_archive lane，也不
    // 代表首页基线已开始；**巡检不改状态**：它是一个已建档目标的常规动作，
    // 每跑一次就改一次状态，会把「这个目标处于什么阶段」变成「它最近被派过一次」。
    //
    // **而关键词连这一步都不做**：`0042` 的 CHECK 禁止关键词进入 `archiving`，理由是
    // 「Keyword observation has a monitor lifecycle, not a creator archive lifecycle」。
    // 这条 UPDATE 原先不分目标类型，于是关键词的建档请求在准入通过之后必然撞上那条
    // CHECK，整个事务回滚——**结果是关键词根本发不出建档工单**，而页面只会显示一句
    // 「上一次动作没有完成」，看不出是被一条数据库不变量挡住的。
    //
    // 关键词「正在建档 / 建过档了」不靠生命周期字段表达，而是从证据里查
    // （`collection_control::keyword_baselines_qualified`），所以这里跳过它是完整的，
    // 不是少做了一步。
    if lane == "deep_archive" && scope.is_empty() {
        let moved = sqlx::query(
            "UPDATE collection_observation_target \
             SET lifecycle_state = 'archiving', lifecycle_changed_at = scope_001_now() \
             WHERE target_ref = $1 AND lifecycle_state='pending_decision' \
               AND target_kind <> 'keyword'",
        )
        .bind(target_ref)
        .execute(&mut **transaction)
        .await?
        .rows_affected();
        if moved == 1 {
            sqlx::query(
                "INSERT INTO collection_observation_target_transition \
                     (transition_ref, target_ref, from_state, to_state, actor, reason_code, reason) \
                 VALUES ($1, $2, 'pending_decision', 'archiving', $3, 'rule_baseline_started', $4)",
            )
            .bind(Uuid::new_v4())
            .bind(target_ref)
            .bind(if requested_by == "agent" {
                "system"
            } else {
                "person"
            })
            .bind(format!("工单 {work_order_ref} 已创建"))
            .execute(&mut **transaction)
            .await?;
        }
    }

    Ok(work_order_ref)
}

/// The active WorkOrder dedupe index protects an exact browser read scope, not
/// every future batch for the same target.  Persisting a digest keeps the key
/// compact while still separating different content/comment/media contracts.
/// Canonical material scope 的去重片段。
fn scope_dedupe_fragment(scope: DeepeningScope<'_>) -> String {
    if scope.is_empty() {
        return "target".to_owned();
    }
    material_scope_dedupe_fragment(scope.material)
}

fn material_scope_dedupe_fragment(material_targets: &[MaterialDeepeningTarget]) -> String {
    if material_targets.is_empty() {
        return "target".to_owned();
    }
    let mut normalized = material_targets.to_vec();
    normalized.sort_by_key(|target| target.content_public_ref);
    let input = normalized
        .iter()
        .map(|target| {
            format!(
                "{}:{}:{}:{}:{}:{}",
                target.content_public_ref,
                target.comment_limit,
                target.reply_expand_limit,
                target.acquire_media,
                target.allow_ocr,
                target.allow_asr
            )
        })
        .collect::<Vec<_>>()
        .join("|");
    Sha256::digest(input.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn write_progressive_marker(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    work_order_ref: Uuid,
    root_work_order_ref: Uuid,
    work_order_limit: i32,
) -> Result<(), sqlx::Error> {
    let marker = json!({
        "version": PROGRESSIVE_ARCHIVE_VERSION,
        "rootWorkOrderRef": root_work_order_ref,
        // Only a root is a long-lived plan.  Bounded child orders retain the
        // lineage marker for audit, but never become independently schedulable.
        "status": if work_order_ref == root_work_order_ref { "active" } else { "continuation" },
        "maxDirectoryWorks": PROGRESSIVE_ARCHIVE_DIRECTORY_LIMIT,
        "batchSize": PROGRESSIVE_ARCHIVE_BATCH_SIZE,
        "commentLimit": 30,
        "replyExpandLimit": 2,
        "acquireMedia": true,
        "allowOcr": true,
        "allowAsr": true,
    });
    sqlx::query(
        "UPDATE collection_work_order \
         SET max_works=$2, \
             stop_conditions=jsonb_set( \
               jsonb_set(stop_conditions,'{maximumQuota}',to_jsonb($2::integer),true), \
               '{progressiveArchive}',$3::jsonb,true) \
         WHERE work_order_ref=$1",
    )
    .bind(work_order_ref)
    .bind(work_order_limit)
    .bind(marker)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

enum ProgressiveAuthorization {
    Qualified(Uuid),
    TooSmall(i32),
    Missing,
}

/// 渐进建档要用的那份授权。
///
/// **不按目的文本逐字比对。** 此前这里有 `AND purpose=$3`，而同一条链上另一头的
/// `gather_facts` 从来不看目的（它的形参就叫 `_purpose`），判的是 lane、任务模板、派发通道
/// 和额度。两处判据不一致的后果是：签了一份授权、额度也够，渐进建档却说「没有匹配的
/// 授权」——差别只是请求里写的目的文本与授权上那一串不一字不差。2026-09-04 为此卡了一天。
///
/// 目的**不是授权的身份**：领域规则明写「观察目的只说明为什么观察和授权范围，不进入
/// Source Object、Evidence 或 Observation 的身份」。授权真正管的是 lane、平台、目标类型、
/// 额度与撤销——这些照旧全查。删掉这条特殊规则，不是放松授权，是把两处判据对齐到同一套。
async fn progressive_authorization_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    platform: &str,
    target_kind: &str,
) -> Result<ProgressiveAuthorization, sqlx::Error> {
    let qualified: Option<Uuid> = sqlx::query_scalar(
        "SELECT authorization_ref FROM collection_acquisition_authorization \
         WHERE platform=$1 AND target_kind=$2 AND lane='deep_archive' \
           AND revoked_at IS NULL AND expires_at>scope_001_now() \
           AND (max_works_per_target IS NULL OR max_works_per_target >= $3) \
         ORDER BY expires_at DESC,authorization_ref LIMIT 1 FOR UPDATE",
    )
    .bind(platform)
    .bind(target_kind)
    .bind(PROGRESSIVE_ARCHIVE_DIRECTORY_LIMIT)
    .fetch_optional(&mut **transaction)
    .await?;
    if let Some(authorization_ref) = qualified {
        return Ok(ProgressiveAuthorization::Qualified(authorization_ref));
    }
    // 「额度不够」与「一份都没有」要分开说：前者是「把授权改大」，后者是「先去签一份」。
    let smaller_bound: Option<i32> = sqlx::query_scalar(
        "SELECT max(max_works_per_target) FROM collection_acquisition_authorization \
         WHERE platform=$1 AND target_kind=$2 AND lane='deep_archive' \
           AND revoked_at IS NULL AND expires_at>scope_001_now()",
    )
    .bind(platform)
    .bind(target_kind)
    .fetch_one(&mut **transaction)
    .await?;
    Ok(smaller_bound.map_or(
        ProgressiveAuthorization::Missing,
        ProgressiveAuthorization::TooSmall,
    ))
}

async fn canonical_progressive_root_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
) -> Result<Option<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT work_order.work_order_ref,request.purpose \
         FROM collection_work_order work_order \
         JOIN collection_admission_decision decision USING(decision_ref) \
         JOIN collection_acquisition_request request USING(request_ref) \
         WHERE work_order.target_ref=$1 AND work_order.lane='deep_archive' \
           AND work_order.stop_conditions #>> '{progressiveArchive,version}'=$2 \
           AND work_order.stop_conditions #>> '{progressiveArchive,rootWorkOrderRef}'=work_order.work_order_ref::text \
           AND COALESCE(work_order.stop_conditions #>> '{progressiveArchive,status}','active')='active' \
         ORDER BY work_order.created_at DESC,work_order.work_order_ref DESC \
         LIMIT 1 FOR UPDATE OF work_order",
    )
    .bind(target_ref)
    .bind(PROGRESSIVE_ARCHIVE_VERSION.to_string())
    .fetch_optional(&mut **transaction)
    .await
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProgressiveRootDirectoryState {
    Ready,
    InProgress,
    RebuildRequired,
}

/// A root is a usable directory only when its own accepted discovery Package says that the
/// producer reached the page end, or that it actually acquired the contract's 200 entries.
/// A partial package with a 200 limit is evidence, but it is not a directory baseline.
async fn progressive_root_directory_state_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    root_work_order_ref: Uuid,
) -> Result<ProgressiveRootDirectoryState, sqlx::Error> {
    let (directory_ready, work_in_progress): (bool, bool) = sqlx::query_as(
        concat!(
            "SELECT \
           EXISTS ( \
             SELECT 1 FROM collection_work_order root_order \
             JOIN collection_work_order_lease lease USING(work_order_ref) \
             JOIN collection_work_order_lease_task lease_task USING(lease_ref) \
             JOIN linggan_runtime_task task ON task.task_id=lease_task.task_id \
             JOIN linggan_runtime_capture_package package ON package.task_id=lease_task.task_id \
             JOIN linggan_runtime_submission_receipt receipt ON receipt.package_ref=package.package_ref \
             CROSS JOIN LATERAL jsonb_array_elements( \
               CASE WHEN jsonb_typeof(package.coverage->'layers')='array' \
                    THEN package.coverage->'layers' ELSE '[]'::jsonb END) layer \
             WHERE root_order.work_order_ref=$1 \
               AND package.package_kind='profile_discovery' \
               AND receipt.execution_effect='COMPLETED_LIVE_STEP' \
               AND receipt.material_admission='ACCEPTED' \
               AND ",
            directory_proven_sql!(),
            ") AS directory_ready, \
           EXISTS ( \
             SELECT 1 FROM collection_work_order work_order \
             LEFT JOIN collection_work_order_lease lease USING(work_order_ref) \
             WHERE (work_order.work_order_ref=$1 \
                    OR work_order.stop_conditions #>> '{progressiveArchive,rootWorkOrderRef}'=$1::text) \
               AND (work_order.queue_state='queued' \
                    OR (lease.released_at IS NULL AND lease.expires_at>scope_001_now()))) AS work_in_progress",
        ),
    )
    .bind(root_work_order_ref)
    .fetch_one(&mut **transaction)
    .await?;
    Ok(if directory_ready {
        ProgressiveRootDirectoryState::Ready
    } else if work_in_progress {
        ProgressiveRootDirectoryState::InProgress
    } else {
        ProgressiveRootDirectoryState::RebuildRequired
    })
}

enum ProgressiveAdvance {
    Outcome(RequestLeaseOutcome),
    Skipped(&'static str),
    Completed,
}

async fn complete_progressive_root_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    root_work_order_ref: Uuid,
) -> Result<(), sqlx::Error> {
    // Closing is deliberately stored on the root plan rather than inferred from
    // `queue_state`: the root's directory lease completes before its bounded
    // detail children do.  A completed plan must never absorb later patrol facts.
    sqlx::query(
        "UPDATE collection_work_order \
         SET stop_conditions=jsonb_set( \
               jsonb_set(stop_conditions,'{progressiveArchive,status}','\"completed\"'::jsonb,true), \
               '{progressiveArchive,completedAt}',to_jsonb(scope_001_now()),true) \
         WHERE work_order_ref=$1",
    )
    .bind(root_work_order_ref)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

/// 渐进式建档的**规范目录**：根工单自己接纳的那一份 discovery Package 里的成员清单。
///
/// 候选查询和「还欠多少篇详情」的计数必须看同一份清单。各写一份的后果不是重复，而是判据
/// 分叉：改动只落在其中一处时，空候选集的解释就会撒谎——把「还欠着、只是现在排不进去」
/// 说成「已经齐了」，而收口一份没齐的基线是不可逆的（收口后的根不再被自动续跑）。
const CANONICAL_DIRECTORY_CTE: &str = "WITH canonical_directory_package AS ( \
     SELECT package.package_ref,package.accepted_at \
     FROM collection_work_order root_order \
     JOIN collection_work_order_lease lease USING(work_order_ref) \
     JOIN collection_work_order_lease_task lease_task USING(lease_ref) \
     JOIN linggan_runtime_task task ON task.task_id=lease_task.task_id \
     JOIN linggan_runtime_capture_package package ON package.task_id=task.task_id \
     JOIN linggan_runtime_submission_receipt receipt USING(package_ref) \
     WHERE root_order.target_ref=$1 AND root_order.work_order_ref=$2 \
       AND package.package_kind='profile_discovery' \
       AND receipt.execution_effect='COMPLETED_LIVE_STEP' \
       AND receipt.material_admission='ACCEPTED' \
     ORDER BY package.accepted_at DESC,package.package_ref DESC LIMIT 1 \
 ), canonical_directory AS ( \
     SELECT finding.content_public_ref,directory.accepted_at AS first_seen \
     FROM canonical_directory_package directory \
     JOIN linggan_material_discovery_finding finding USING(package_ref) \
     JOIN linggan_runtime_record_disposition disposition \
       ON disposition.package_ref=finding.package_ref \
      AND disposition.record_ordinal=finding.record_ordinal \
     WHERE finding.discovery_kind='profile_discovery' \
       AND disposition.disposition='accepted_for_library_discovery' \
 ), current_directory AS ( \
     -- A progressive archive is a bounded historical scope. Patrol
     -- discoveries remain visible in the current directory, but only
     -- a separately authorized material-scope task may deepen them.
     -- `content_external_id` 是为了让候选能问出执行输入那一句（与派发时的解析同一句）。
     SELECT directory.content_public_ref,directory.first_seen, \
            content.content_external_id \
     FROM canonical_directory directory \
     JOIN linggan_material_content content ON content.public_ref=directory.content_public_ref \
 ) ";

/// 「这一篇还没有详情」。候选与缺口计数共用同一条判据——两处一旦分叉，空候选集的解释就会错。
///
/// 判据本身住在 `qualified_detail.rs`：**合格详情材料**（材料本体 + 已接纳来源 + 未被隔离），
/// 与观察目标列表、抽屉、关键词补齐四处读到的是同一句话。
const MISSING_DETAIL_PREDICATE: &str = concat!(
    qualified_detail_missing_sql!("current_directory.content_public_ref"),
    " AND NOT EXISTS (SELECT 1 FROM collection_material_retirement retired
                       WHERE retired.target_ref=$1
                         AND retired.content_public_ref=current_directory.content_public_ref)"
);

/// 目录里**可以排进下一批**的成员：还欠详情、此刻解析得出执行地址、没有在途工单、
/// 没有被判定读不出来，且预算还允许。
///
/// 后两条与关键词那一侧（`keyword_archive_detail.rs` 的入口判据）同源：一家「要不要为它
/// 再开一张工单」的问题，两个面必须给同一个答案。少了它们，渐进建档会为解析不出地址的成员
/// 每轮新建一张注定被停的工单——占一张工单、一次调度，一次页面都不打开。
const MISSING_DETAIL_CANDIDATE_SQL: &str = "SELECT current_directory.content_public_ref FROM current_directory \
     WHERE /*missing_detail*/ \
       AND /*executable*/ \
       AND NOT /*already_stopped*/ \
       AND NOT EXISTS ( \
         SELECT 1 FROM collection_work_order scoped_order \
         JOIN collection_work_order_material_target scope USING(work_order_ref) \
         LEFT JOIN collection_work_order_lease scoped_lease USING(work_order_ref) \
         WHERE scoped_order.target_ref=$1 \
           AND scope.content_public_ref=current_directory.content_public_ref \
           AND (scoped_order.queue_state='queued' \
                OR (scoped_lease.released_at IS NULL \
                    AND scoped_lease.expires_at>scope_001_now()))) \
       AND NOT EXISTS ( \
         SELECT 1 FROM collection_work_order unavailable_order \
         JOIN collection_work_order_material_target unavailable_scope \
           ON unavailable_scope.work_order_ref=unavailable_order.work_order_ref \
         JOIN linggan_material_content unavailable_content \
           ON unavailable_content.public_ref=unavailable_scope.content_public_ref \
         JOIN collection_work_order_lease unavailable_lease \
           ON unavailable_lease.work_order_ref=unavailable_order.work_order_ref \
         JOIN collection_work_order_lease_task unavailable_task \
           ON unavailable_task.lease_ref=unavailable_lease.lease_ref \
         JOIN linggan_runtime_task unavailable_runtime \
           ON unavailable_runtime.task_id=unavailable_task.task_id \
         WHERE unavailable_order.target_ref=$1 \
           AND unavailable_content.public_ref=current_directory.content_public_ref \
           -- Keep the per-work stop for explicit absence or exhausted retries.
           -- A rejected signed URL is checked against the current input.
           AND unavailable_task.execution_state IN ('unavailable','blocked') \
           AND unavailable_runtime.task_spec #>> '{capabilitiesRequested,0}'='content_detail' \
           AND unavailable_runtime.task_spec #>> '{target,contentExternalId}'=unavailable_content.content_external_id \
           AND NOT EXISTS (SELECT 1 FROM collection_work_order_lease_task_dispatch_failure failure \
                           WHERE failure.task_id=unavailable_task.task_id \
                             AND failure.failure_code='detail_page_url_invalid' \
                             AND failure.failure_disposition='blocked')) \
       -- 台账上的页面失败预算：用尽（停止）或还在退避里（等一下）都不再自动排新工作。
       -- 上面那条按**本目标内某一张工单的成员状态**排除，管不住「另一张工单正在退避」：
       -- 预算记在需求范围的当前资格行上，跨工单累计，所以判据也必须是跨工单的那一条。
       AND NOT /*budget_blocked*/ \
     ORDER BY current_directory.first_seen,current_directory.content_public_ref \
     LIMIT $3";

/// 目录里还欠着多少篇详情。候选为空时，它是唯一还能把「已经齐了」和「排不进去」分开的事实。
const MISSING_DETAIL_COUNT_SQL: &str = "SELECT count(*)::bigint FROM current_directory \
     WHERE /*missing_detail*/";

async fn missing_detail_count_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    root_work_order_ref: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(
        format!("{CANONICAL_DIRECTORY_CTE}{MISSING_DETAIL_COUNT_SQL}")
            .replace("/*missing_detail*/", MISSING_DETAIL_PREDICATE),
    ))
    .bind(target_ref)
    .bind(root_work_order_ref)
    .fetch_one(&mut **transaction)
    .await
}

async fn advance_progressive_archive_in_transaction(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    target_ref: Uuid,
    root_work_order_ref: Uuid,
    authorization_ref: Uuid,
    explicit_domain_ref: Option<Uuid>,
    purpose: &str,
    requested_by: &str,
    _monitoring_enabled: bool,
    valid_for_minutes: i32,
    issue_lease: bool,
) -> Result<ProgressiveAdvance, RequestLeaseError> {
    // The accepted directory is projected into canonical material before it can be deepened.
    // All domains therefore share the same material scope and detail qualification rules.
    let content_refs: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(
        format!("{CANONICAL_DIRECTORY_CTE}{MISSING_DETAIL_CANDIDATE_SQL}")
            .replace("/*missing_detail*/", MISSING_DETAIL_PREDICATE)
            .replace(
                "/*executable*/",
                &crate::execution_input_eligibility::has_executable_locator_predicate(
                    "current_directory.content_external_id",
                ),
            )
            .replace(
                "/*already_stopped*/",
                &crate::execution_input_eligibility::unchanged_input_block_predicate(
                    "$1",
                    "own_domain",
                    "material_content",
                    "current_directory.content_public_ref",
                    "current_directory.content_external_id",
                ),
            )
            .replace(
                "/*budget_blocked*/",
                &crate::execution_input_eligibility::budget_blocks_new_work_predicate(
                    "$1",
                    "own_domain",
                    "material_content",
                    "current_directory.content_public_ref",
                ),
            ),
    ))
    .bind(target_ref)
    .bind(root_work_order_ref)
    .bind(PROGRESSIVE_ARCHIVE_BATCH_SIZE)
    .fetch_all(&mut **transaction)
    .await
    .map_err(AcquisitionChainError::from)?;

    if content_refs.is_empty() {
        // Distinguish an active detail batch from a true complete directory. A blocked or
        // budget-exhausted detail remains a gap and must not close the progressive root.
        let in_flight: bool = sqlx::query_scalar(
            "SELECT EXISTS ( \
                 SELECT 1 FROM collection_work_order work_order \
                 JOIN collection_work_order_material_target scope USING(work_order_ref) \
                 LEFT JOIN collection_work_order_lease lease USING (work_order_ref) \
                 WHERE work_order.target_ref=$1 \
                   AND (work_order.queue_state='queued' \
                        OR (lease.released_at IS NULL \
                            AND lease.expires_at>scope_001_now())))",
        )
        .bind(target_ref)
        .fetch_one(&mut **transaction)
        .await
        .map_err(AcquisitionChainError::from)?;
        if in_flight {
            return Ok(ProgressiveAdvance::Skipped("detail_batch_in_flight"));
        }
        let missing =
            missing_detail_count_in_transaction(transaction, target_ref, root_work_order_ref)
                .await
                .map_err(AcquisitionChainError::from)?;
        if missing > 0 {
            return Ok(ProgressiveAdvance::Skipped("detail_gap_not_schedulable"));
        }
        complete_progressive_root_in_transaction(transaction, root_work_order_ref)
            .await
            .map_err(AcquisitionChainError::from)?;
        return Ok(ProgressiveAdvance::Completed);
    }

    let material_targets = content_refs
        .iter()
        .map(|content_public_ref| MaterialDeepeningTarget {
            content_public_ref: *content_public_ref,
            comment_limit: DETAIL_WINDOW_COMMENT_LIMIT,
            reply_expand_limit: DETAIL_WINDOW_REPLY_EXPAND_LIMIT,
            acquire_media: true,
            allow_ocr: true,
            allow_asr: true,
        })
        .collect::<Vec<_>>();
    let request = request_and_admit_in_transaction_with_progressive_resume(
        transaction,
        target_ref,
        "deep_archive",
        purpose,
        requested_by,
        explicit_domain_ref,
        &material_targets,
        Some(authorization_ref),
        true,
    )
    .await?;
    let Some(work_order_ref) = request.work_order_ref else {
        return Ok(ProgressiveAdvance::Outcome(RequestLeaseOutcome {
            request,
            lease: None,
        }));
    };
    write_progressive_marker(
        transaction,
        work_order_ref,
        root_work_order_ref,
        i32::try_from(material_targets.len()).unwrap_or(i32::MAX),
    )
    .await
    .map_err(AcquisitionChainError::from)?;
    let lease = if issue_lease {
        assign_current_capacity_to_queued_work_order(
            transaction,
            work_order_ref,
            target_ref,
            "deep_archive",
            &material_targets,
        )
        .await?;
        Some(
            issue_work_order_lease_in_transaction(transaction, work_order_ref, valid_for_minutes)
                .await?,
        )
    } else {
        None
    };
    Ok(ProgressiveAdvance::Outcome(RequestLeaseOutcome {
        request,
        lease,
    }))
}

/// Keep versioned creator dossier plans supplied with bounded material batches.
///
/// The scheduler never downloads or parses platform data. It only turns already accepted,
/// target-scoped directory facts into explicitly bounded WorkOrders. Exact content scopes still
/// dedupe under the target-row transaction. A source may keep at most `currently eligible
/// claimants × lane policy multiplier` queued or leased batch orders, so the worker neither
/// starves ten ready stations nor builds an unbounded archive backlog.
pub async fn run_progressive_archives(
    database: &Database,
) -> Result<ProgressiveArchiveTickSummary, RequestLeaseError> {
    run_progressive_archives_scoped(database, None).await
}

pub async fn run_progressive_archives_scoped(
    database: &Database,
    domain_ref: Option<Uuid>,
) -> Result<ProgressiveArchiveTickSummary, RequestLeaseError> {
    if !acquisition_chain_schema_is_ready(database)
        .await
        .map_err(AcquisitionChainError::from)?
        || !lease_schema_is_ready(database)
            .await
            .map_err(AcquisitionChainError::from)?
    {
        return Err(AcquisitionChainError::SchemaUnavailable.into());
    }
    // 先在全部领域里排出每个目标当前那份根工单（`root_rank=1`，与
    // `canonical_progressive_root_in_transaction` 同一口径），再按领域筛。反过来先筛领域，
    // 领域范围的巡检会在本领域里挑出一份已被更新根取代的旧根继续推进。
    let plans: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "WITH roots AS ( \
           SELECT work_order.target_ref,work_order.work_order_ref,request.purpose,work_order.created_at, \
                  target.last_scheduler_considered_at,request.domain_ref, \
                  row_number() OVER (PARTITION BY work_order.target_ref \
                                     ORDER BY work_order.created_at DESC,work_order.work_order_ref DESC) AS root_rank \
           FROM collection_work_order work_order \
           JOIN collection_admission_decision decision \
             ON decision.decision_ref=work_order.decision_ref \
           JOIN collection_acquisition_request request \
             ON request.request_ref=decision.request_ref \
           JOIN collection_observation_target target \
             ON target.target_ref=work_order.target_ref \
           WHERE work_order.lane='deep_archive' \
             AND work_order.stop_conditions #>> '{progressiveArchive,version}'=$1 \
             AND work_order.stop_conditions #>> '{progressiveArchive,rootWorkOrderRef}'=work_order.work_order_ref::text \
             AND COALESCE(work_order.stop_conditions #>> '{progressiveArchive,status}','active')='active' \
             AND decision.authorization_ref IS NOT NULL \
             AND target.lifecycle_state <> 'dismissed') \
         SELECT roots.target_ref,roots.work_order_ref,roots.purpose FROM roots \
         WHERE roots.root_rank=1 \
           AND ($2::uuid IS NULL OR roots.domain_ref=$2) \
           AND ($2::uuid IS NULL OR EXISTS (SELECT 1 FROM observation_domain_target membership \
                JOIN observation_domain domain USING(domain_ref) \
                WHERE membership.target_ref=roots.target_ref AND membership.domain_ref=$2 \
                  AND membership.role='primary' AND domain.status='active')) \
         ORDER BY roots.last_scheduler_considered_at NULLS FIRST,roots.created_at,roots.work_order_ref LIMIT 50",
    )
    .bind(PROGRESSIVE_ARCHIVE_VERSION.to_string())
    .bind(domain_ref)
    .fetch_all(database.pool())
    .await
    .map_err(AcquisitionChainError::from)?;

    let mut summary = ProgressiveArchiveTickSummary::default();
    let has_follow_rule: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM collection_observation_target target \
         JOIN collection_monitor_rule rule ON rule.target_ref=target.target_ref \
         JOIN collection_monitor_rule_revision revision \
           ON revision.rule_revision_ref=rule.active_revision_ref \
         WHERE ($1::uuid IS NULL OR EXISTS (SELECT 1 FROM observation_domain_target membership JOIN observation_domain domain USING(domain_ref) WHERE membership.target_ref=target.target_ref AND membership.domain_ref=$1 AND membership.role='primary' AND domain.status='active')) AND target.platform='xhs' AND target.target_kind='creator' \
           AND target.lifecycle_state='monitoring' AND target.monitoring_enabled \
           AND rule.retired_at IS NULL AND revision.automatic_enabled \
           AND revision.creator_follow_details)",
    )
    .bind(domain_ref)
    .fetch_one(database.pool())
    .await
    .map_err(AcquisitionChainError::from)?;
    let root_generation_limit = PROGRESSIVE_ARCHIVE_MAX_GENERATION_PER_TICK
        - if has_follow_rule {
            CREATOR_FOLLOW_RESERVED_GENERATION_PER_TICK
        } else {
            0
        };
    let mut generated = 0_usize;
    while generated < root_generation_limit {
        let mut advanced_any = false;
        // A pass takes at most one batch per source. Repeating passes only
        // while a source remains below its persisted cap yields round-robin
        // production without an in-memory source cursor.
        for (target_ref, root_work_order_ref, purpose) in &plans {
            if generated >= root_generation_limit {
                break;
            }
            let mut transaction = database
                .pool()
                .begin()
                .await
                .map_err(AcquisitionChainError::from)?;
            let mut state: Option<(String, String, String, bool)> = sqlx::query_as(
                "SELECT platform,target_kind,lifecycle_state,monitoring_enabled \
                 FROM collection_observation_target WHERE target_ref=$1 FOR UPDATE",
            )
            .bind(*target_ref)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(AcquisitionChainError::from)?;
            let mut missing_reason = "target_not_found";
            // 先锁目标、再看领域归属（目标 → 归属），与改角色 / 移出领域同一个加锁顺序。
            if let (Some(domain_ref), Some(_)) = (domain_ref, state.as_ref()) {
                let member: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM observation_domain_target membership \
                     JOIN observation_domain domain USING(domain_ref) \
                     WHERE membership.target_ref=$1 AND membership.domain_ref=$2 \
                       AND membership.role='primary' AND domain.status='active' \
                     FOR SHARE OF membership,domain)",
                )
                .bind(*target_ref)
                .bind(domain_ref)
                .fetch_one(&mut *transaction)
                .await
                .map_err(AcquisitionChainError::from)?;
                if !member {
                    state = None;
                    missing_reason = "outside_patrol_domain";
                }
            }
            let Some((platform, target_kind, lifecycle_state, monitoring_enabled)) = state else {
                transaction
                    .rollback()
                    .await
                    .map_err(AcquisitionChainError::from)?;
                summary
                    .skipped
                    .push((*target_ref, missing_reason.to_owned()));
                continue;
            };
            // Reuse the Target's existing scheduler fairness fact.  A bounded
            // root page must not keep selecting its first fifty sources while
            // later dossiers wait forever; writing this under the same target
            // lock makes the next tick start with sources considered least
            // recently, without inventing a progressive-only cursor object.
            sqlx::query(
                "UPDATE collection_observation_target \
                 SET last_scheduler_considered_at=scope_001_now() WHERE target_ref=$1",
            )
            .bind(*target_ref)
            .execute(&mut *transaction)
            .await
            .map_err(AcquisitionChainError::from)?;
            if lifecycle_state == "dismissed" {
                transaction
                    .rollback()
                    .await
                    .map_err(AcquisitionChainError::from)?;
                summary
                    .skipped
                    .push((*target_ref, "target_dismissed".to_owned()));
                continue;
            }
            if progressive_root_directory_state_in_transaction(
                &mut transaction,
                *root_work_order_ref,
            )
            .await
            .map_err(AcquisitionChainError::from)?
                != ProgressiveRootDirectoryState::Ready
            {
                transaction
                    .rollback()
                    .await
                    .map_err(AcquisitionChainError::from)?;
                summary
                    .skipped
                    .push((*target_ref, "directory_baseline_not_ready".to_owned()));
                continue;
            }
            let authorization_ref = match progressive_authorization_in_transaction(
                &mut transaction,
                &platform,
                &target_kind,
            )
            .await
            .map_err(AcquisitionChainError::from)?
            {
                ProgressiveAuthorization::Qualified(authorization_ref) => authorization_ref,
                ProgressiveAuthorization::TooSmall(_) | ProgressiveAuthorization::Missing => {
                    transaction
                        .rollback()
                        .await
                        .map_err(AcquisitionChainError::from)?;
                    summary
                        .skipped
                        .push((*target_ref, "authorization_expired_or_too_small".to_owned()));
                    continue;
                }
            };
            let required =
                required_capabilities_for(&target_kind, "deep_archive", true, true, true, true);
            let (ready_claimants, ready_work_multiplier) =
                ready_batch_claim_slots_in(&mut transaction, &platform, &required)
                    .await
                    .map_err(AcquisitionChainError::from)?;
            let ready_cap = ready_claimants.saturating_mul(i64::from(ready_work_multiplier));
            let active_group_work: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM collection_work_order \
                 WHERE dispatch_lane='batch' AND dispatch_group_key=$1 \
                   AND queue_state IN ('queued','leased')",
            )
            .bind(format!("target:{target_ref}"))
            .fetch_one(&mut *transaction)
            .await
            .map_err(AcquisitionChainError::from)?;
            if ready_cap == 0 || active_group_work >= ready_cap {
                transaction
                    .rollback()
                    .await
                    .map_err(AcquisitionChainError::from)?;
                // Capacity is a deliberate scheduler decision, not an
                // invisible absence of the root.  Persisted ready capacity
                // can be zero while every compatible station is busy or
                // unavailable; reporting this lets the Runtime distinguish
                // it from a malformed or missing progressive plan.
                summary.skipped.push((
                    *target_ref,
                    if ready_cap == 0 {
                        "no_ready_batch_capacity".to_owned()
                    } else {
                        "batch_source_cap_reached".to_owned()
                    },
                ));
                continue;
            }
            let advance = advance_progressive_archive_in_transaction(
                &mut transaction,
                *target_ref,
                *root_work_order_ref,
                authorization_ref,
                domain_ref,
                purpose,
                "agent",
                monitoring_enabled,
                180,
                false,
            )
            .await?;
            match advance {
                ProgressiveAdvance::Skipped(reason) => {
                    transaction
                        .rollback()
                        .await
                        .map_err(AcquisitionChainError::from)?;
                    summary.skipped.push((*target_ref, reason.to_owned()));
                }
                ProgressiveAdvance::Completed => {
                    transaction
                        .commit()
                        .await
                        .map_err(AcquisitionChainError::from)?;
                    summary
                        .skipped
                        .push((*target_ref, "archive_baseline_complete".to_owned()));
                }
                ProgressiveAdvance::Outcome(outcome)
                    if matches!(&outcome.request.outcome, AdmissionOutcome::Merge { .. }) =>
                {
                    transaction
                        .commit()
                        .await
                        .map_err(AcquisitionChainError::from)?;
                    summary.skipped.push((
                        *target_ref,
                        "batch_scope_merged_into_queued_work_order".to_owned(),
                    ));
                }
                ProgressiveAdvance::Outcome(outcome)
                    if outcome.request.work_order_ref.is_some() =>
                {
                    transaction
                        .commit()
                        .await
                        .map_err(AcquisitionChainError::from)?;
                    summary.queued.push(*target_ref);
                    generated += 1;
                    advanced_any = true;
                }
                ProgressiveAdvance::Outcome(outcome) => {
                    let reason = outcome.request.reason_code.to_owned();
                    transaction
                        .commit()
                        .await
                        .map_err(AcquisitionChainError::from)?;
                    summary.skipped.push((*target_ref, reason));
                }
            }
        }
        if !advanced_any {
            break;
        }
    }
    // A changed rule makes its previously queued follow-up orders impossible to lease.
    // Retire those orders before checking gaps or per-target capacity, otherwise a stale
    // queued order can hide the missing detail from the newly saved rule until expiry.
    // Live leases are left alone; their frozen rule is rechecked by dispatch.
    sqlx::query(
        "UPDATE collection_work_order work_order \
         SET queue_state='cancelled',station_ref=NULL,installation_ref=NULL, \
             account_ref=NULL,eligibility_ref=NULL \
         FROM collection_admission_decision decision, \
              collection_acquisition_request request, \
              collection_monitor_rule_revision frozen,collection_monitor_rule rule \
         WHERE work_order.decision_ref=decision.decision_ref \
           AND decision.request_ref=request.request_ref \
           AND request.requested_by='agent' AND request.purpose=$1 AND ($2::uuid IS NULL OR request.domain_ref=$2) \
           AND work_order.monitor_rule_revision_ref=frozen.rule_revision_ref \
           AND rule.rule_ref=frozen.rule_ref \
           AND work_order.queue_state='queued' \
           AND (rule.retired_at IS NOT NULL \
                OR rule.active_revision_ref IS DISTINCT FROM frozen.rule_revision_ref) \
           AND NOT EXISTS (SELECT 1 FROM collection_work_order_lease lease \
                           WHERE lease.work_order_ref=work_order.work_order_ref \
                             AND lease.released_at IS NULL \
                             AND lease.expires_at>scope_001_now())",
    )
    .bind(CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE)
    .bind(domain_ref)
    .execute(database.pool())
    .await
    .map_err(AcquisitionChainError::from)?;
    // A completed root stays completed. A person's saved follow-up rule authorizes bounded
    // material WorkOrders for accepted patrol discoveries. The grant is an internal audit
    // projection of that opt-in, never a second action requested from the person.
    ensure_creator_follow_rule_authorization(database, domain_ref)
        .await
        .map_err(RequestLeaseError::from)?;
    let follow_targets: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT target.target_ref, ( \
           SELECT auth.authorization_ref FROM collection_acquisition_authorization auth \
           WHERE auth.platform=target.platform AND auth.target_kind='creator' \
             AND auth.lane='deep_archive' AND auth.purpose=$1 \
             AND auth.revoked_at IS NULL AND auth.expires_at>scope_001_now() \
             AND 'material_deepening'=ANY(auth.allowed_task_templates) \
             AND 'batch'=ANY(auth.allowed_dispatch_lanes) \
           ORDER BY auth.expires_at DESC LIMIT 1) AS authorization_ref \
         FROM collection_observation_target target \
         JOIN collection_monitor_rule rule ON rule.target_ref=target.target_ref \
         JOIN collection_monitor_rule_revision revision \
           ON revision.rule_revision_ref=rule.active_revision_ref \
         WHERE ($3::uuid IS NULL OR EXISTS (SELECT 1 FROM observation_domain_target membership JOIN observation_domain domain USING(domain_ref) WHERE membership.target_ref=target.target_ref AND membership.domain_ref=$3 AND membership.role='primary' AND domain.status='active')) AND target.platform='xhs' AND target.target_kind='creator' \
           AND target.lifecycle_state='monitoring' AND target.monitoring_enabled \
           AND rule.retired_at IS NULL AND revision.automatic_enabled \
           AND revision.creator_follow_details \
           AND (SELECT person_choice.creator_follow_details \
                FROM collection_monitor_rule_revision person_choice \
                WHERE person_choice.rule_ref=rule.rule_ref \
                  AND person_choice.created_by='person' \
                ORDER BY person_choice.revision DESC LIMIT 1) IS TRUE \
         ORDER BY target.last_scheduler_considered_at NULLS FIRST,target.target_ref LIMIT $2",
    )
    .bind(CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE)
    .bind(i64::try_from(PROGRESSIVE_ARCHIVE_MAX_GENERATION_PER_TICK - generated).unwrap_or(0))
    .bind(domain_ref)
    .fetch_all(database.pool())
    .await
    .map_err(AcquisitionChainError::from)?;
    for (target_ref, authorization_ref) in follow_targets {
        // Rotate every inspected target, including those without a grant or a current gap.
        // Otherwise an always-empty first page can starve later opted-in creators forever.
        sqlx::query(
            "UPDATE collection_observation_target \
             SET last_scheduler_considered_at=scope_001_now() WHERE target_ref=$1",
        )
        .bind(target_ref)
        .execute(database.pool())
        .await
        .map_err(AcquisitionChainError::from)?;
        let Some(authorization_ref) = authorization_ref else {
            summary
                .skipped
                .push((target_ref, "auto_detail_authorization_missing".to_owned()));
            continue;
        };
        match request_creator_directory_gaps_inner(
            database,
            target_ref,
            domain_ref,
            CREATOR_PATROL_DETAIL_FOLLOW_PURPOSE,
            "agent",
            Some(authorization_ref),
        )
        .await
        {
            Ok(outcome) if outcome.work_order_ref.is_some() => summary.queued.push(target_ref),
            Ok(outcome) => summary
                .skipped
                .push((target_ref, outcome.reason_code.to_owned())),
            Err(AcquisitionChainError::ProgressiveArchiveNotReady {
                reason: "no_eligible_follow_work",
            }) => {}
            Err(AcquisitionChainError::ProgressiveArchiveNotReady {
                reason: "detail_batch_in_flight",
            }) => {}
            Err(AcquisitionChainError::ProgressiveArchiveNotReady {
                reason: "auto_detail_capacity_full",
            }) => summary
                .skipped
                .push((target_ref, "auto_detail_capacity_full".to_owned())),
            Err(AcquisitionChainError::ProgressiveArchiveNotReady {
                reason: "auto_detail_rule_disabled",
            }) => {}
            Err(error) => summary
                .skipped
                .push((target_ref, format!("auto_detail_{error:?}"))),
        }
    }
    Ok(summary)
}
