//! Bounded, non-paying intake of explicitly approved comment identities.
use std::collections::HashSet;

use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::research_text::content_hash;

use super::{Change, Outcome, PAGE_SIZE, comment, tick_changes};

const SOURCE: &str = "history_comment";
const CONTRACT: &str = "history-comment.v1";

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoricalCommentKey {
    pub work_ref: Uuid,
    pub target_key: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoricalCommentApproval {
    pub key: HistoricalCommentKey,
    pub version: String,
}

#[derive(Debug, Serialize)]
pub struct HistoricalCommentPreview {
    #[serde(flatten)]
    pub key: HistoricalCommentKey,
    pub profile_ref: Option<Uuid>,
    pub featured: Option<bool>,
    pub work_has_comment_need: Option<bool>,
    pub dispatch_window_open: Option<bool>,
    pub coverage: &'static str,
    pub current_need_ref: Option<Uuid>,
    pub state: &'static str,
    pub reason: String,
    pub version: Option<String>,
    pub eligible_for_intake: bool,
    pub eligible_for_waiting_intake: bool,
    pub source: Value,
    pub legacy: Option<Value>,
}

pub async fn inventory_historical_comments(
    db: &Database,
    domain: Uuid,
    work: Uuid,
    after: Option<&str>,
) -> sqlx::Result<Vec<HistoricalCommentPreview>> {
    let mut tx = read_only(db).await?;
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT c.comment_external_id FROM linggan_material_comment c
         JOIN insights_accepted_record a USING(package_ref,record_ordinal)
         WHERE c.content_public_ref=$1 AND c.comment_external_id<>''
           AND ($2::text IS NULL OR c.comment_external_id>$2)
           AND EXISTS(SELECT FROM insights_external_scope x WHERE x.domain_ref=$4
                      AND x.content_public_ref=$1 AND x.role='primary')
         ORDER BY c.comment_external_id LIMIT $3",
    )
    .bind(work)
    .bind(after)
    .bind(PAGE_SIZE as i64)
    .bind(domain)
    .fetch_all(&mut *tx)
    .await?;
    let keys: Vec<_> = keys
        .into_iter()
        .map(|target_key| HistoricalCommentKey {
            work_ref: work,
            target_key,
        })
        .collect();
    let rows = preview_in(&mut tx, domain, &keys).await?;
    tx.commit().await?;
    Ok(rows)
}

pub async fn preview_historical_comments(
    db: &Database,
    domain: Uuid,
    keys: &[HistoricalCommentKey],
) -> sqlx::Result<Vec<HistoricalCommentPreview>> {
    validate(keys.iter())?;
    let mut tx = read_only(db).await?;
    let rows = preview_in(&mut tx, domain, keys).await?;
    tx.commit().await?;
    Ok(rows)
}

async fn read_only(db: &Database) -> sqlx::Result<Transaction<'_, Postgres>> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

fn validate<'a>(keys: impl Iterator<Item = &'a HistoricalCommentKey>) -> sqlx::Result<()> {
    let keys: Vec<_> = keys.collect();
    if keys.is_empty()
        || keys.len() > PAGE_SIZE
        || keys
            .iter()
            .any(|key| key.work_ref.is_nil() || key.target_key.trim().is_empty())
        || keys.iter().collect::<HashSet<_>>().len() != keys.len()
        || keys
            .iter()
            .map(|key| key.work_ref)
            .collect::<HashSet<_>>()
            .len()
            > 30
    {
        return Err(sqlx::Error::Protocol(
            "history_comment_invalid_manifest".into(),
        ));
    }
    Ok(())
}

async fn preview_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    keys: &[HistoricalCommentKey],
) -> sqlx::Result<Vec<HistoricalCommentPreview>> {
    let mut rows = Vec::with_capacity(keys.len());
    for key in keys {
        rows.push(preview_target(tx, &as_change(domain, key)).await?);
    }
    Ok(rows)
}

