use super::receipts;
use linggan_evidence::incremental_comments;
use linggan_storage_postgres::Database;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

/// One tick observes all live receipts. It can start at most ten works and one per
/// authorized station. Missing capacity does not burn a technical retry.
pub async fn tick(db: &Database, domain: Option<Uuid>) -> Result<(), sqlx::Error> {
    let live: Vec<Uuid> = sqlx::query_scalar(
        "SELECT plan_ref FROM insights_comment_plan WHERE status IN ('queued','running')
         AND ($1::uuid IS NULL OR execution_domain_ref=$1) ORDER BY updated_at",
    )
    .bind(domain)
    .fetch_all(db.pool())
    .await?;
    for plan in live {
        let mut tx = db.pool().begin().await?;
        receipts::update(&mut tx, plan).await?;
        tx.commit().await?;
    }
    let unavailable = if linggan_evidence::selected_collection_run::configured() {
        Some("selected_collection_run")
    } else if !linggan_evidence::collection_governance_enabled() {
        Some("collection_governance_disabled")
    } else {
        None
    };
    // Record the common block in one pass, including the historical backlog.
    sqlx::query(
        "UPDATE insights_comment_plan p SET status='blocked',
        trigger_kind=CASE WHEN p.status IN ('satisfied','exhausted') THEN 'revisit' ELSE trigger_kind END,
        blocked_reason=coalesce($2,'authorization_missing'),updated_at=scope_001_now()
        WHERE p.status IN ('scheduled','retry_wait','satisfied','exhausted','blocked')
          AND p.next_attempt_at<=scope_001_now() AND ($1::uuid IS NULL OR $1=ANY(p.domain_refs))
          AND p.blocked_reason IS DISTINCT FROM coalesce($2,'authorization_missing')
          AND ($2::text IS NOT NULL OR NOT EXISTS (
            SELECT 1 FROM collection_comment_active_grant g
            WHERE g.domain_ref=ANY(p.domain_refs) AND ($1 IS NULL OR g.domain_ref=$1)
              AND (g.only_content_ref IS NULL OR g.only_content_ref=p.content_public_ref)))",
    )
    .bind(domain)
    .bind(unavailable)
    .execute(db.pool())
    .await?;
    if unavailable.is_some() {
        return Ok(());
    }
    let due: Vec<Uuid>=sqlx::query_scalar(
        "SELECT p.plan_ref FROM insights_comment_plan p
         WHERE p.status IN ('scheduled','blocked','satisfied','exhausted','retry_wait')
          AND p.next_attempt_at<=scope_001_now() AND EXISTS (
            SELECT 1 FROM collection_comment_active_grant g
            WHERE g.domain_ref=ANY(p.domain_refs) AND ($1::uuid IS NULL OR g.domain_ref=$1)
              AND (g.only_content_ref IS NULL OR g.only_content_ref=p.content_public_ref))
          AND NOT EXISTS (SELECT 1 FROM insights_dirty WHERE source_kind='external_material' AND subject_ref=p.content_public_ref)
         ORDER BY p.priority-least(5,floor(extract(epoch FROM scope_001_now()-p.due_at)/86400)),
            p.due_at,p.plan_ref LIMIT 10")
        .bind(domain).fetch_all(db.pool()).await?;
    for plan in due {
        let mut tx = db.pool().begin().await?;
        dispatch(&mut tx, plan, domain).await?;
        tx.commit().await?;
    }
    Ok(())
}

async fn dispatch(
    tx: &mut Transaction<'_, Postgres>,
    plan: Uuid,
    domain: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let Some(p) = sqlx::query(
        "SELECT * FROM insights_comment_plan WHERE plan_ref=$1
         AND status IN ('scheduled','blocked','satisfied','exhausted','retry_wait')
         AND next_attempt_at<=scope_001_now() FOR UPDATE SKIP LOCKED",
    )
    .bind(plan)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(());
    };
    let content: Uuid = p.get("content_public_ref");
    let grants = sqlx::query(
        "SELECT g.* FROM collection_comment_active_grant g
         JOIN insights_external_scope e USING(domain_ref)
         WHERE e.content_public_ref=$1 AND ($2::uuid IS NULL OR g.domain_ref=$2)
           AND (g.only_content_ref IS NULL OR g.only_content_ref=$1)
           AND g.domain_ref=ANY($3)
         ORDER BY e.role='primary' DESC,g.domain_ref",
    )
    .bind(content)
    .bind(domain)
    .bind(p.get::<Vec<Uuid>, _>("domain_refs"))
    .fetch_all(&mut **tx)
    .await?;
    let mut reason = "authorization_missing";
    let mut target: i32 = p.get("target_new_count");
    let recurring = matches!(p.get::<&str, _>("status"), "satisfied" | "exhausted")
        || (p.get::<&str, _>("status") == "blocked"
            && p.get::<i32, _>("retry_count") == 0
            && p.get::<&str, _>("trigger_kind") == "revisit");
    if recurring {
        target = super::target(p.get("observed_total"), p.get("sample_before"), true);
    }
    for g in grants {
        let scope: Uuid = g.get("domain_ref");
        let auth: Uuid = g.get("authorization_ref");
        let station: Uuid = g.get("station_ref");
        let bounded = target.min(g.get("max_new_per_run"));
        let inflight: Option<Uuid> = sqlx::query_scalar(
            "SELECT r.run_ref FROM collection_run r JOIN collection_run_work w USING(run_ref)
             WHERE r.domain_ref=$1 AND w.content_public_ref=$2 AND r.control_intent='running'
              AND r.phase='materials' AND r.comment_mode<>'none' AND w.gap_reason IS NULL
              AND NOT coalesce((w.checkpoint->>'commentsComplete')::boolean,false)
              AND NOT EXISTS (SELECT 1 FROM insights_comment_plan_attempt a
                WHERE a.collection_run_ref=r.run_ref AND a.plan_ref=$3)
             ORDER BY r.created_at LIMIT 1",
        )
        .bind(scope)
        .bind(content)
        .bind(plan)
        .fetch_optional(&mut **tx)
        .await?;
        let run = if let Some(r) = inflight {
            r
        } else {
            if let Some(blocked) = blocked_by(tx, &g, station, auth).await? {
                reason = blocked;
                continue;
            }
            incremental_comments::start(tx, scope, content, bounded, auth).await?
        };
        sqlx::query(
            "UPDATE insights_comment_plan SET status='queued',collection_run_ref=$2,execution_domain_ref=$3,
             blocked_reason=NULL,next_attempt_at=NULL,updated_at=scope_001_now(),
             trigger_kind=CASE WHEN $4 THEN 'revisit' ELSE trigger_kind END,
             signal_ref=CASE WHEN $4 THEN gen_random_uuid() ELSE signal_ref END,
             first_collected_count=NULL,target_new_count=$5 WHERE plan_ref=$1")
            .bind(plan).bind(run).bind(scope).bind(recurring).bind(bounded).execute(&mut **tx).await?;
        sqlx::query(
            "INSERT INTO insights_comment_plan_attempt(plan_ref,collection_run_ref,station_ref,reused,
             trigger_kind,signal_ref,target_new_count,baseline_ids,sample_before,hook_before,
             before_evaluation_ref,last_checked_at)
             SELECT plan_ref,collection_run_ref,$2,$3,trigger_kind,signal_ref,target_new_count,
              ARRAY(SELECT f.comment_external_id FROM linggan_material_comment_first_admission f
                    WHERE f.content_public_ref=p.content_public_ref ORDER BY f.comment_external_id),
              sample_before,hook_before,before_evaluation_ref,coalesce(last_checked_at,
                (SELECT max(k.accepted_at) FROM linggan_material_comment_first_admission f
                JOIN linggan_runtime_capture_package k ON k.package_ref=f.first_package_ref
                WHERE f.content_public_ref=p.content_public_ref))
             FROM insights_comment_plan p WHERE plan_ref=$1")
            .bind(plan).bind(inflight.is_none().then_some(station)).bind(inflight.is_some()).execute(&mut **tx).await?;
        return Ok(());
    }
    sqlx::query(
        "UPDATE insights_comment_plan SET status='blocked',blocked_reason=$2,updated_at=scope_001_now(),
         next_attempt_at=scope_001_now()+interval '5 minutes',
         trigger_kind=CASE WHEN $3 THEN 'revisit' ELSE trigger_kind END WHERE plan_ref=$1")
        .bind(plan).bind(reason).bind(recurring).execute(&mut **tx).await?;
    Ok(())
}

async fn blocked_by(
    tx: &mut Transaction<'_, Postgres>,
    g: &sqlx::postgres::PgRow,
    station: Uuid,
    auth: Uuid,
) -> Result<Option<&'static str>, sqlx::Error> {
    let budget = sqlx::query(include_str!("capacity.sql"))
        .bind(station)
        .bind(auth)
        .bind(g.get::<Uuid, _>("domain_ref"))
        .fetch_one(&mut **tx)
        .await?;
    if budget.get::<bool, _>("busy") {
        return Ok(Some("station_busy"));
    }
    if budget.get::<i64, _>("today") >= i64::from(g.get::<i32, _>("daily_run_limit"))
        || g.get::<Option<i32>, _>("total_run_limit")
            .is_some_and(|limit| budget.get::<i64, _>("all_runs") >= i64::from(limit))
    {
        return Ok(Some("comment_run_budget"));
    }
    incremental_comments::capacity_block(tx, station).await
}
