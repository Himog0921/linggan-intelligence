use crate::{
    ai_foundation::{
        comment_understanding::{TargetFrame, target_alias},
        transport::ResponseSchema,
    },
    comment_cleaning::clean,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Acquire, PgConnection, Postgres, Row, Transaction, postgres::PgRow};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::{
    super::dispatch::{self, Job, Receipt, ReceiptState},
    PAGE_SIZE, Scope,
    current::{authorized_in, observe_production_in},
    packet::{Stage, Target},
    plan_in, reader_assets, register_in, reuse,
    store::{self, TargetResult},
    validate,
};

const ORIGIN: &str = "production";

/// Apply completed receipts and submit only currently approved reader gaps.
pub async fn dispatch_tick(db: &Database, domain: Option<Uuid>) -> sqlx::Result<usize> {
    let completed = settle(db, domain).await?;
    for stage in [Stage::Comment, Stage::Discovery] {
        let mut tx = db.pool().begin().await?;
        let scope = Scope {
            domain,
            profiles: None,
        };
        for unit in plan_in(&mut tx, scope, stage, ORIGIN).await? {
            for unit in filter_contacts(&mut tx, stage, unit).await? {
                let mut item = tx.begin().await?;
                let id = register_in(&mut item, &unit, ORIGIN).await?;
                if !unit.fits {
                    store::finish_unit_in(&mut item, id, Some("input_over_limit")).await?;
                    item.commit().await?;
                    continue;
                }
                let need = &unit.targets[0].need;
                let request = unit.request;
                let sources: Vec<_> = unit.targets.iter().map(|target| {
                    let need = &target.need;
                    json!({"needRef": need.id, "sourceRef": need.source, "parentSourceRef": need.parent_source()})
                }).collect();
                let job = Job {
                    job_ref: id,
                    lane: stage.dispatch_lane(),
                    domain: need.domain,
                    work: need.work,
                    policy_revision: i64::from(need.policy_revision),
                    fingerprint: unit.fingerprint,
                    method: stage.method().into(),
                    system: request.system.into(),
                    prompt: format!("{}\n\n{}", request.instruction, request.payload),
                    schema: ResponseSchema {
                        name: match stage {
                            Stage::Comment => "insights_comment_unit",
                            Stage::Discovery => "insights_comment_discovery",
                        }
                        .into(),
                        schema: request.schema,
                    },
                    evidence: json!({"targets": sources}),
                };
                if dispatch::enqueue_in(&mut item, &job).await?.is_some() {
                    item.commit().await?;
                } else {
                    item.rollback().await?;
                }
            }
        }
        tx.commit().await?;
    }
    Ok(completed)
}

// Keep unrelated targets in the same packet eligible. The original
// quotation remains local and is never edited to satisfy the check.
async fn filter_contacts(
    tx: &mut Transaction<'_, Postgres>,
    stage: Stage,
    unit: super::packet::Unit,
) -> sqlx::Result<Vec<super::packet::Unit>> {
    if !unit
        .targets
        .iter()
        .any(|target| target.needs_contact_review(stage))
    {
        return Ok(vec![unit]);
    }
    let (held, allowed): (Vec<_>, Vec<_>) = unit
        .targets
        .into_iter()
        .partition(|target| target.needs_contact_review(stage));
    for blocked in super::packet::split(stage, held) {
        let id = register_in(tx, &blocked, ORIGIN).await?;
        if blocked.fits {
            for target in &blocked.targets {
                store::finish_target_in(
                    tx,
                    id,
                    target.need.id,
                    &TargetResult::withheld("contact_review_required"),
                    None,
                )
                .await?;
            }
        }
        store::finish_unit_in(
            tx,
            id,
            Some(if blocked.fits {
                "contact_review_required"
            } else {
                "input_over_limit"
            }),
        )
        .await?;
    }
    Ok(super::packet::split(stage, allowed))
}

