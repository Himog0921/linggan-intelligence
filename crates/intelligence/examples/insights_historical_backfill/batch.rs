use linggan_intelligence::insights::research::{channel_b, schedule};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::{
    ADHD, Result, TAG,
    manifest::{self, Group, Manifest},
};

pub(super) async fn apply(db: &Database, manifest: &Manifest, actor: Uuid) -> Result<Value> {
    let before = totals(db).await?;
    let mut scope = db.pool().begin().await?;
    let version = manifest.version();
    let record = authorize_batch(db, &mut scope, manifest, actor, &version).await?;
    let revision: Option<i32> = sqlx::query_scalar(
        "SELECT p.revision FROM insights_research_policy_revision p
        JOIN observation_domain d USING(domain_ref)
        WHERE p.domain_ref=$1 AND d.status='active' AND p.read_enabled
          AND p.purpose='operating' AND NOT p.dispatch_enabled
          AND NOT EXISTS(SELECT FROM insights_research_policy_revision n
                          WHERE n.domain_ref=p.domain_ref AND n.revision>p.revision)
          AND NOT EXISTS(SELECT FROM insights_research_enabled_scope WHERE enabled)",
    )
    .bind(ADHD)
    .fetch_optional(&mut *scope)
    .await?;
    let Some(revision) = revision else {
        return Err("维护窗口要求所有常驻研究范围关闭，且 ADHD 当前策略允许经营复用".into());
    };
    let enabled = sqlx::query(
        "INSERT INTO insights_research_enabled_scope AS s(domain_ref,policy_revision,enabled)
         VALUES($1,$2,true) ON CONFLICT(domain_ref) DO UPDATE
         SET policy_revision=excluded.policy_revision,enabled=true,enabled_at=scope_001_now()
         WHERE NOT s.enabled",
    )
    .bind(ADHD)
    .bind(revision)
    .execute(&mut *scope)
    .await?;
    if enabled.rows_affected() != 1 {
        return Err("ADHD 回填范围未启用".into());
    }
    sqlx::query(
        "INSERT INTO insights_research_checkpoint(source_kind,scope_key,position,gap)
         VALUES($1,$2,$3,'running') ON CONFLICT(source_kind,scope_key) DO UPDATE SET gap='running'",
    )
    .bind(TAG)
    .bind(manifest.batch_ref.to_string())
    .bind(record)
    .execute(&mut *scope)
    .await?;
    let staged = stage(&mut scope, manifest, &version).await?;
    scope.commit().await?;

    let outcome = async {
        let consumed = consume(db, manifest, &version).await?;
        let after = totals(db).await?;
        let output = json!({
            "batch_ref":manifest.batch_ref,"actor_ref":actor,"domain_ref":ADHD,
            "new_changes":staged,"applied_changes":consumed.0,"legacy_imports":consumed.1,
            "before":before,"after":after,"works":report(db, manifest, &version).await?,
        });
        if before.invocations != after.invocations || before.ai_batches != after.ai_batches {
            eprintln!("{}", serde_json::to_string(&output)?);
            return Err("维护窗口内 AI 调用或任务数变化，需核对执行器和调用账本".into());
        }
        Ok(output)
    }
    .await;
    stop(db, manifest, actor, outcome.is_ok()).await?;
    outcome
}

pub(super) async fn enqueue(db: &Database, manifest: &Manifest, actor: Uuid) -> Result<Value> {
    if manifest.first {
        return Err("首批必须在维护窗口执行并对账".into());
    }
    let mut tx = db.pool().begin().await?;
    let version = manifest.version();
    let record = authorize_batch(db, &mut tx, manifest, actor, &version).await?;
    let ready: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_active_scope WHERE domain_ref=$1 AND purpose='operating')
           AND NOT EXISTS(SELECT FROM insights_research_enabled_scope WHERE enabled AND domain_ref<>$1)
           AND EXISTS(SELECT FROM insights_research_checkpoint WHERE source_kind=$2 AND gap='completed'
                      AND position::jsonb->'manifest'->>'first'='true')
           AND EXISTS(SELECT FROM linggan_ai_control WHERE scope_key='task:content_understanding' AND NOT enabled)",
    ).bind(ADHD).bind(TAG).fetch_one(&mut *tx).await?;
    if !ready {
        return Err("续批要求首批已对账、仅 ADHD 持续复用已启用且旧 L1 任务关闭".into());
    }
    let staged = stage(&mut tx, manifest, &version).await?;
    sqlx::query(
        "INSERT INTO insights_research_checkpoint(source_kind,scope_key,position,gap)
         VALUES($1,$2,$3,'queued') ON CONFLICT(source_kind,scope_key) DO NOTHING",
    )
    .bind(TAG)
    .bind(manifest.batch_ref.to_string())
    .bind(record)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(
        json!({"batch_ref":manifest.batch_ref,"actor_ref":actor,"domain_ref":ADHD,"new_changes":staged}),
    )
}

