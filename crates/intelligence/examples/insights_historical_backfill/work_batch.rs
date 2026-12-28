use std::collections::HashSet;

use linggan_intelligence::insights::research::schedule;
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::{ADHD, Result, batch};

const TAG: &str = "history-work.v1";
const LIMIT: usize = 30;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Work {
    profile_ref: Uuid,
    work_ref: Uuid,
}

struct Candidate {
    work: Work,
    components: i64,
    registered: bool,
}

impl Candidate {
    fn uncovered(&self) -> bool {
        self.components == 0 && !self.registered
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WorkBatch {
    schema: String,
    batch_ref: Uuid,
    domain_ref: Uuid,
    works: Vec<Work>,
}

impl WorkBatch {
    pub(super) fn read(path: &str) -> Result<Self> {
        let manifest: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<()> {
        let profiles: HashSet<_> = self.works.iter().map(|work| work.profile_ref).collect();
        let works: HashSet<_> = self.works.iter().map(|work| work.work_ref).collect();
        if self.schema != TAG
            || self.domain_ref != ADHD
            || self.batch_ref.is_nil()
            || !(1..=LIMIT).contains(&self.works.len())
            || profiles.len() != self.works.len()
            || works.len() != self.works.len()
        {
            return Err("原作批次版本、领域、作品数或去重校验失败".into());
        }
        Ok(())
    }

    fn version(&self) -> String {
        format!("{TAG}:{}", self.batch_ref)
    }
}

async fn candidates(conn: &mut PgConnection, profiles: Option<&[Uuid]>) -> Result<Vec<Candidate>> {
    sqlx::query(include_str!("work_inventory.sql"))
        .bind(ADHD)
        .bind(profiles)
        .fetch_all(conn)
        .await?
        .into_iter()
        .map(|row| {
            Ok(Candidate {
                work: Work {
                    profile_ref: row.try_get("profile_ref")?,
                    work_ref: row.try_get("work_ref")?,
                },
                components: row.try_get("component_count")?,
                registered: row.try_get("registered")?,
            })
        })
        .collect()
}

async fn read_candidates(db: &Database) -> Result<Vec<Candidate>> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_active_scope WHERE domain_ref=$1 AND purpose='operating')",
    )
    .bind(ADHD)
    .fetch_one(&mut *tx)
    .await?;
    if !active {
        return Err("ADHD 当前经营复用范围未启用".into());
    }
    let rows = candidates(&mut tx, None).await?;
    tx.commit().await?;
    Ok(rows)
}

pub(super) async fn inventory(db: &Database) -> Result<Value> {
    let rows = read_candidates(db).await?;
    Ok(summary(&rows))
}

fn summary(rows: &[Candidate]) -> Value {
    json!({
        "domain_ref": ADHD,
        "eligible": rows.len(),
        "already_registered": rows.iter().filter(|row| row.registered).count(),
        "fully_covered": rows.iter().filter(|row| row.components == 2).count(),
        "partial_coverage": rows.iter().filter(|row| row.components == 1).count(),
        "registered_without_current_coverage": rows.iter().filter(|row| row.registered && row.components == 0).count(),
        "uncovered": rows.iter().filter(|row| row.uncovered()).count(),
    })
}

pub(super) async fn plan(db: &Database) -> Result<Value> {
    let rows = read_candidates(db).await?;
    let batches = plan_batches(&rows);
    for manifest in &batches {
        manifest.validate()?;
    }
    Ok(json!({"inventory":summary(&rows),"batches":batches}))
}

fn plan_batches(rows: &[Candidate]) -> Vec<WorkBatch> {
    let works: Vec<_> = rows
        .iter()
        .filter(|row| row.uncovered())
        .map(|row| row.work.clone())
        .collect();
    works
        .chunks(LIMIT)
        .map(|batch| WorkBatch {
            schema: TAG.into(),
            batch_ref: Uuid::new_v4(),
            domain_ref: ADHD,
            works: batch.to_vec(),
        })
        .collect()
}

pub(super) fn check_media_root() -> Result<()> {
    let root = std::env::var_os("LINGGAN_LOCAL_MEDIA_ROOT")
        .map(std::path::PathBuf::from)
        .ok_or("请配置 LINGGAN_LOCAL_MEDIA_ROOT 后再复核原作材料")?;
    if !root.is_absolute() || std::fs::read_dir(root).is_err() {
        return Err("LINGGAN_LOCAL_MEDIA_ROOT 须为可读的本机绝对目录".into());
    }
    Ok(())
}

pub(super) async fn preview(db: &Database, manifest: &WorkBatch) -> Result<Value> {
    let works: Vec<_> = manifest.works.iter().map(|work| work.work_ref).collect();
    Ok(json!({
        "manifest":manifest,
        "core":schedule::preview_historical_core(db, ADHD, &works).await?,
    }))
}

