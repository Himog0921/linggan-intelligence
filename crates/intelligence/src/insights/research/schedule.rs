//! Non-paying consumer of committed change keys. The existing AI tasks remain the supply authority.
use linggan_storage_postgres::Database;
use sqlx::{PgConnection, Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

use super::{
    supply,
    write::{self, SourceChange, SourceChangeKind},
};

mod comment;
pub(super) mod comment_legacy;
mod historical_comment;
mod historical_core;
mod need;
mod preview;
mod reconcile;
mod work;

pub use historical_comment::{
    HistoricalCommentApproval, HistoricalCommentIntake, HistoricalCommentKey,
    HistoricalCommentPreview, intake_historical_comments, inventory_historical_comments,
    preview_historical_comments, project_historical_comments,
};
pub use historical_core::{
    HistoricalWorkReuseApproval, intake_historical_work_reuse, preview_historical_core,
    preview_historical_work_supply,
};
pub use preview::{HistoricalDisposition, HistoricalRegistration, preview_historical};

pub(super) async fn materials_for_research(
    conn: &mut PgConnection,
    work: Uuid,
) -> sqlx::Result<String> {
    Ok(work::materials(conn, work).await?.digest)
}

const PAGE_SIZE: usize = 40;

struct Change {
    id: Uuid,
    domain: Uuid,
    work: Uuid,
    kind: String,
    target: String,
    version: String,
    attempts: i32,
}

impl Change {
    fn read(row: PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("change_ref")?,
            domain: row.try_get("domain_ref")?,
            work: row.try_get("work_ref")?,
            kind: row.try_get("source_kind")?,
            target: row.try_get("target_key")?,
            version: row.try_get("event_version")?,
            attempts: row.try_get("attempts")?,
        })
    }
}

async fn claim(
    db: &Database,
    domain: Option<Uuid>,
    recent_domains: &[Uuid],
    profiles: Option<&[Uuid]>,
    changes: Option<&[Uuid]>,
) -> sqlx::Result<Option<Change>> {
    sqlx::query(include_str!("schedule/claim.sql"))
        .bind(domain)
        .bind(recent_domains)
        .bind(profiles)
        .bind(changes)
        .fetch_optional(db.pool())
        .await?
        .map(Change::read)
        .transpose()
}

/// One bounded page. Database opt-in is checked on every claim and before each supply use.
pub async fn tick(db: &Database, domain: Option<Uuid>) -> sqlx::Result<usize> {
    run_page(db, domain, None, None).await
}

/// Consume only the approved historical profiles. Do not scan live domains for
/// more changes during a bounded, non-paying rehearsal.
pub async fn tick_profiles(db: &Database, domain: Uuid, profiles: &[Uuid]) -> sqlx::Result<usize> {
    run_page(db, Some(domain), Some(profiles), None).await
}

/// Consume a bounded page from an explicit set of recorded change keys.
pub async fn tick_changes(db: &Database, domain: Uuid, refs: &[Uuid]) -> sqlx::Result<usize> {
    run_page(db, Some(domain), None, Some(refs)).await
}

async fn run_page(
    db: &Database,
    domain: Option<Uuid>,
    profiles: Option<&[Uuid]>,
    changes: Option<&[Uuid]>,
) -> sqlx::Result<usize> {
    let mut applied = 0;
    let mut recent_domains = Vec::new();
    for _ in 0..PAGE_SIZE {
        let Some(change) = claim(db, domain, &recent_domains, profiles, changes).await? else {
            break;
        };
        recent_domains.retain(|domain| *domain != change.domain);
        recent_domains.push(change.domain);
        let (state, reason) =
            match process(db, &change, changes.is_none() && profiles.is_none()).await {
                Ok(Outcome::Applied(reason)) => {
                    applied += 1;
                    ("applied", reason)
                }
                Ok(Outcome::Blocked(reason)) => ("blocked", reason),
                Ok(Outcome::Retry(reason)) => ("retry", reason),
                Err(error) => {
                    // A row-level failure remains visible without disclosing payloads or SQL parameters.
                    let code = error.as_database_error().and_then(|db| db.code());
                    let reason = code.as_deref().unwrap_or("research_consume_error");
                    finish(db, &change, "retry", reason).await?;
                    if stop_explicit_batch(&change.kind) {
                        break;
                    }
                    continue;
                }
            };
        finish(db, &change, state, reason).await?;
        if stop_explicit_batch(&change.kind) && state != "applied" {
            break;
        }
    }
    if profiles.is_none() && changes.is_none() {
        reconcile::scan(db, domain).await?;
    }
    Ok(applied)
}