fn as_change(domain: Uuid, key: &HistoricalCommentKey) -> Change {
    Change {
        id: Uuid::nil(),
        domain,
        work: key.work_ref,
        kind: SOURCE.into(),
        target: key.target_key.clone(),
        version: String::new(),
        attempts: 0,
    }
}

async fn preview_target(
    tx: &mut Transaction<'_, Postgres>,
    change: &Change,
) -> sqlx::Result<HistoricalCommentPreview> {
    let mut row = HistoricalCommentPreview {
        key: HistoricalCommentKey {
            work_ref: change.work,
            target_key: change.target.clone(),
        },
        profile_ref: None,
        featured: None,
        work_has_comment_need: None,
        dispatch_window_open: None,
        coverage: "unknown",
        current_need_ref: None,
        state: "blocked",
        reason: "scope_unavailable".into(),
        version: None,
        eligible_for_intake: false,
        eligible_for_waiting_intake: false,
        source: Value::Null,
        legacy: None,
    };
    let scope = sqlx::query(
        "SELECT p.profile_ref,a.policy_revision,
           EXISTS(SELECT FROM insights_research_dispatch_approval approval
                  WHERE approval.domain_ref=p.domain_ref AND approval.stopped_at IS NULL) AS dispatch_window_open,
           (e.facts->>'channel_a_auto')::boolean AS featured,
           EXISTS(SELECT FROM insights_research_need n WHERE n.profile_ref=p.profile_ref AND n.lane='B'
                  AND n.state NOT IN ('cancelled','superseded')) AS has_b
         FROM insights_note_semantic_profile p
         JOIN insights_external_scope s ON s.domain_ref=p.domain_ref AND s.content_public_ref=p.subject_ref
         JOIN insights_research_active_scope a ON a.domain_ref=p.domain_ref AND a.purpose='operating'
         LEFT JOIN insights_semantic_evaluation e USING(evaluation_ref)
         WHERE p.domain_ref=$1 AND p.subject_ref=$2 AND p.visible AND p.source_kind='external_material'
           AND s.role='primary'",
    )
    .bind(change.domain)
    .bind(change.work)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(scope) = scope else {
        return Ok(row);
    };
    let profile = scope.try_get("profile_ref")?;
    let revision = scope.try_get("policy_revision")?;
    row.profile_ref = Some(profile);
    row.featured = scope.try_get("featured")?;
    row.work_has_comment_need = Some(scope.try_get("has_b")?);
    row.dispatch_window_open = Some(scope.try_get("dispatch_window_open")?);
    let target = comment::load(tx, change).await?;
    let need = current_need(tx, change, profile, revision, &target).await?;
    (row.coverage, row.current_need_ref) = need;
    row.state = target.state;
    row.version = Some(version(profile, revision, row.featured, &target));
    row.reason = target.reason.clone();
    let admission_open = row.featured.is_some()
        && row.dispatch_window_open == Some(false)
        && row.coverage != "equivalent";
    row.eligible_for_intake = admission_open && target.material_ready;
    row.eligible_for_waiting_intake = admission_open && waiting_for_parent(&target);
    row.legacy = target.legacy.map(|legacy| legacy.detail);
    row.source = target.detail;
    Ok(row)
}

fn waiting_for_parent(target: &comment::Target) -> bool {
    target.state == "waiting"
        && target.detail["context_requirement"] == "parent"
        && matches!(
            target.reason.as_str(),
            "comment_context_missing" | "legacy_needs_context"
        )
        && !target.material_ready
}

fn version(
    profile: Uuid,
    revision: i32,
    featured: Option<bool>,
    target: &comment::Target,
) -> String {
    content_hash(
        &json!([
            CONTRACT,
            profile,
            revision,
            featured,
            target.source(),
            target.input,
            target.context,
            target.state,
            target.reason,
            target.required_parent(),
            target.legacy.as_ref().map(|result| &result.detail),
        ])
        .to_string(),
    )
}