pub(super) async fn apply(db: &Database, manifest: &WorkBatch, actor: Uuid) -> Result<Value> {
    let before = counters(db).await?;
    let version = manifest.version();
    let (staged, refs) = stage(db, manifest, actor, &version).await?;
    let applied = schedule::tick_changes(db, ADHD, &refs).await?;
    let after = counters(db).await?;
    let rows: Vec<Value> = sqlx::query_scalar(include_str!("work_results.sql"))
        .bind(ADHD)
        .bind(&version)
        .fetch_all(db.pool())
        .await?;
    let prior_failed_components = rows
        .iter()
        .filter_map(|row| row["components"].as_array())
        .flatten()
        .filter(|component| verified_prior_failure(component))
        .count();
    let output = json!({
        "domain_ref":ADHD, "batch_ref":manifest.batch_ref,"actor_ref":actor,
        "new_changes":staged,"applied_changes":applied,"prior_failed_components":prior_failed_components,
        "before":before,"after":after,"works":rows,
    });
    if before != after {
        eprintln!("{}", serde_json::to_string(&output)?);
        return Err("原作批次期间派发、调用、采集或评论需求计数变化".into());
    }
    if rows.len() != manifest.works.len() || rows.iter().any(|row| !resolved(row)) {
        eprintln!("{}", serde_json::to_string(&output)?);
        return Err("原作批次尚未核对完成，请检查已登记状态并使用同一份清单续跑".into());
    }
    sqlx::query(
        "UPDATE insights_research_checkpoint SET gap='completed',last_success=scope_001_now()
         WHERE source_kind=$1 AND scope_key=$2 AND gap='queued'",
    )
    .bind(TAG)
    .bind(manifest.batch_ref.to_string())
    .execute(db.pool())
    .await?;
    Ok(output)
}

fn resolved(row: &Value) -> bool {
    if row["state"] != "applied" {
        return false;
    }
    let Some(components) = row["components"].as_array() else {
        return false;
    };
    components.len() == 2
        && components[0]["component"] == "conclusion"
        && components[1]["component"] == "construction"
        && components.iter().all(|component| {
            matches!(
                component["state"].as_str(),
                Some("reused" | "available" | "partial" | "waiting" | "joined")
            ) || verified_prior_failure(component)
        })
}

fn verified_prior_failure(component: &Value) -> bool {
    let producer = match (component["state"].as_str(), component["reason"].as_str()) {
        (Some("failed"), Some("core_attempt_finished")) => "core",
        (Some("failed"), Some("deep_attempt_finished")) => "deep",
        _ => return false,
    };
    let Some(bindings) = component["bindings"].as_array() else {
        return false;
    };
    let mut matching = false;
    for binding in bindings
        .iter()
        .filter(|binding| binding["disposition"] == "failed")
    {
        let proof = &binding["prior_failure"];
        if !proof.is_object() {
            return false;
        }
        matching |= proof["producer"] == producer;
    }
    matching
}

async fn stage(
    db: &Database,
    manifest: &WorkBatch,
    actor: Uuid,
    version: &str,
) -> Result<(u64, Vec<Uuid>)> {
    let mut tx = db.pool().begin().await?;
    batch::check_actor(&mut tx, actor).await?;
    let prior_actor: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_checkpoint
         WHERE source_kind='d3-history.v1' AND gap='completed'
           AND position::jsonb->>'actor_ref'=$1::uuid::text)",
    )
    .bind(actor)
    .fetch_one(&mut *tx)
    .await?;
    if !prior_actor {
        return Err("原作历史补齐须沿用已完成历史批次的管理员身份".into());
    }

    let ready: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT FROM insights_research_active_scope s
           JOIN insights_research_policy_revision p
             ON p.domain_ref=s.domain_ref AND p.revision=s.policy_revision
           WHERE s.domain_ref=$1 AND s.purpose='operating' AND NOT p.dispatch_enabled
         ) AND NOT EXISTS(SELECT FROM insights_research_dispatch_active_scope)
           AND 4=(SELECT count(*) FROM linggan_ai_control WHERE NOT enabled AND scope_key IN (
             'task:content_understanding','task:content_understanding_deep',
             'task:comment_understanding','task:topic_research'))",
    )
    .bind(ADHD)
    .fetch_one(&mut *tx)
    .await?;
    if !ready {
        return Err("维护窗口要求 ADHD 经营复用开启，研究派发及四项 AI 研究任务关闭".into());
    }

    let batch_key = manifest.batch_ref.to_string();
    let record = serde_json::to_string(&json!({"actor_ref":actor,"manifest":manifest}))?;
    let stored: Option<String> = sqlx::query_scalar(
        "SELECT position FROM insights_research_checkpoint WHERE source_kind=$1 AND scope_key=$2",
    )
    .bind(TAG)
    .bind(&batch_key)
    .fetch_optional(&mut *tx)
    .await?;
    let mut staged = 0;
    if let Some(stored) = stored {
        if stored != record {
            return Err("原作批次与已登记的清单或授权人不一致".into());
        }
    } else {
        let incomplete: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM insights_research_checkpoint WHERE source_kind=$1 AND gap='queued')",
        )
        .bind(TAG)
        .fetch_one(&mut *tx)
        .await?;
        if incomplete {
            return Err("需先完成已经登记的原作批次".into());
        }
        let profiles: Vec<_> = manifest.works.iter().map(|work| work.profile_ref).collect();
        let current = candidates(&mut tx, Some(&profiles)).await?;
        if manifest.works.iter().any(|work| {
            !current
                .iter()
                .any(|row| row.work == *work && row.uncovered())
        }) {
            return Err("有作品已覆盖、曾登记或已不再合格，请重新盘点".into());
        }
        staged = sqlx::query(
            "INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
             SELECT 'history_work',p.profile_ref::text,$3,p.domain_ref,p.subject_ref,p.profile_ref
             FROM insights_note_semantic_profile p WHERE p.domain_ref=$1 AND p.profile_ref=ANY($2)",
        )
        .bind(ADHD)
        .bind(profiles)
        .bind(version)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        sqlx::query(
            "INSERT INTO insights_research_checkpoint(source_kind,scope_key,position,gap) VALUES($1,$2,$3,'queued')",
        )
        .bind(TAG)
        .bind(&batch_key)
        .bind(record)
        .execute(&mut *tx)
        .await?;
    }
    let refs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT change_ref FROM insights_research_change
         WHERE domain_ref=$1 AND source_kind='history_work' AND event_version=$2",
    )
    .bind(ADHD)
    .bind(version)
    .fetch_all(&mut *tx)
    .await?;
    if refs.len() != manifest.works.len() {
        return Err("原作批次的变更登记与清单数量不一致".into());
    }
    tx.commit().await?;
    Ok((staged, refs))
}