fn stop_explicit_batch(kind: &str) -> bool {
    matches!(kind, "history_comment" | "history_work_reuse")
}

async fn finish(db: &Database, change: &Change, state: &str, reason: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE insights_research_change SET state=$3,reason=$4,
         next_check_at=CASE WHEN $3='retry' THEN scope_001_now()+interval '1 minute'*least(30,attempts) END
         WHERE change_ref=$1 AND attempts=$2",
    )
    .bind(change.id).bind(change.attempts).bind(state).bind(reason)
    .execute(db.pool()).await?;
    Ok(())
}

enum Outcome {
    Applied(&'static str),
    Blocked(&'static str),
    Retry(&'static str),
}

async fn process(db: &Database, change: &Change, discover: bool) -> sqlx::Result<Outcome> {
    let mut tx = db.pool().begin().await?;
    if change.kind == "history_work_reuse" {
        return historical_core::process_reuse(db, tx, change).await;
    }
    let row = sqlx::query(
        "SELECT p.profile_ref,p.visible,(e.facts->>'channel_a_auto')::boolean AS qualified,
            live.role,active.policy_revision,active.purpose
         FROM insights_note_semantic_profile p
         LEFT JOIN insights_semantic_evaluation e USING(evaluation_ref)
         LEFT JOIN insights_external_scope live ON live.content_public_ref=p.subject_ref AND live.domain_ref=p.domain_ref
         LEFT JOIN insights_research_active_scope active ON active.domain_ref=p.domain_ref
         WHERE p.domain_ref=$1 AND p.subject_ref=$2 AND p.source_kind='external_material'
         FOR UPDATE OF p",
    ).bind(change.domain).bind(change.work).fetch_optional(&mut *tx).await?;
    let Some(row) = row else {
        if change.kind == "history_comment" {
            return Ok(Outcome::Blocked("history_comment_outside_scope"));
        }
        return missing_profile(&mut tx, change.work).await;
    };
    let profile: Uuid = row.try_get("profile_ref")?;
    let enabled: Option<i32> = row.try_get("policy_revision")?;
    let role: Option<&str> = row.try_get("role")?;
    let visible: bool = row.try_get("visible")?;
    let purpose: Option<&str> = row.try_get("purpose")?;

    if change.kind == "history_comment" {
        let Some(revision) = enabled else {
            return Ok(Outcome::Blocked("history_comment_outside_scope"));
        };
        if !visible || role != Some("primary") || purpose != Some("operating") {
            return Ok(Outcome::Blocked("history_comment_outside_scope"));
        }
        let featured = row.try_get::<Option<bool>, _>("qualified")?;
        let outcome =
            historical_comment::process(&mut tx, change, profile, revision, featured).await?;
        tx.commit().await?;
        return Ok(outcome);
    }

    if role.is_none() || !visible || enabled.is_none() {
        return block_scope(db, tx, change, profile, role.is_none() || !visible).await;
    }
    let (Some(role), Some(revision), Some(purpose)) = (role, enabled, purpose) else {
        return Ok(Outcome::Blocked("scope_unavailable"));
    };

    let comment_only = matches!(
        change.kind.as_str(),
        "comment"
            | "restriction"
            | "comment_result"
            | "comment_context"
            | "comment_discovered"
            | "comment_scope"
            | "evidence_context"
    );
    let operating = purpose == "operating" && role == "primary";
    let qualified = row
        .try_get::<Option<bool>, _>("qualified")?
        .unwrap_or(false);
    if let Some(reason) =
        history_work_block_reason(&mut tx, change, profile, revision, operating && qualified)
            .await?
    {
        return Ok(Outcome::Blocked(reason));
    }
    process_comments(
        &mut tx,
        change,
        profile,
        revision,
        operating,
        comment_only,
        discover,
    )
    .await?;
    let jobs = if comment_only {
        Vec::new()
    } else {
        work::plan(
            &mut tx,
            change,
            profile,
            revision,
            work::required(purpose, role),
            work::auto_allowed(purpose, role, qualified),
        )
        .await?
    };
    tx.commit().await?;

    finish_current(db, change, profile, jobs, comment_only).await?;
    Ok(Outcome::Applied("current_inputs_checked"))
}

async fn block_scope(
    db: &Database,
    mut tx: Transaction<'_, Postgres>,
    change: &Change,
    profile: Uuid,
    source_unavailable: bool,
) -> sqlx::Result<Outcome> {
    if source_unavailable || change.kind == "policy" {
        let blocked = source_unavailable || sqlx::query_scalar::<_, bool>(
            "SELECT NOT (read_enabled AND purpose<>'disabled') FROM insights_research_policy_revision
             WHERE domain_ref=$1 ORDER BY revision DESC LIMIT 1",
        ).bind(change.domain).fetch_optional(&mut *tx).await?.unwrap_or(true);
        if blocked {
            revoke(&mut tx, profile, change.id, None).await?;
        }
        tx.commit().await?;
        inspect(db, change).await?;
    }
    Ok(Outcome::Blocked("scope_unavailable"))
}

async fn finish_current(
    db: &Database,
    change: &Change,
    profile: Uuid,
    jobs: Vec<(Uuid, String)>,
    comment_only: bool,
) -> sqlx::Result<()> {
    if matches!(
        change.kind.as_str(),
        "restriction"
            | "comment"
            | "comment_context"
            | "evidence_context"
            | "media"
            | "material"
            | "usage"
            | "retirement"
            | "policy"
            | "reconcile"
    ) {
        inspect(db, change).await?;
    }
    for (need, slot) in jobs {
        supply::resolve(db, change.domain, profile, change.work, need, &slot).await?;
    }
    if !comment_only {
        write::fulfill_current(db, profile).await?;
    }
    Ok(())
}

async fn missing_profile(conn: &mut PgConnection, work: Uuid) -> sqlx::Result<Outcome> {
    let unavailable: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_unavailable_content WHERE content_public_ref=$1)",
    )
    .bind(work)
    .fetch_one(conn)
    .await?;
    Ok(if unavailable {
        Outcome::Blocked("scope_unavailable")
    } else {
        Outcome::Retry("profile_not_projected")
    })
}

async fn history_work_block_reason(
    conn: &mut PgConnection,
    change: &Change,
    profile: Uuid,
    revision: i32,
    eligible: bool,
) -> sqlx::Result<Option<&'static str>> {
    if change.kind != "history_work" {
        return Ok(None);
    }
    if !eligible {
        return Ok(Some("history_work_no_longer_eligible"));
    }
    let covered: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_need n
          JOIN insights_research_demand d USING(need_ref)
          WHERE n.profile_ref=$1 AND n.policy_revision=$2 AND n.last_change IS DISTINCT FROM $3
            AND n.lane='A' AND n.question_key IN ('conclusion','construction')
            AND n.state NOT IN ('cancelled','superseded')
            AND d.source_kind='auto' AND d.state='active')",
    )
    .bind(profile)
    .bind(revision)
    .bind(change.id)
    .fetch_one(conn)
    .await?;
    Ok(covered.then_some("history_work_already_covered"))
}