async fn current_need(
    conn: &mut PgConnection,
    change: &Change,
    profile: Uuid,
    revision: i32,
    target: &comment::Target,
) -> sqlx::Result<(&'static str, Option<Uuid>)> {
    let row: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT n.need_ref,
           (n.policy_revision=$3 AND n.context_basis=$4 AND n.state=$7 AND n.reason=$8
            AND CASE WHEN $9::text IS NULL THEN n.detail->>'cleaner_version' IS NULL
                     ELSE n.detail->>'cleaner_version'=$9 END
            AND ((n.detail->>'source_ref')::uuid IS NOT DISTINCT FROM $5
                OR insights_comment_b_same_source((n.detail->>'source_ref')::uuid,$5))
            AND ((n.detail#>>'{context,source_ref}')::uuid IS NOT DISTINCT FROM $6
                OR insights_comment_b_same_source((n.detail#>>'{context,source_ref}')::uuid,$6))
            AND (n.detail->'legacy') IS NOT DISTINCT FROM $10::jsonb) IS TRUE AS equivalent
         FROM insights_research_need n
         WHERE n.profile_ref=$1 AND n.target_key=$2 AND n.lane='B' AND n.question_key='comment_understanding'
           AND n.state NOT IN ('cancelled','superseded')
         ORDER BY equivalent DESC,n.updated_at DESC,n.need_ref LIMIT 1",
    )
    .bind(profile)
    .bind(&change.target)
    .bind(revision)
    .bind(&target.context)
    .bind(target.source())
    .bind(target.required_parent())
    .bind(target.state)
    .bind(&target.reason)
    .bind(target.detail["cleaner_version"].as_str())
    .bind(target.legacy.as_ref().map(|old| &old.detail))
    .fetch_optional(conn)
    .await?;
    Ok(match row {
        Some((need, true)) => ("equivalent", Some(need)),
        Some((need, false)) => ("different", Some(need)),
        None => ("missing", None),
    })
}

#[derive(Debug, Serialize)]
pub struct HistoricalCommentIntake {
    #[serde(flatten)]
    pub preview: HistoricalCommentPreview,
    pub change_ref: Option<Uuid>,
    pub change_state: Option<String>,
    pub change_reason: Option<String>,
    pub newly_enqueued: bool,
    pub resumed: bool,
}

pub async fn intake_historical_comments(
    db: &Database,
    domain: Uuid,
    batch: Uuid,
    actor: Uuid,
    featured: bool,
    approvals: &[HistoricalCommentApproval],
) -> sqlx::Result<Vec<HistoricalCommentIntake>> {
    validate(approvals.iter().map(|approval| &approval.key))?;
    if batch.is_nil() {
        return Err(sqlx::Error::Protocol(
            "history_comment_invalid_batch".into(),
        ));
    }
    let mut tx = db.pool().begin().await?;
    record_manifest(&mut tx, domain, batch, actor, featured, approvals).await?;
    let mut results = Vec::with_capacity(approvals.len());
    for approval in approvals {
        results.push(stage_target(&mut tx, domain, featured, approval).await?);
    }
    tx.commit().await?;

    let refs: Vec<_> = results.iter().filter_map(|row| row.change_ref).collect();
    if !refs.is_empty() {
        tick_changes(db, domain, &refs).await?;
    }
    let mut tx = read_only(db).await?;
    for row in &mut results {
        let change = as_change(domain, &row.preview.key);
        row.preview = preview_target(&mut tx, &change).await?;
        if let Some(id) = row.change_ref {
            (row.change_state, row.change_reason) = sqlx::query_as(
                "SELECT state,reason FROM insights_research_change WHERE change_ref=$1",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(results)
}

/// Publish results for the registered targets of one historical comment manifest.
pub async fn project_historical_comments(
    db: &Database,
    domain: Uuid,
    batch: Uuid,
    actor: Uuid,
    featured: bool,
    approvals: &[HistoricalCommentApproval],
) -> sqlx::Result<usize> {
    validate(approvals.iter().map(|approval| &approval.key))?;
    let mut tx = read_only(db).await?;
    verify_actor(&mut tx, actor).await?;
    let stored: Option<Value> = sqlx::query_scalar(
        "SELECT position::jsonb FROM insights_research_checkpoint
         WHERE source_kind=$1 AND scope_key=$2 AND gap='explicit_manifest'",
    )
    .bind(CONTRACT)
    .bind(batch.to_string())
    .fetch_optional(&mut *tx)
    .await?;
    if stored != Some(manifest_body(domain, actor, featured, approvals)) {
        return Err(sqlx::Error::Protocol(
            "history_comment_manifest_changed".into(),
        ));
    }
    let mut needs = Vec::with_capacity(approvals.len());
    for approval in approvals {
        let change = as_change(domain, &approval.key);
        let row = preview_target(&mut tx, &change).await?;
        let need = row.current_need_ref.filter(|_| {
            row.featured == Some(featured)
                && row.version.as_deref() == Some(&approval.version)
                && row.dispatch_window_open == Some(false)
                && row.coverage == "equivalent"
                && row.state == "reused"
        });
        let Some(need) = need else {
            return Err(sqlx::Error::Protocol(
                "history_comment_target_not_eligible".into(),
            ));
        };
        let registered: bool = sqlx::query_scalar(
            "SELECT EXISTS(
              SELECT FROM insights_research_change c JOIN insights_research_need n
                ON n.last_change=c.change_ref AND n.domain_ref=c.domain_ref AND n.work_ref=c.work_ref
              WHERE c.domain_ref=$1 AND c.work_ref=$2 AND c.target_key=$3 AND c.event_version=$4
                AND c.source_kind='history_comment' AND c.source_key=$5
                AND c.state='applied' AND c.reason='history_comment_registered' AND n.need_ref=$6
            )",
        )
        .bind(domain)
        .bind(change.work)
        .bind(&change.target)
        .bind(&approval.version)
        .bind(CONTRACT)
        .bind(need)
        .fetch_one(&mut *tx)
        .await?;
        if !registered {
            return Err(sqlx::Error::Protocol(
                "history_comment_target_not_registered".into(),
            ));
        }
        needs.push(need);
    }
    tx.commit().await?;
    super::super::channel_b::import_exact_legacy(db, domain, &needs).await
}

fn manifest_body(
    domain: Uuid,
    actor: Uuid,
    featured: bool,
    approvals: &[HistoricalCommentApproval],
) -> Value {
    json!({"actor_ref":actor,"domain_ref":domain,"featured":featured,"targets":approvals})
}

async fn record_manifest(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    batch: Uuid,
    actor: Uuid,
    featured: bool,
    approvals: &[HistoricalCommentApproval],
) -> sqlx::Result<()> {
    verify_actor(tx, actor).await?;

    let batch_key = batch.to_string();
    let manifest = manifest_body(domain, actor, featured, approvals);
    sqlx::query(
        "INSERT INTO insights_research_checkpoint(source_kind,scope_key,position,gap)
         VALUES($1,$2,$3::jsonb::text,'explicit_manifest') ON CONFLICT DO NOTHING",
    )
    .bind(CONTRACT)
    .bind(&batch_key)
    .bind(&manifest)
    .execute(&mut **tx)
    .await?;
    let stored: Value = sqlx::query_scalar(
        "SELECT position::jsonb FROM insights_research_checkpoint WHERE source_kind=$1 AND scope_key=$2",
    )
    .bind(CONTRACT)
    .bind(&batch_key)
    .fetch_one(&mut **tx)
    .await?;
    if stored != manifest {
        return Err(sqlx::Error::Protocol(
            "history_comment_manifest_changed".into(),
        ));
    }

    Ok(())
}

async fn verify_actor(tx: &mut Transaction<'_, Postgres>, actor: Uuid) -> sqlx::Result<()> {
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM linggan_ops_member WHERE member_ref=$1 AND role='admin' AND state='active')",
    )
    .bind(actor)
    .fetch_one(&mut **tx)
    .await?;
    if !allowed {
        return Err(sqlx::Error::Protocol(
            "history_comment_actor_not_authorized".into(),
        ));
    }

    Ok(())
}

async fn stage_target(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    featured: bool,
    approval: &HistoricalCommentApproval,
) -> sqlx::Result<HistoricalCommentIntake> {
    let change = as_change(domain, &approval.key);
    let preview = preview_target(tx, &change).await?;
    if preview.version.as_deref() != Some(&approval.version) || preview.featured != Some(featured) {
        return Err(sqlx::Error::Protocol(
            "history_comment_manifest_changed".into(),
        ));
    }
    if preview.dispatch_window_open != Some(false)
        || (!preview.eligible_for_intake
            && !preview.eligible_for_waiting_intake
            && preview.coverage != "equivalent")
    {
        return Err(sqlx::Error::Protocol(
            "history_comment_target_not_eligible".into(),
        ));
    }
    let intake = preview.eligible_for_intake || preview.eligible_for_waiting_intake;
    let inserted = if intake {
        sqlx::query_scalar(
            "INSERT INTO insights_research_change(source_kind,source_key,event_version,
                    domain_ref,work_ref,profile_ref,target_key,occurred_at)
                 VALUES('history_comment',$1,$2,$3,$4,$5,$6,$7::text::timestamptz)
                 ON CONFLICT DO NOTHING RETURNING change_ref",
        )
        .bind(CONTRACT)
        .bind(&approval.version)
        .bind(domain)
        .bind(change.work)
        .bind(preview.profile_ref)
        .bind(&change.target)
        .bind(preview.source["occurred_at"].as_str())
        .fetch_optional(&mut **tx)
        .await?
    } else {
        None
    };
    let change_ref = match inserted {
            Some(id) => Some(id),
            None => sqlx::query_scalar(
                "SELECT change_ref FROM insights_research_change WHERE source_kind='history_comment'
                   AND source_key=$1 AND event_version=$2 AND domain_ref=$3 AND work_ref=$4 AND target_key=$5",
            )
            .bind(CONTRACT)
            .bind(&approval.version)
            .bind(domain)
            .bind(change.work)
            .bind(&change.target)
            .fetch_optional(&mut **tx)
            .await?,
        };
    let resumed = if intake && inserted.is_none() {
        sqlx::query(
                "UPDATE insights_research_change SET state='received',reason=NULL,next_check_at=NULL
                 WHERE change_ref=$1 AND state='blocked'
                   AND reason IN ('history_comment_outside_scope','history_comment_source_changed')",
            )
            .bind(change_ref)
            .execute(&mut **tx)
            .await?
            .rows_affected() != 0
    } else {
        false
    };
    Ok(HistoricalCommentIntake {
        preview,
        change_ref,
        change_state: None,
        change_reason: None,
        newly_enqueued: inserted.is_some(),
        resumed,
    })
}

pub(super) async fn process(
    tx: &mut Transaction<'_, Postgres>,
    change: &Change,
    profile: Uuid,
    revision: i32,
    featured: Option<bool>,
) -> sqlx::Result<Outcome> {
    let uncovered_by_window: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT FROM insights_research_dispatch_approval
         WHERE domain_ref=$1 AND stopped_at IS NULL)",
    )
    .bind(change.domain)
    .fetch_one(&mut **tx)
    .await?;
    if featured.is_none() || !uncovered_by_window {
        return Ok(Outcome::Blocked("history_comment_outside_scope"));
    }
    let target = comment::load(tx, change).await?;
    let waiting = waiting_for_parent(&target);
    if (!target.material_ready && !waiting)
        || version(profile, revision, featured, &target) != change.version
    {
        return Ok(Outcome::Blocked("history_comment_source_changed"));
    }
    let (coverage, _) = current_need(tx, change, profile, revision, &target).await?;
    if coverage == "equivalent" {
        return Ok(Outcome::Applied("history_comment_already_covered"));
    }
    comment::finish(tx, change, profile, revision, target).await?;
    Ok(Outcome::Applied(if waiting {
        "history_comment_waiting_for_parent"
    } else {
        "history_comment_registered"
    }))
}