pub(super) async fn inspect(db: &Database, manifest: &Manifest) -> Result<Value> {
    let state: Option<String> = sqlx::query_scalar(
        "SELECT gap FROM insights_research_checkpoint WHERE source_kind=$1 AND scope_key=$2",
    )
    .bind(TAG)
    .bind(manifest.batch_ref.to_string())
    .fetch_optional(db.pool())
    .await?;
    let version = manifest.version();
    Ok(json!({
        "batch_ref":manifest.batch_ref,"domain_ref":ADHD,"registration_state":state,
        "works":report(db, manifest, &version).await?,
    }))
}

async fn authorize_batch(
    db: &Database,
    conn: &mut PgConnection,
    manifest: &Manifest,
    actor: Uuid,
    version: &str,
) -> Result<String> {
    check_actor(conn, actor).await?;
    let stored: Option<String> = sqlx::query_scalar(
        "SELECT position FROM insights_research_checkpoint WHERE source_kind=$1 AND scope_key=$2",
    )
    .bind(TAG)
    .bind(manifest.batch_ref.to_string())
    .fetch_optional(&mut *conn)
    .await?;
    let record = serde_json::to_string(&json!({"actor_ref":actor,"manifest":manifest}))?;
    if stored.as_ref().is_some_and(|stored| stored != &record) {
        return Err("此批次的清单或授权人和已登记内容不一致".into());
    }
    let other_batch: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_checkpoint WHERE source_kind=$1 AND scope_key<>$2)",
    ).bind(TAG).bind(manifest.batch_ref.to_string()).fetch_one(&mut *conn).await?;
    if stored.is_none() && other_batch == manifest.first {
        return Err("首次用首批清单，续批用下一批清单".into());
    }
    let prior_profiles: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT profile_ref FROM insights_research_change
         WHERE domain_ref=$1 AND event_version<>$2 AND profile_ref=ANY($3)
           AND ((source_kind='profile' AND starts_with(event_version,'d3-history.v1:'))
             OR (source_kind='history_work' AND starts_with(event_version,'history-work.v1:')))",
    )
    .bind(ADHD)
    .bind(version)
    .bind(profiles(manifest))
    .fetch_all(&mut *conn)
    .await?;
    if !prior_profiles.is_empty() {
        return Err(format!("作品已属于别的回填批次：{prior_profiles:?}").into());
    }
    if stored.is_none() {
        verify_selection(db, manifest).await?;
    }
    Ok(record)
}

async fn verify_selection(db: &Database, manifest: &Manifest) -> Result<()> {
    let candidates = manifest::inventory(db, Some(&profiles(manifest))).await?;
    for entry in &manifest.works {
        let eligible = candidates
            .iter()
            .find(|candidate| {
                entry.profile_ref == candidate.profile_ref && entry.work_ref == candidate.work_ref
            })
            .is_some_and(|candidate| match entry.group {
                Group::OldCard => candidate.has_old_card,
                Group::NoOldCard => !candidate.has_old_card,
                Group::MultiRound => entry.comment_refs == candidate.comment_refs,
            });
        if !eligible {
            return Err(format!("档案已不符合清单，请重新盘点：{}", entry.profile_ref).into());
        }
    }
    Ok(())
}

pub(super) async fn check_actor(conn: &mut PgConnection, actor: Uuid) -> Result<()> {
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM linggan_ops_member WHERE member_ref=$1 AND state='active' AND role='admin')",
    ).bind(actor).fetch_one(conn).await?;
    if !allowed {
        return Err("需要数据库中已启用的管理员身份".into());
    }
    Ok(())
}

async fn stage(conn: &mut PgConnection, manifest: &Manifest, version: &str) -> Result<u64> {
    let work = sqlx::query(
        "INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
         SELECT 'profile',p.profile_ref::text,$3,p.domain_ref,p.subject_ref,p.profile_ref
         FROM insights_note_semantic_profile p
         JOIN insights_external_scope x ON x.domain_ref=p.domain_ref AND x.content_public_ref=p.subject_ref
         JOIN insights_semantic_evaluation f USING(evaluation_ref)
         WHERE p.domain_ref=$1 AND p.profile_ref=ANY($2) AND p.visible AND p.source_kind='external_material'
           AND x.role='primary' AND f.facts->>'channel_a_auto'='true'
         ON CONFLICT DO NOTHING",
    ).bind(ADHD).bind(profiles(manifest)).bind(version).execute(&mut *conn).await?;
    let mut comments = 0;
    for entry in manifest
        .works
        .iter()
        .filter(|entry| !entry.comment_refs.is_empty())
    {
        comments += sqlx::query(
            "INSERT INTO insights_research_change(source_kind,source_key,event_version,
                    domain_ref,work_ref,profile_ref,target_key,occurred_at)
             SELECT 'comment_discovered',c.content_public_ref::text,$4 || ':' || c.material_ref::text,
                    $1,c.content_public_ref,p.profile_ref,c.comment_external_id,
                    to_timestamp(c.published_at_epoch_ms::numeric/1000)
             FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
             JOIN insights_note_semantic_profile p ON p.domain_ref=$1 AND p.subject_ref=c.content_public_ref
             JOIN insights_research_change ch ON ch.profile_ref=p.profile_ref AND ch.event_version=$4
               AND ch.domain_ref=p.domain_ref AND ch.source_kind='profile'
             WHERE p.profile_ref=$2 AND c.material_ref=ANY($3) AND p.visible AND p.source_kind='external_material'
             ON CONFLICT DO NOTHING",
        ).bind(ADHD).bind(entry.profile_ref).bind(&entry.comment_refs).bind(version)
            .execute(&mut *conn).await?.rows_affected();
    }
    let staged: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM insights_research_change WHERE domain_ref=$1 AND profile_ref=ANY($2)
         AND (event_version=$3 OR starts_with(event_version,$3||':'))",
    )
    .bind(ADHD)
    .bind(profiles(manifest))
    .bind(version)
    .fetch_one(&mut *conn)
    .await?;
    let expected: usize = manifest
        .works
        .iter()
        .map(|entry| 1 + entry.comment_refs.len())
        .sum();
    if usize::try_from(staged)? != expected {
        return Err("实际入队范围与已批准清单不一致".into());
    }
    Ok(work.rows_affected() + comments)
}