pub(super) async fn counters(db: &Database) -> Result<Value> {
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object(
          'model_invocations',(SELECT count(*) FROM linggan_model_invocation),
          'ai_batches',(SELECT count(*) FROM linggan_ai_batch),
          'ai_items',(SELECT count(*) FROM linggan_ai_batch_item),
          'dispatch_jobs',(SELECT count(*) FROM insights_research_dispatch_job),
          'work_task_jobs',(SELECT count(*) FROM insights_research_work_task_job),
          'dispatch_reservations',(SELECT count(*) FROM insights_research_dispatch_reservation),
          'dispatch_receipts',(SELECT count(*) FROM insights_research_dispatch_receipt),
          'collection_packages',(SELECT count(*) FROM linggan_runtime_capture_package),
          'collection_work_orders',(SELECT count(*) FROM collection_work_order),
          'comment_needs',(SELECT count(*) FROM insights_research_need WHERE lane='B'))",
    )
    .fetch_one(db.pool())
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(index: u128, registered: bool, components: i64) -> Candidate {
        Candidate {
            work: Work {
                profile_ref: Uuid::from_u128(index),
                work_ref: Uuid::from_u128(index + 100),
            },
            components,
            registered,
        }
    }

    #[test]
    fn both_distinct_components_must_finish_revalidation() {
        let mut row = json!({"state":"applied","components":[
            {"component":"conclusion","state":"reused"},
            {"component":"construction","state":"waiting"}
        ]});
        assert!(resolved(&row));
        row["components"][1]["state"] = json!("pending");
        assert!(!resolved(&row));
        row["components"][1]["state"] = json!("failed");
        assert!(!resolved(&row));
        row["components"][1]["state"] = json!("reused");
        row["components"][1]["component"] = json!("conclusion");
        assert!(!resolved(&row));
    }

    #[test]
    fn verifies_prior_failure_without_accepting_unknown_failures() {
        let mut component = json!({
            "state":"failed","reason":"core_attempt_finished","bindings":[{
                "disposition":"failed","prior_failure":{"producer":"core"}
            }]
        });
        assert!(verified_prior_failure(&component));
        component["reason"] = json!("deep_attempt_finished");
        assert!(!verified_prior_failure(&component));
        component["reason"] = json!("core_attempt_finished");
        component["bindings"].as_array_mut().unwrap().push(json!({
            "disposition":"failed","prior_failure":null
        }));
        assert!(!verified_prior_failure(&component));
    }

    #[test]
    fn selects_only_uncovered_works_and_keeps_short_tail() {
        let mut candidates = vec![
            candidate(1, false, 1),
            candidate(2, false, 2),
            candidate(3, true, 0),
        ];
        assert!(plan_batches(&candidates).is_empty());
        candidates.extend((4..=34).map(|index| candidate(index, false, 0)));
        let batches = plan_batches(&candidates);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].works.len(), 30);
        assert_eq!(batches[0].works[0], candidates[3].work);
        assert_eq!(batches[1].works, vec![candidates[33].work.clone()]);
        for candidate in &mut candidates[3..33] {
            candidate.registered = true;
        }
        let mut tail = plan_batches(&candidates).pop().unwrap();
        assert_eq!(tail.works, vec![candidates[33].work.clone()]);
        tail.works.push(tail.works[0].clone());
        assert!(tail.validate().is_err());
    }
}