/// Recheck all inputs before the shared executor can send a packet.
pub(in crate::insights::research) async fn dispatch_current_in(
    conn: &mut PgConnection,
    job_ref: Uuid,
    fingerprint: &str,
) -> sqlx::Result<bool> {
    let Some(unit) = sqlx::query(
        "SELECT unit_ref,domain_ref,stage FROM insights_comment_b_unit
         WHERE unit_ref=$1 AND input_fingerprint=$2 AND origin='production' AND state='running'",
    )
    .bind(job_ref)
    .bind(fingerprint)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(false);
    };
    let unit = RunningUnit::read(&unit)?;
    let stage = unit.stage()?;
    let targets = saved_targets(conn, unit.unit_ref).await?;
    if targets.is_empty() {
        return Ok(false);
    }
    for target in &targets {
        let Some(target) = unit.current_target(conn, stage, target).await? else {
            return Ok(false);
        };
        if stage == Stage::Comment && reuse::find_in(conn, &target.target).await?.is_some() {
            return Ok(false);
        }
    }
    Ok(true)
}

struct CurrentTarget {
    target: Target,
    discovery_review: Option<Uuid>,
}

struct RunningUnit {
    unit_ref: Uuid,
    domain_ref: Uuid,
    stage: String,
}

impl RunningUnit {
    fn read(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            unit_ref: row.try_get("unit_ref")?,
            domain_ref: row.try_get("domain_ref")?,
            stage: row.try_get("stage")?,
        })
    }

    fn stage(&self) -> sqlx::Result<Stage> {
        match self.stage.as_str() {
            "comment" => Ok(Stage::Comment),
            "discovery" => Ok(Stage::Discovery),
            _ => Err(sqlx::Error::Protocol("unknown channel B stage".into())),
        }
    }

    async fn current_target(
        &self,
        conn: &mut PgConnection,
        stage: Stage,
        saved: &SavedTarget,
    ) -> sqlx::Result<Option<CurrentTarget>> {
        let scope = Scope {
            domain: Some(self.domain_ref),
            profiles: None,
        };
        let Some(need) = store::select_in(
            conn,
            scope,
            stage.key(),
            ORIGIN,
            Some(saved.need_ref),
            None,
            1,
        )
        .await?
        .pop() else {
            return Ok(None);
        };
        let same: bool = sqlx::query_scalar("SELECT insights_comment_b_same_source($1,$2)")
            .bind(saved.source_ref)
            .bind(need.source)
            .fetch_one(&mut *conn)
            .await?;
        if !same || !authorized_in(conn, &need, saved.source_ref, saved.parent_source_ref).await? {
            return Ok(None);
        }
        let Some(observation) = observe_production_in(conn, &need).await? else {
            return Ok(None);
        };
        let target = Target { need, observation };
        if !target.ready(stage) {
            return Ok(None);
        }
        let discovery_review = if stage == Stage::Discovery {
            let Some(review) = reuse::find_in(conn, &target)
                .await?
                .filter(|review| review.outcome == "signals")
            else {
                return Ok(None);
            };
            Some(review.unit)
        } else {
            None
        };
        Ok(Some(CurrentTarget {
            target,
            discovery_review,
        }))
    }
}

struct SavedTarget {
    need_ref: Uuid,
    source_ref: Uuid,
    parent_source_ref: Option<Uuid>,
    position: i32,
    raw: String,
    parent: Option<String>,
}

impl SavedTarget {
    fn alias(&self) -> String {
        target_alias((self.position - 1) as usize)
    }
}