async fn consume(db: &Database, manifest: &Manifest, version: &str) -> Result<(usize, usize)> {
    let ids = profiles(manifest);
    let mut counts = (0, 0);
    for _ in 0..32 {
        let changes = schedule::tick_profiles(db, ADHD, &ids).await?;
        let legacy = channel_b::tick_profiles(db, ADHD, &ids).await?;
        counts.0 += changes;
        counts.1 += legacy;
        let due: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM insights_research_change WHERE domain_ref=$1 AND profile_ref=ANY($2)
               AND state IN ('received','retry') AND (next_check_at IS NULL OR next_check_at<=scope_001_now()))",
        ).bind(ADHD).bind(&ids).fetch_one(db.pool()).await?;
        if !due && legacy == 0 {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM insights_research_change WHERE domain_ref=$1 AND profile_ref=ANY($2)
                 AND (event_version=$3 OR starts_with(event_version,$3||':')) AND state IN ('received','retry')",
            ).bind(ADHD).bind(&ids).bind(version).fetch_one(db.pool()).await?;
            if waiting != 0 {
                let rows = report(db, manifest, version).await?;
                eprintln!("{}", serde_json::to_string(&rows)?);
                return Err(format!("仍有 {waiting} 项待重试，按同一清单继续运行").into());
            }
            return Ok(counts);
        }
    }
    Err("已到本次处理轮数上限，按同一清单继续运行".into())
}

pub(super) async fn stop(
    db: &Database,
    manifest: &Manifest,
    actor: Uuid,
    completed: bool,
) -> Result<bool> {
    let mut tx = db.pool().begin().await?;
    check_actor(&mut tx, actor).await?;
    let batch = sqlx::query(
        "UPDATE insights_research_checkpoint SET gap=$3,
              last_success=CASE WHEN $3='completed' THEN scope_001_now() ELSE last_success END
         WHERE source_kind=$1 AND scope_key=$2 AND gap='running'",
    )
    .bind(TAG)
    .bind(manifest.batch_ref.to_string())
    .bind(if completed {
        "completed"
    } else {
        "interrupted"
    })
    .execute(&mut *tx)
    .await?;
    if batch.rows_affected() == 0 {
        return Ok(false);
    }
    let scope = sqlx::query(
        "UPDATE insights_research_enabled_scope SET enabled=false WHERE domain_ref=$1 AND enabled",
    )
    .bind(ADHD)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(scope.rows_affected() == 1)
}

fn profiles(manifest: &Manifest) -> Vec<Uuid> {
    manifest
        .works
        .iter()
        .map(|entry| entry.profile_ref)
        .collect()
}

#[derive(serde::Serialize)]
struct Totals {
    invocations: i64,
    ai_batches: i64,
    research_revisions: i64,
    accepted_comment_targets: i64,
}

async fn totals(db: &Database) -> Result<Totals> {
    let row = sqlx::query(
        "SELECT (SELECT count(*) FROM linggan_model_invocation) AS invocations,
                (SELECT count(*) FROM linggan_ai_batch) AS ai_batches,
                (SELECT count(*) FROM insights_research_revision) AS research_revisions,
                (SELECT count(*) FROM insights_comment_b_unit_target WHERE state='accepted') AS accepted_comment_targets",
    ).fetch_one(db.pool()).await?;
    Ok(Totals {
        invocations: row.try_get("invocations")?,
        ai_batches: row.try_get("ai_batches")?,
        research_revisions: row.try_get("research_revisions")?,
        accepted_comment_targets: row.try_get("accepted_comment_targets")?,
    })
}

async fn report(db: &Database, manifest: &Manifest, version: &str) -> Result<Vec<Value>> {
    let result = sqlx::query_scalar(include_str!("report.sql"))
        .bind(ADHD)
        .bind(profiles(manifest))
        .bind(version)
        .fetch_all(db.pool())
        .await?;
    Ok(result)
}