async fn process_comments(
    tx: &mut Transaction<'_, Postgres>,
    change: &Change,
    profile: Uuid,
    revision: i32,
    operating: bool,
    comment_only: bool,
    discover: bool,
) -> sqlx::Result<()> {
    if operating && comment_only && change.kind != "evidence_context" {
        comment::process(tx, change, profile, revision).await?;
        if matches!(change.kind.as_str(), "comment" | "restriction")
            || (discover && change.kind == "comment_discovered")
        {
            related_comments(tx, change, profile, Some(&change.target)).await?;
        }
        if discover && change.kind=="comment_discovered" && !sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT FROM insights_research_change WHERE domain_ref=$1 AND work_ref=$2
                AND change_ref<>$3 AND source_kind='comment_discovered' AND state IN ('received','retry'))",
        ).bind(change.domain).bind(change.work).bind(change.id).fetch_one(&mut **tx).await?
        {
            discover_comments(tx,change,profile).await?;
        }
    } else if operating
        && matches!(
            change.kind.as_str(),
            "profile" | "usage" | "material" | "policy" | "reconcile"
        )
    {
        if discover && matches!(change.kind.as_str(), "profile" | "usage") {
            discover_comments(tx, change, profile).await?;
        }
        if matches!(change.kind.as_str(), "usage" | "material" | "policy") {
            related_comments(tx, change, profile, None).await?;
        }
    } else if !operating
        && matches!(
            change.kind.as_str(),
            "usage" | "policy" | "profile" | "reconcile"
        )
    {
        revoke(tx, profile, change.id, Some("B")).await?;
    }
    Ok(())
}