async fn saved_targets(conn: &mut PgConnection, unit: Uuid) -> sqlx::Result<Vec<SavedTarget>> {
    sqlx::query(
        "SELECT t.need_ref,t.source_ref,t.parent_source_ref,t.position,source.body_text AS raw,parent.body_text AS parent
         FROM insights_comment_b_unit_target t
         JOIN linggan_material_comment source ON source.material_ref=t.source_ref
         LEFT JOIN linggan_material_comment parent ON parent.material_ref=t.parent_source_ref
         WHERE t.unit_ref=$1 AND t.state='running' ORDER BY t.position",
    )
    .bind(unit)
    .fetch_all(conn)
    .await?
    .into_iter()
    .map(|row| Ok(SavedTarget {
        need_ref: row.try_get("need_ref")?,
        source_ref: row.try_get("source_ref")?,
        parent_source_ref: row.try_get("parent_source_ref")?,
        position: row.try_get("position")?,
        raw: row.try_get("raw")?,
        parent: row.try_get("parent")?,
    }))
    .collect()
}

pub(super) async fn settle(db: &Database, domain: Option<Uuid>) -> sqlx::Result<usize> {
    let mut completed = 0;
    for _ in 0..PAGE_SIZE {
        let mut tx = db.pool().begin().await?;
        let Some(unit) = sqlx::query(include_str!("returned.sql"))
            .bind(domain)
            .fetch_optional(&mut *tx)
            .await?
        else {
            break;
        };
        completed += settle_unit(&mut tx, &RunningUnit::read(&unit)?).await?;
        tx.commit().await?;
    }
    Ok(completed)
}

async fn settle_unit(
    tx: &mut Transaction<'_, Postgres>,
    unit: &RunningUnit,
) -> sqlx::Result<usize> {
    let stage = unit.stage()?;
    let saved = saved_targets(tx, unit.unit_ref).await?;
    let receipt = dispatch::receipt_in(tx, unit.unit_ref).await?;
    let skipped = if receipt.is_none() {
        dispatch::unattempted_reason_in(tx, unit.unit_ref).await?
    } else {
        None
    };
    let reason = match receipt
        .as_ref()
        .and_then(|receipt| receipt.reason.as_deref())
    {
        Some("insights_research_truncated") => Some("output_truncated"),
        Some(reason) => Some(reason),
        None => skipped.as_deref(),
    };
    let mut current = Vec::new();
    let mut discovery_reviews = BTreeMap::new();
    for target in &saved {
        if receipt
            .as_ref()
            .is_some_and(|r| r.state == ReceiptState::Returned)
        {
            let Some(eligible) = unit.current_target(tx, stage, target).await? else {
                store::finish_target_in(
                    tx,
                    unit.unit_ref,
                    target.need_ref,
                    &TargetResult::withheld("basis_changed"),
                    None,
                )
                .await?;
                continue;
            };
            if let Some(review) = eligible.discovery_review {
                discovery_reviews.insert(target.need_ref, review);
            }
        }
        current.push(target);
    }
    let checked = checked_reply(stage, receipt.as_ref(), &saved, &current);
    let mut accepted = Vec::new();
    for (target, result) in current.into_iter().zip(checked) {
        store::finish_target_in(tx, unit.unit_ref, target.need_ref, &result, None).await?;
        if result.result.is_some() {
            accepted.push(target.need_ref);
        }
    }
    store::finish_unit_in(tx, unit.unit_ref, reason).await?;
    for need in &accepted {
        if let Some(review) = discovery_reviews.get(need) {
            reader_assets::publish_discovery_in(tx, *need, *review, unit.unit_ref).await?;
        } else {
            reader_assets::publish_in(tx, *need).await?;
        }
    }
    Ok(accepted.len())
}

