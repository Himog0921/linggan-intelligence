//! Import responses authored in the current Codex session through the reader
//! ledger. The session file is the producer output and carries no API receipt.
use crate::{
    ai_foundation::comment_understanding::{TargetFrame, TargetOutcome, accept_frozen_unit},
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

use super::{
    CONTRACT, Scope,
    current::{Need, Observation, observe_production_in},
    packet::{Stage, Target},
    reader_assets, reuse,
    store::{self, TargetResult},
};

const ORIGIN: &str = "codex_session";

#[derive(Serialize)]
pub struct SessionTarget {
    pub need_ref: Uuid,
    pub work_ref: Uuid,
    pub source_ref: Uuid,
    pub target_key: String,
    pub clean_state: String,
    pub original_text: String,
    pub research_text: String,
    pub parent_context: Value,
}

pub async fn export(
    db: &Database,
    domain: Uuid,
    profiles: &[Uuid],
) -> sqlx::Result<Vec<SessionTarget>> {
    let mut tx = db.pool().begin().await?;
    let scope = Scope {
        domain: Some(domain),
        profiles: Some(profiles),
    };
    let mut output = Vec::new();
    let mut after = None;
    loop {
        let needs = store::select_in(&mut tx, scope, "comment", ORIGIN, None, after, 40).await?;
        if needs.is_empty() {
            break;
        }
        for need in needs {
            after = Some(need.id);
            let Some(target) = current_target(&mut tx, need).await? else {
                continue;
            };
            if reuse::find_in(&mut tx, &target).await?.is_some() {
                continue;
            }
            let parent_context = target.observation.comment_context().payload();
            output.push(SessionTarget {
                need_ref: target.need.id,
                work_ref: target.need.work,
                source_ref: target.need.source,
                target_key: target.need.key,
                clean_state: target.observation.cleaned.state,
                original_text: target.observation.raw,
                research_text: target.observation.cleaned.text,
                parent_context,
            });
        }
    }
    tx.rollback().await?;
    Ok(output)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    targets: Vec<Answer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    need_ref: Uuid,
    source_ref: Uuid,
    outcome: String,
    reason: Option<String>,
    reason_code: Option<String>,
    signals: Vec<Signal>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Signal {
    kind: String,
    proposition: String,
    evidence: String,
}

#[derive(Serialize, Default)]
pub struct ImportReport {
    pub inserted: usize,
    pub duplicates: usize,
    pub signals: usize,
    pub no_signal: usize,
    pub needs_context: usize,
    pub materials: usize,
}

/// Validate each target against its current authorized observation. A mismatched
/// batch can be corrected and retried without leaving partly imported answers.
pub async fn import(
    db: &Database,
    domain: Uuid,
    profiles: &[Uuid],
    model: &str,
    input: &str,
    commit: bool,
) -> sqlx::Result<ImportReport> {
    let batch: Batch = serde_json::from_str(input).map_err(|error| {
        sqlx::Error::Protocol(format!("invalid comment session batch: {error}"))
    })?;
    if batch.targets.is_empty() || model.trim().is_empty() {
        return Err(sqlx::Error::Protocol(
            "empty comment session batch or model".into(),
        ));
    }
    let mut tx = db.pool().begin().await?;
    let scope = Scope {
        domain: Some(domain),
        profiles: Some(profiles),
    };
    let provenance = json!({"model": model, "batch_digest": content_hash(input)});
    let mut seen = BTreeSet::new();
    let mut report = ImportReport::default();
    for answer in batch.targets {
        let id = answer.need_ref;
        if !seen.insert(id) {
            return Err(invalid(id, "duplicate target in session batch"));
        }
        let need = store::select_in(&mut tx, scope, "comment", ORIGIN, Some(id), None, 1)
            .await?
            .pop()
            .filter(|need| need.source == answer.source_ref)
            .ok_or_else(|| invalid(id, "target is no longer eligible for this observation"))?;
        let target = current_target(&mut tx, need)
            .await?
            .ok_or_else(|| invalid(id, "authorized observation or confirmed context changed"))?;
        let result = answer.accept(&target)?;
        match answer.outcome.as_str() {
            "signals" => report.signals += 1,
            "no_signal" => report.no_signal += 1,
            "needs_context" => report.needs_context += 1,
            _ => return Err(invalid(id, "outcome is invalid")),
        }

        if let Some(review) = reuse::find_in(&mut tx, &target).await? {
            if review.origin != ORIGIN {
                return Err(invalid(id, "target already has an accepted review"));
            }
            let (saved, saved_model) = prior_result(&mut tx, &target.need, review.source).await?;
            let comparable = if review.source == answer.source_ref {
                result
            } else {
                answer.accept_at(&target, review.source)?
            };
            if saved.as_ref() != Some(&comparable) || saved_model != model {
                return Err(invalid(id, "target already has a different session result"));
            }
            report.duplicates += 1;
            continue;
        }

        let unit = start(&mut tx, &target.need, &provenance).await?;
        store::register_in(&mut tx, unit, &target.need, 1).await?;
        store::finish_target_in(&mut tx, unit, id, &TargetResult::from_comment(result), None)
            .await?;
        store::finish_unit_in(&mut tx, unit, None).await?;
        let publication = reader_assets::publish_in(&mut tx, id).await?;
        if publication.materials != answer.signals.len() {
            return Err(invalid(
                id,
                "accepted signals did not all produce evidence-backed materials",
            ));
        }
        report.inserted += 1;
        report.materials += publication.materials;
    }
    if commit {
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(report)
}

async fn current_target(
    tx: &mut Transaction<'_, Postgres>,
    need: Need,
) -> sqlx::Result<Option<Target>> {
    let Some(observation) = observe_production_in(tx, &need).await? else {
        return Ok(None);
    };
    let target = Target { need, observation };
    Ok(target.ready(Stage::Comment).then_some(target))
}

impl Answer {
    fn accept(&self, target: &Target) -> sqlx::Result<Value> {
        self.accept_at(target, self.source_ref)
    }

    fn accept_at(&self, target: &Target, source: Uuid) -> sqlx::Result<Value> {
        let signals: Vec<_> = self
            .signals
            .iter()
            .map(|signal| {
                json!({
                    "kind": signal.kind,
                    "proposition": signal.proposition,
                    "evidence": signal.evidence,
                    "problem": null,
                })
            })
            .collect();
        let response = json!({
            "contract": CONTRACT,
            "newProblems": [],
            "targets": [{
                "targetKey": "t1",
                "outcome": self.outcome,
                "reason": self.reason,
                "reasonCode": self.reason_code,
                "signals": signals,
            }],
        });
        let Observation { raw, cleaned, .. } = &target.observation;
        let frames = [TargetFrame {
            alias: "t1".into(),
            raw_text: raw.clone(),
            cleaned: cleaned.clone(),
        }];
        let mut supplied = vec![raw.as_str(), cleaned.text.as_str()];
        if cleaned.state == "context"
            && let Some(parent) = &target.observation.parent
        {
            supplied.push(&parent.text);
        }
        let accepted = accept_frozen_unit(&response.to_string(), &frames, &supplied)
            .map_err(|error| invalid(self.need_ref, error.failure_code()))?;
        match &accepted.targets[0] {
            TargetOutcome::Accepted(accepted) if accepted.dropped_signals == 0 => {
                Ok(accepted.result_json(source, &|_| None))
            }
            TargetOutcome::Accepted(_) => Err(invalid(
                self.need_ref,
                "one or more signals failed validation",
            )),
            TargetOutcome::Rejected { code, .. } => Err(invalid(self.need_ref, code)),
        }
    }
}

async fn prior_result(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need,
    source: Uuid,
) -> sqlx::Result<(Option<Value>, String)> {
    sqlx::query_as(
        "SELECT target.result,unit.session_provenance->>'model'
         FROM insights_comment_b_unit_target target JOIN insights_comment_b_unit unit USING(unit_ref)
         WHERE target.need_ref=$1 AND target.source_ref=$2 AND unit.origin='codex_session'
           AND unit.method=$3 AND unit.input_fingerprint=$4 AND unit.state='succeeded'
           AND target.state IN ('accepted','needs_context')
         ORDER BY unit.created_at DESC,unit.unit_ref DESC LIMIT 1",
    )
    .bind(need.id)
    .bind(source)
    .bind(CONTRACT)
    .bind(reuse::session_fingerprint(need, source))
    .fetch_one(&mut **tx)
    .await
}

async fn start(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need,
    provenance: &Value,
) -> sqlx::Result<Uuid> {
    let fingerprint = reuse::session_fingerprint(need, need.source);
    sqlx::query_scalar(
        "INSERT INTO insights_comment_b_unit
          (domain_ref,work_ref,stage,origin,method,input_fingerprint,state,session_provenance)
         VALUES($1,$2,'comment','codex_session',$3,$4,'running',$5) RETURNING unit_ref",
    )
    .bind(need.domain)
    .bind(need.work)
    .bind(CONTRACT)
    .bind(fingerprint)
    .bind(provenance)
    .fetch_one(&mut **tx)
    .await
}

fn invalid(need: Uuid, reason: &str) -> sqlx::Error {
    sqlx::Error::Protocol(format!("comment target {need}: {reason}"))
}