async fn discover_comments(
    conn: &mut PgConnection,
    change: &Change,
    profile: Uuid,
) -> sqlx::Result<()> {
    sqlx::query(include_str!("schedule/comment_events.sql"))
        .bind(change.domain)
        .bind(change.work)
        .bind(profile)
        .execute(conn)
        .await?;
    Ok(())
}

async fn inspect(db: &Database, change: &Change) -> sqlx::Result<()> {
    let outcome = write::worker_recheck(
        db,
        change.id,
        &SourceChange {
            event_key: format!("schedule-inspect:{}", change.id),
            actor_ref: Uuid::nil(),
            domain_ref: change.domain,
            content_public_ref: change.work,
            stable_key: (!change.target.is_empty()).then(|| change.target.clone()),
            evidence_ref: None,
            source_version: None,
            kind: SourceChangeKind::Inspect,
        },
    )
    .await?;
    if let Some(error) = outcome.error {
        return Err(sqlx::Error::Protocol(error.into()));
    }
    Ok(())
}

async fn revoke(
    conn: &mut PgConnection,
    profile: Uuid,
    change: Uuid,
    lane: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query(include_str!("schedule/revoke_needs.sql"))
        .bind(profile)
        .bind(change)
        .bind(lane)
        .execute(&mut *conn)
        .await?;
    if lane.is_none() {
        sqlx::query(
            "UPDATE insights_research_request SET status='blocked',ended_at=scope_001_now(),reason='scope_changed'
             WHERE profile_ref=$1 AND status='pending' AND NOT historical
               AND EXISTS(SELECT FROM insights_research_demand d WHERE d.request_ref=insights_research_request.request_ref)",
        ).bind(profile).execute(conn).await?;
    }
    Ok(())
}

async fn related_comments(
    conn: &mut PgConnection,
    change: &Change,
    profile: Uuid,
    parent: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query(include_str!("schedule/related_comments.sql"))
        .bind(change.id)
        .bind(change.domain)
        .bind(change.work)
        .bind(profile)
        .bind(parent)
        .bind(change.kind == "restriction")
        .execute(conn)
        .await?;
    Ok(())
}