fn checked_reply(
    stage: Stage,
    receipt: Option<&Receipt>,
    saved: &[SavedTarget],
    targets: &[&SavedTarget],
) -> Vec<TargetResult> {
    let rejected = |reason| {
        targets
            .iter()
            .map(|_| TargetResult::failed(reason))
            .collect()
    };
    let Some(receipt) = receipt else {
        return targets
            .iter()
            .map(|_| TargetResult::withheld("not_dispatched"))
            .collect();
    };
    match receipt.state {
        ReceiptState::Returned => {
            let Some(output) = &receipt.output else {
                return rejected("returned_output_missing");
            };
            check(stage, output, saved, targets).unwrap_or_else(rejected)
        }
        ReceiptState::Failed => rejected(match receipt.reason.as_deref() {
            Some("insights_research_truncated") => "output_truncated",
            _ => "dispatch_failed",
        }),
        ReceiptState::DispatchUnknown => targets
            .iter()
            .map(|_| TargetResult {
                state: "dispatch_unknown",
                reason: Some("dispatch_unknown"),
                result: None,
            })
            .collect(),
        ReceiptState::Withheld => targets
            .iter()
            .map(|_| TargetResult::withheld("dispatch_withheld"))
            .collect(),
    }
}

fn check(
    stage: Stage,
    output: &Value,
    saved: &[SavedTarget],
    targets: &[&SavedTarget],
) -> Result<Vec<TargetResult>, &'static str> {
    match stage {
        Stage::Comment => {
            let sent: Vec<_> = saved
                .iter()
                .flat_map(|target| {
                    let mut text = vec![target.raw.clone(), clean(&target.raw).text];
                    text.extend(target.parent.as_deref().map(|parent| clean(parent).text));
                    text
                })
                .collect();
            let sent: Vec<_> = sent.iter().map(String::as_str).collect();
            let sources: Vec<_> = targets.iter().map(|target| target.source_ref).collect();
            let frames: Vec<_> = targets
                .iter()
                .map(|target| TargetFrame {
                    alias: target.alias(),
                    raw_text: target.raw.clone(),
                    cleaned: clean(&target.raw),
                })
                .collect();
            validate::comment(output, &frames, &sources, &sent)
        }
        Stage::Discovery => {
            let frames: Vec<_> = targets
                .iter()
                .map(|target| (target.alias(), clean(&target.raw)))
                .collect();
            let materials: Vec<_> = targets
                .iter()
                .zip(&frames)
                .map(|(target, (key, clean))| reader_assets::DiscoveryTarget {
                    key,
                    raw: &target.raw,
                    clean_state: &clean.state,
                })
                .collect();
            validate::discovery(output, &materials)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_and_unknown_and_needing_context_keep_distinct_outcomes() {
        let saved = SavedTarget {
            need_ref: Uuid::nil(),
            source_ref: Uuid::nil(),
            parent_source_ref: None,
            position: 1,
            raw: "这里还缺一段能核实原话的背景。".into(),
            parent: None,
        };
        let saved = [saved];
        let targets = [&saved[0]];
        let mut receipt = Receipt {
            invocation: Uuid::nil(),
            batch: Uuid::nil(),
            item: Uuid::nil(),
            state: ReceiptState::Failed,
            reason: Some("insights_research_truncated".into()),
            output: None,
        };
        let check =
            |receipt: &Receipt| checked_reply(Stage::Comment, Some(receipt), &saved, &targets);
        let failure = check(&receipt).remove(0);
        assert_eq!(
            (failure.state, failure.reason),
            ("failed", Some("output_truncated"))
        );

        receipt.state = ReceiptState::DispatchUnknown;
        receipt.reason = Some("ai_dispatch_unknown".into());
        let unknown = check(&receipt).remove(0);
        assert_eq!(
            (unknown.state, unknown.reason),
            ("dispatch_unknown", Some("dispatch_unknown"))
        );

        receipt.state = ReceiptState::Returned;
        receipt.reason = None;
        receipt.output = Some(
            json!({"contract":"comment-understanding.v1", "newProblems":[], "targets":[{
                "targetKey":saved[0].alias(), "outcome":"needs_context", "reason":"不清楚指向哪次观察",
                "reasonCode":null,"signals":[]
            }]}),
        );
        let waiting = check(&receipt).remove(0);
        assert_eq!(
            (waiting.state, waiting.reason),
            ("needs_context", Some("model_needs_context"))
        );
        assert_eq!(waiting.result.unwrap()["outcome"], "needs_context");
    }
}
