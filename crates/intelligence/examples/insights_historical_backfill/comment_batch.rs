use linggan_intelligence::insights::research::schedule::{
    self, HistoricalCommentApproval, HistoricalCommentKey,
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ADHD, Result, work_batch};

const CONTRACT: &str = "history-comment.v1";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    schema: String,
    batch_ref: Uuid,
    domain_ref: Uuid,
    featured: bool,
    targets: Vec<Target>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Target {
    work_ref: Uuid,
    target_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
}

impl Target {
    fn key(&self) -> HistoricalCommentKey {
        HistoricalCommentKey {
            work_ref: self.work_ref,
            target_key: self.target_key.clone(),
        }
    }
}

impl Batch {
    fn approvals(&self) -> Result<Vec<HistoricalCommentApproval>> {
        self.targets
            .iter()
            .map(|target| {
                Ok(HistoricalCommentApproval {
                    key: target.key(),
                    version: target.version.clone().ok_or("补扫清单缺少预览版本")?,
                })
            })
            .collect::<Result<_>>()
    }

    fn read(path: &str) -> Result<Self> {
        let batch: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        if batch.schema != CONTRACT || batch.domain_ref != ADHD || batch.batch_ref.is_nil() {
            return Err("历史评论清单版本、领域或批次编号无效".into());
        }
        Ok(batch)
    }
}

pub(super) async fn inventory(db: &Database, work: Uuid, after: Option<&str>) -> Result<Value> {
    let rows = schedule::inventory_historical_comments(db, ADHD, work, after).await?;
    Ok(json!({
        "work_ref":work,
        "last_target_key":rows.last().map(|row| row.key.target_key.as_str()),
        "targets":rows
    }))
}

pub(super) async fn preview(db: &Database, path: &str) -> Result<Value> {
    let manifest = Batch::read(path)?;
    let keys: Vec<_> = manifest.targets.iter().map(Target::key).collect();
    let targets = schedule::preview_historical_comments(db, ADHD, &keys).await?;
    let eligible_targets = targets
        .iter()
        .filter(|row| row.eligible_for_intake && row.featured == Some(manifest.featured))
        .map(|row| Target {
            work_ref: row.key.work_ref,
            target_key: row.key.target_key.clone(),
            version: row.version.clone(),
        })
        .collect();
    let waiting_targets: Vec<_> = targets
        .iter()
        .filter(|row| row.eligible_for_waiting_intake && row.featured == Some(manifest.featured))
        .map(|row| Target {
            work_ref: row.key.work_ref,
            target_key: row.key.target_key.clone(),
            version: row.version.clone(),
        })
        .collect();
    let intake_manifest = Batch {
        targets: eligible_targets,
        ..manifest
    };
    Ok(
        json!({"targets":targets,"intake_manifest":intake_manifest,"waiting_targets":waiting_targets}),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Window {
    Maintenance,
    ReconcileOrdinaryBusiness,
}

fn side_activity(
    before: &Value,
    after: &Value,
    registration: bool,
    window: Window,
) -> Result<bool> {
    let before = before.as_object().ok_or("历史评论批次起始计数无效")?;
    let after = after.as_object().ok_or("历史评论批次结束计数无效")?;
    Ok(before.len() != after.len()
        || before.iter().any(|(key, count)| {
            let Some(previous) = count.as_u64() else {
                return true;
            };
            let Some(current) = after.get(key).and_then(Value::as_u64) else {
                return true;
            };
            let locally_expected = registration && key == "comment_needs";
            let requires_external_reconciliation = window == Window::ReconcileOrdinaryBusiness
                && matches!(
                    key.as_str(),
                    "collection_packages" | "collection_work_orders" | "comment_needs"
                );
            if locally_expected || requires_external_reconciliation {
                current < previous
            } else {
                current != previous
            }
        }))
}

pub(super) async fn apply(db: &Database, path: &str, actor: Uuid, window: Window) -> Result<Value> {
    let manifest = Batch::read(path)?;
    let approvals = manifest.approvals()?;
    let before = work_batch::counters(db).await?;
    let targets = schedule::intake_historical_comments(
        db,
        ADHD,
        manifest.batch_ref,
        actor,
        manifest.featured,
        &approvals,
    )
    .await?;
    let after = work_batch::counters(db).await?;
    let reconciled = targets.iter().all(|target| {
        target.preview.coverage == "equivalent"
            && (!target.newly_enqueued && !target.resumed
                || target.change_state.as_deref() == Some("applied"))
    });
    let side_activity = side_activity(&before, &after, true, window)?;
    let result = json!({
        "domain_ref":ADHD,"batch_ref":manifest.batch_ref,"actor_ref":actor,
        "new_changes":targets.iter().filter(|target| target.newly_enqueued).count(),
        "resumed_changes":targets.iter().filter(|target| target.resumed).count(),
        "registered_waiting_for_parent":targets.iter().filter(|target| target.newly_enqueued
            && target.change_reason.as_deref()==Some("history_comment_waiting_for_parent")).count(),
        "before":before,"after":after,"targets":targets,
        "requires_activity_reconciliation":window==Window::ReconcileOrdinaryBusiness
    });
    if side_activity || !reconciled {
        eprintln!("{}", serde_json::to_string_pretty(&result)?);
        return Err("历史评论批次未通过对账，请核对变更状态和维护窗口活动".into());
    }
    Ok(result)
}

pub(super) async fn project(
    db: &Database,
    path: &str,
    actor: Uuid,
    window: Window,
) -> Result<Value> {
    let manifest = Batch::read(path)?;
    let approvals = manifest.approvals()?;
    let before = work_batch::counters(db).await?;
    let projected = schedule::project_historical_comments(
        db,
        ADHD,
        manifest.batch_ref,
        actor,
        manifest.featured,
        &approvals,
    )
    .await?;
    let after = work_batch::counters(db).await?;
    if side_activity(&before, &after, false, window)? {
        return Err("历史评论定向投影期间正式账目变化，请停止后续批次并对账".into());
    }
    Ok(
        json!({"domain_ref":ADHD,"batch_ref":manifest.batch_ref,"targets":approvals.len(),
              "newly_projected":projected,"before":before,"after":after,
              "requires_activity_reconciliation":window==Window::ReconcileOrdinaryBusiness}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_business_requires_an_explicit_reconciliation_window() {
        let before = json!({"collection_packages":1,"collection_work_orders":1,"comment_needs":1,
            "model_invocations":1,"dispatch_jobs":1});
        let ordinary = json!({"collection_packages":2,"collection_work_orders":2,"comment_needs":2,
            "model_invocations":1,"dispatch_jobs":1});
        let registration = json!({"collection_packages":1,"collection_work_orders":1,"comment_needs":2,
            "model_invocations":1,"dispatch_jobs":1});
        assert!(side_activity(&before, &ordinary, true, Window::Maintenance).unwrap());
        assert!(side_activity(&before, &registration, false, Window::Maintenance).unwrap());
        assert!(!side_activity(&before, &registration, true, Window::Maintenance).unwrap());
        for registration in [true, false] {
            assert!(
                !side_activity(
                    &before,
                    &ordinary,
                    registration,
                    Window::ReconcileOrdinaryBusiness
                )
                .unwrap()
            );
            for counter in [
                "collection_packages",
                "collection_work_orders",
                "comment_needs",
            ] {
                for value in [json!(0), json!(-1), json!("2"), Value::Null] {
                    let mut invalid = ordinary.clone();
                    invalid[counter] = value;
                    assert!(
                        side_activity(
                            &before,
                            &invalid,
                            registration,
                            Window::ReconcileOrdinaryBusiness
                        )
                        .unwrap()
                    );
                }
                let mut missing = ordinary.clone();
                missing.as_object_mut().unwrap().remove(counter);
                assert!(
                    side_activity(
                        &before,
                        &missing,
                        registration,
                        Window::ReconcileOrdinaryBusiness
                    )
                    .unwrap()
                );
            }
            for counter in ["model_invocations", "dispatch_jobs"] {
                let mut disallowed = ordinary.clone();
                disallowed[counter] = json!(2);
                assert!(
                    side_activity(
                        &before,
                        &disallowed,
                        registration,
                        Window::ReconcileOrdinaryBusiness
                    )
                    .unwrap()
                );
            }
        }
    }
}
