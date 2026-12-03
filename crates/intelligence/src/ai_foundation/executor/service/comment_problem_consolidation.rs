//! Prepare one scoped consolidation call and settle its accepted decisions with its receipt.
//!
//! Pairs are proposed by the program in one of two recorded modes. `vector` (G4, Mog
//! 2026-11-30) ranks, for each candidate the run created, its `PAIR_TOP_K` most similar live
//! Problems at or above `PAIR_FLOOR`; it works at any catalog size and every call is bounded.
//! `full` (the pre-G4 mode) asks every candidate pair of a catalog within the full limits and
//! is used only while the `comment_embedding` gate is closed. Either way the model only judges
//! the listed pairs. Scoped pilot calls only publish judgments.
use super::{
    super::{
        ExecutorError,
        queue::ClaimedItem,
        receipt::{self, ItemResult},
    },
    research_call,
};
use crate::{
    ai_foundation::{
        admission,
        batch_store::InputRef,
        comment_understanding::{
            CONSOLIDATION_CONTRACT, CONSOLIDATION_LISTED_PAIRS_REQUIREMENT,
            CONSOLIDATION_RESPONSE_REQUIREMENTS, ConsolidationAssessment, ConsolidationPurpose,
            JUDGMENT_INSTRUCTION, PairOutcome, Verdict, assess_consolidation, catalog,
            consolidation_queue::ConsolidationMode, consolidation_schema_for, redirect,
            vector::{self, PAIR_FLOOR, PAIR_TOP_K, VectorError},
        },
        store::FoundationError,
        transport::ResponseSchema,
    },
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    pi_adapter::{PiAdapter, PiResponse, safe_result},
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const CONSOLIDATE_FULL_MAX: usize = 150;
/// Bounds of one vector-paired call: pairs asked, and Problems shown to judge them.
pub(crate) const VECTOR_PAIRS_MAX: usize = 400;
pub(crate) const VECTOR_PROBLEMS_MAX: usize = catalog::CATALOG_FULL_MAX;

/// A candidate and its nearest live Problems at or above the floor, best first.
type Neighbours = Vec<(Uuid, Vec<Uuid>)>;

#[derive(Debug, Clone)]
enum Pairing {
    Full,
    /// Neighbours were ranked before the redirect lock was taken; preparation only filters
    /// them against the locked state and applies the call's bounds.
    Vector {
        revision: String,
        neighbours: Neighbours,
        unvectored: usize,
        /// Live definitions whose encoding the runtime refused; they cannot be paired.
        rejected: i64,
    },
}

enum Choice {
    Pair(Pairing),
    /// Definition vectors are still missing; wait without charging anything.
    Defer(&'static str),
}

struct Prepared {
    call: research_call::Call,
    domain: Uuid,
    pairing: Value,
    purpose: ConsolidationPurpose,
}

enum Preparation {
    Ready(Box<Prepared>),
    Skip(&'static str),
}

/// Chooses the pairing mode before the redirect lock is taken. A closed gate keeps the pre-G4
/// mode. With the gate open, pairing uses stored definition vectors only: it never calls the
/// runtime, and waits while the executor's maintenance step has not filled them yet.
async fn pairing_for(
    db: &Database,
    item: &ClaimedItem,
    adapter: &PiAdapter,
    mode: ConsolidationMode,
) -> Result<Choice, ExecutorError> {
    let InputRef::CommentProblemConsolidation {
        domain_ref: domain,
        pilot_batch_ref,
        judgment_only,
    } = item.input
    else {
        return Err(ExecutorError::Invalid);
    };
    if !mode.allows(pilot_batch_ref) || judgment_only != pilot_batch_ref.is_some() {
        return Ok(Choice::Defer("comment_consolidation_pilot_scope"));
    }
    let revision = adapter.wemm_revision().to_owned();
    let mut tx = db.pool().begin().await.map_err(FoundationError::from)?;
    // An item its own admission would refuse ranks nothing; preparation reports the denial.
    match async {
        admission::check_queue_configuration(&mut tx, item.task_key, item.task_config_ref, true)
            .await?;
        admission::check_queue_input_scope(
            &mut tx,
            item.task_key,
            item.task_config_ref,
            &item.input,
        )
        .await
    }
    .await
    {
        Ok(()) => {}
        Err(FoundationError::AdmissionDenied(reasons)) if pilot_batch_ref.is_some() => {
            return Err(FoundationError::AdmissionDenied(reasons).into());
        }
        Err(FoundationError::AdmissionDenied(_)) => return Ok(Choice::Pair(Pairing::Full)),
        Err(error) => return Err(error.into()),
    }
    match vector::check_in(&mut tx).await {
        Ok(_) => {}
        Err(VectorError::Denied(_)) if pilot_batch_ref.is_some() => {
            return Ok(Choice::Defer(
                "comment_consolidation_pilot_requires_vectors",
            ));
        }
        Err(VectorError::Denied(_)) => return Ok(Choice::Pair(Pairing::Full)),
        Err(VectorError::Foundation(error)) => return Err(error.into()),
        Err(VectorError::Runtime(_)) => unreachable!("the gate check calls no runtime"),
    }
    let missing: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_comment_problem_definition d
         JOIN linggan_comment_problem_resolution r ON r.problem_ref=d.problem_ref AND r.current_ref=d.problem_ref
         WHERE d.domain_ref=$1 AND d.origin_invocation_ref IS NOT NULL
           AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=d.problem_ref)
           AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector v
             WHERE v.definition_ref=d.definition_ref AND v.model_revision=$2)
           AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector_active_rejection x
             WHERE x.definition_ref=d.definition_ref AND x.model_revision=$2)",
    )
    .bind(domain)
    .bind(&revision)
    .fetch_one(&mut *tx)
    .await
    .map_err(FoundationError::from)?;
    if missing > 0 {
        return Ok(Choice::Defer("comment_vectors_pending"));
    }
    let states = states_in(&mut tx, domain).await?;
    let candidates = scope_in(&mut tx, item, domain, pilot_batch_ref, &states).await?;
    let (neighbours, unvectored) = neighbours_in(&mut tx, domain, &revision, &candidates).await?;
    let rejected = vector::rejected_count_in(&mut tx, domain, &revision).await?;
    tx.rollback().await.map_err(FoundationError::from)?;
    Ok(Choice::Pair(Pairing::Vector {
        revision,
        neighbours,
        unvectored,
        rejected,
    }))
}

/// The candidates a vector-paired call works on: those its research run created (automatic),
/// or the domain's current candidates newest first (manual).
async fn scope_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item: &ClaimedItem,
    domain: Uuid,
    pilot_batch_ref: Option<Uuid>,
    states: &BTreeMap<Uuid, String>,
) -> Result<Vec<Uuid>, ExecutorError> {
    let origin: Option<Uuid> = sqlx::query_scalar(
        "SELECT COALESCE($2::uuid,research_batch_ref)
         FROM linggan_comment_problem_consolidation_batch WHERE batch_ref=$1",
    )
    .bind(item.batch_ref)
    .bind(pilot_batch_ref)
    .fetch_one(&mut **tx)
    .await
    .map_err(FoundationError::from)?;
    let scope: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.problem_ref FROM linggan_comment_problem_definition d
         WHERE d.domain_ref=$2 AND d.origin_invocation_ref IS NOT NULL
           AND ($1::uuid IS NULL OR d.origin_invocation_ref IN (
             SELECT dispatch.invocation_ref FROM linggan_comment_research_unit_dispatch dispatch
             JOIN linggan_comment_research_unit unit USING(unit_ref)
             JOIN linggan_ai_batch_item batch_item ON batch_item.item_ref=unit.item_ref
             WHERE batch_item.batch_ref=$1))
         ORDER BY CASE WHEN $1::uuid IS NULL THEN -extract(epoch FROM d.created_at)
                       ELSE extract(epoch FROM d.created_at) END,d.problem_ref",
    )
    .bind(origin)
    .bind(domain)
    .fetch_all(&mut **tx)
    .await
    .map_err(FoundationError::from)?;
    Ok(scope
        .into_iter()
        .filter(|problem| states.get(problem).map(String::as_str) == Some("candidate"))
        .collect())
}

/// Each candidate's nearest live Problems at or above the floor (itself excluded), ranked
/// from stored vectors; candidates without a vector are counted.
async fn neighbours_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    revision: &str,
    candidates: &[Uuid],
) -> Result<(Neighbours, usize), ExecutorError> {
    let mut ranked = Vec::new();
    let mut unvectored = 0;
    for candidate in candidates {
        let Some(query) = vector::problem_vector_in(tx, *candidate, revision).await? else {
            unvectored += 1;
            continue;
        };
        let nearest = vector::nearest_in(
            tx,
            domain,
            revision,
            &query,
            PAIR_TOP_K + 1,
            Some(PAIR_FLOOR),
        )
        .await?;
        let others = nearest
            .into_iter()
            .map(|(problem, _)| problem)
            .filter(|problem| problem != candidate)
            .collect();
        ranked.push((*candidate, others));
    }
    Ok((ranked, unvectored))
}

/// Pairs each candidate that is still a live candidate with its first `PAIR_TOP_K` neighbours
/// that are still live, candidate by candidate, until the call's bounds are reached; the
/// candidates left over are counted.
fn bound_pairs(
    neighbours: &Neighbours,
    states: &BTreeMap<Uuid, String>,
    unvectored: usize,
    revision: &str,
) -> (BTreeSet<[Uuid; 2]>, Value) {
    let in_scope: Vec<_> = neighbours
        .iter()
        .filter(|(candidate, _)| states.get(candidate).map(String::as_str) == Some("candidate"))
        .collect();
    let mut pairs: BTreeSet<[Uuid; 2]> = BTreeSet::new();
    let (mut paired, mut deferred) = (0usize, 0usize);
    for (index, (candidate, others)) in in_scope.iter().enumerate() {
        let mut next = pairs.clone();
        next.extend(
            others
                .iter()
                .filter(|other| states.contains_key(other))
                .take(PAIR_TOP_K)
                .map(|other| {
                    let mut pair = [*candidate, *other];
                    pair.sort();
                    pair
                }),
        );
        let involved: BTreeSet<&Uuid> = next.iter().flatten().collect();
        if next.len() > VECTOR_PAIRS_MAX || involved.len() > VECTOR_PROBLEMS_MAX {
            deferred = in_scope.len() - index;
            break;
        }
        paired += usize::from(next.len() > pairs.len());
        pairs = next;
    }
    let stats = json!({
        "pairingMode": "vector", "modelRevision": revision,
        "candidatesInScope": in_scope.len() + unvectored, "pairedCandidates": paired,
        "unvectoredCandidates": unvectored, "deferredCandidates": deferred,
    });
    (pairs, stats)
}

/// Names each pair `q<a>-<b>` by the two Problems' positions in `shown` (`a<b`), ordering the
/// pair to match. A pair with an end that is not shown is dropped.
fn keyed_pairs(
    shown: &[catalog::CatalogProblem],
    pairs: impl IntoIterator<Item = [Uuid; 2]>,
) -> BTreeMap<String, [Uuid; 2]> {
    let position: BTreeMap<Uuid, usize> = shown
        .iter()
        .enumerate()
        .map(|(index, problem)| (problem.problem_ref, index + 1))
        .collect();
    pairs
        .into_iter()
        .filter_map(|[a, b]| {
            let (pa, pb) = (*position.get(&a)?, *position.get(&b)?);
            let (left, right) = if pa < pb {
                ((pa, a), (pb, b))
            } else {
                ((pb, b), (pa, a))
            };
            Some((format!("q{}-{}", left.0, right.0), [left.1, right.1]))
        })
        .collect()
}

/// Full pairing (pre-G4): every pair of the catalog with at least one candidate.
fn full_pairs(
    shown: &[catalog::CatalogProblem],
    states: &BTreeMap<Uuid, String>,
) -> BTreeMap<String, [Uuid; 2]> {
    let candidate = |problem: &catalog::CatalogProblem| states[&problem.problem_ref] == "candidate";
    let pairs = shown.iter().enumerate().flat_map(|(index, left)| {
        shown[index + 1..]
            .iter()
            .filter(move |right| candidate(left) || candidate(right))
            .map(move |right| [left.problem_ref, right.problem_ref])
    });
    keyed_pairs(shown, pairs)
}

fn payload(
    shown: &[catalog::CatalogProblem],
    states: &BTreeMap<Uuid, String>,
    pairs: &BTreeMap<String, [Uuid; 2]>,
    listed: bool,
    purpose: ConsolidationPurpose,
) -> Value {
    let entries = catalog::entries(shown);
    let catalog: Vec<_> = entries
        .iter()
        .zip(shown)
        .map(|(entry, problem)| json!({
            "ref":entry.alias, "state":states[&problem.problem_ref], "label":entry.label,
            "actor":entry.actor, "goal":entry.goal, "barrier":entry.barrier, "context":entry.context,
        }))
        .collect();
    if !listed {
        return json!({"contract":CONSOLIDATION_CONTRACT,"catalog":catalog,
            "responseRequirements":CONSOLIDATION_RESPONSE_REQUIREMENTS});
    }
    let alias: BTreeMap<Uuid, &str> = shown
        .iter()
        .zip(&entries)
        .map(|(problem, entry)| (problem.problem_ref, entry.alias.as_str()))
        .collect();
    let listed: Vec<Value> = pairs
        .iter()
        .map(|(key, [left, right])| json!({"pairKey":key,"left":alias[left],"right":alias[right]}))
        .collect();
    if purpose == ConsolidationPurpose::JudgeOnly {
        return json!({"contract":CONSOLIDATION_CONTRACT,"catalog":catalog,"pairs":listed,
            "instruction":JUDGMENT_INSTRUCTION,"responseRequirements":CONSOLIDATION_LISTED_PAIRS_REQUIREMENT});
    }
    json!({"contract":CONSOLIDATION_CONTRACT,"catalog":catalog,"pairs":listed,
        "responseRequirements":format!("{CONSOLIDATION_RESPONSE_REQUIREMENTS}\n{CONSOLIDATION_LISTED_PAIRS_REQUIREMENT}")})
}

/// Freezes the exact pairs and vector revision sent to the endpoint.
async fn record_dispatch_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item: &ClaimedItem,
    invocation: Uuid,
    pairs: &BTreeMap<String, [Uuid; 2]>,
    pairing: &Pairing,
) -> Result<(), ExecutorError> {
    let revision = match pairing {
        Pairing::Full => None,
        Pairing::Vector { revision, .. } => Some(revision.as_str()),
    };
    sqlx::query(
        "INSERT INTO linggan_comment_problem_consolidation_dispatch(invocation_ref,item_ref,pairs,pairing_mode,pairing_model_revision)
         VALUES($1,$2,$3,$4,$5)",
    )
    .bind(invocation)
    .bind(item.item_ref)
    .bind(sqlx::types::Json(pairs))
    .bind(if revision.is_some() { "vector" } else { "full" })
    .bind(revision)
    .execute(&mut **tx)
    .await
    .map_err(FoundationError::from)?;
    Ok(())
}

async fn locked_states_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item: &ClaimedItem,
    domain: Uuid,
    purpose: ConsolidationPurpose,
) -> Result<BTreeMap<Uuid, String>, ExecutorError> {
    let linked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_comment_problem_consolidation_batch
         WHERE batch_ref=$1 AND domain_ref=$2 AND (NOT $3 OR research_batch_ref IS NULL))",
    )
    .bind(item.batch_ref)
    .bind(domain)
    .bind(purpose == ConsolidationPurpose::JudgeOnly)
    .fetch_one(&mut **tx)
    .await?;
    if !linked {
        return Err(ExecutorError::Invalid);
    }
    admission::check_queue_configuration(tx, item.task_key, item.task_config_ref, true).await?;
    admission::check_queue_input_scope(tx, item.task_key, item.task_config_ref, &item.input)
        .await?;
    redirect::lock_in(tx, domain).await?;
    states_in(tx, domain).await
}

/// The state of every live Problem of the domain that is not derived from a withdrawn comment.
async fn states_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
) -> Result<BTreeMap<Uuid, String>, ExecutorError> {
    let states = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT current.problem_ref,current.state FROM linggan_comment_problem_current current
         JOIN linggan_comment_problem_definition definition USING(problem_ref)
         WHERE current.domain_ref=$1 AND definition.origin_invocation_ref IS NOT NULL
         AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=current.problem_ref)",
    )
    .bind(domain)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect();
    Ok(states)
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    pairing: &Pairing,
) -> Result<Preparation, ExecutorError> {
    let InputRef::CommentProblemConsolidation {
        domain_ref: domain,
        pilot_batch_ref,
        judgment_only,
    } = item.input
    else {
        return Err(ExecutorError::Invalid);
    };
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_in(&mut tx).await? {
        return Ok(Preparation::Skip("batch_cancelled"));
    }
    let purpose = if judgment_only {
        ConsolidationPurpose::JudgeOnly
    } else {
        ConsolidationPurpose::Apply
    };
    let states = locked_states_in(&mut tx, item, domain, purpose).await?;
    let candidate_count = states
        .values()
        .filter(|state| *state == "candidate")
        .count();
    if candidate_count == 0 || states.len() < 2 {
        return Ok(Preparation::Skip("comment_consolidation_no_pairs"));
    }
    let catalog_order: Vec<_> = catalog::read_in(&mut tx, domain)
        .await?
        .into_iter()
        .filter(|problem| states.contains_key(&problem.problem_ref))
        .collect();
    let (shown, pairs, receipt) = match pairing {
        Pairing::Full => {
            if pilot_batch_ref.is_some() {
                return Err(FoundationError::AdmissionDenied(vec![
                    "comment_consolidation_pilot_requires_vectors".into(),
                ])
                .into());
            }
            if candidate_count > CONSOLIDATE_FULL_MAX || states.len() > catalog::CATALOG_FULL_MAX {
                return Ok(Preparation::Skip("comment_catalog_too_large"));
            }
            let pairs = full_pairs(&catalog_order, &states);
            (catalog_order, pairs, json!({"pairingMode":"full"}))
        }
        Pairing::Vector {
            revision,
            neighbours,
            unvectored,
            rejected,
        } => {
            let (set, mut receipt) = bound_pairs(neighbours, &states, *unvectored, revision);
            receipt["rejectedDefinitions"] = json!(rejected);
            let involved: BTreeSet<&Uuid> = set.iter().flatten().collect();
            let shown: Vec<_> = catalog_order
                .into_iter()
                .filter(|problem| involved.contains(&problem.problem_ref))
                .collect();
            (shown.clone(), keyed_pairs(&shown, set), receipt)
        }
    };
    if pairs.is_empty() {
        return Ok(Preparation::Skip("comment_consolidation_no_pairs"));
    }
    let payload = payload(
        &shown,
        &states,
        &pairs,
        matches!(pairing, Pairing::Vector { .. }),
        purpose,
    );
    let fingerprint_input = match purpose {
        ConsolidationPurpose::Apply => json!([payload["catalog"], pairs]),
        ConsolidationPurpose::JudgeOnly => json!([payload["catalog"], pairs, JUDGMENT_INSTRUCTION]),
    };
    let fingerprint = content_hash(&fingerprint_input.to_string());
    let call = research_call::prepare_in(
        &mut tx,
        item,
        secrets,
        research_call::Input {
            contract: CONSOLIDATION_CONTRACT,
            reference: item.batch_ref,
            fingerprint: &fingerprint,
            payload,
            response_schema: ResponseSchema {
                name: "comment_problem_consolidation".into(),
                schema: consolidation_schema_for(purpose),
            },
            material_class: "comment_material",
        },
    )
    .await?;
    record_dispatch_in(&mut tx, item, call.invocation, &pairs, pairing).await?;
    tx.commit().await?;
    Ok(Preparation::Ready(Box::new(Prepared {
        call,
        domain,
        pairing: receipt,
        purpose,
    })))
}

pub(crate) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
    mode: ConsolidationMode,
) -> Result<(), ExecutorError> {
    let pairing = match pairing_for(db, item, adapter, mode).await {
        Ok(Choice::Pair(pairing)) => pairing,
        Ok(Choice::Defer(reason)) => return item.defer(db, reason).await,
        Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(reasons))) => {
            let reason = reasons.first().map_or("admission_denied", String::as_str);
            return item.defer(db, reason).await;
        }
        Err(error) => return super::super::preparation::handle(db, item, error).await,
    };
    let prepared = match prepare(db, item, secrets, &pairing).await {
        Ok(Preparation::Ready(prepared)) => prepared,
        Ok(Preparation::Skip(reason)) => return item.skip_unattempted(db, reason).await,
        Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(reasons))) => {
            let reason = reasons.first().map_or("admission_denied", String::as_str);
            return item.defer(db, reason).await;
        }
        Err(error) => return super::super::preparation::handle(db, item, error).await,
    };
    let response = super::super::dispatch::call(db, item, adapter, &prepared.call.request).await;
    receipt::finalize(
        db,
        item,
        prepared.call.invocation,
        response.as_ref(),
        || settle(db, item, &prepared, response.as_ref()),
    )
    .await
}

async fn settle(
    db: &Database,
    item: &ClaimedItem,
    prepared: &Prepared,
    response: Option<&PiResponse>,
) -> Result<(), ExecutorError> {
    let invocation = prepared.call.invocation;
    let (mut tx, cancelled) = receipt::lock_in(db, item, invocation, response).await?;
    let allowed = if cancelled {
        false
    } else {
        match async {
            admission::check_queue_configuration(
                &mut tx,
                item.task_key,
                item.task_config_ref,
                true,
            )
            .await?;
            admission::check_queue_input_scope(
                &mut tx,
                item.task_key,
                item.task_config_ref,
                &item.input,
            )
            .await
        }
        .await
        {
            Ok(()) => true,
            Err(FoundationError::AdmissionDenied(_)) => false,
            Err(error) => return Err(error.into()),
        }
    };
    let pairs: sqlx::types::Json<BTreeMap<String, [Uuid; 2]>> = sqlx::query_scalar(
        "SELECT pairs FROM linggan_comment_problem_consolidation_dispatch
         WHERE invocation_ref=$1 AND item_ref=$2",
    )
    .bind(invocation)
    .bind(item.item_ref)
    .fetch_one(&mut *tx)
    .await?;
    let assessment = response
        .filter(|response| allowed && response.ok)
        .and_then(|response| response.text.as_deref())
        .and_then(|text| {
            assess_consolidation(text, &pairs.keys().cloned().collect(), prepared.purpose).ok()
        });
    let redirects = match (&assessment, prepared.purpose) {
        (Some(report), ConsolidationPurpose::Apply) => {
            redirect::apply_in(
                &mut tx,
                prepared.domain,
                invocation,
                &pairs,
                &report.decisions,
            )
            .await?
        }
        _ => Default::default(),
    };
    let success = assessment.is_some();
    let failure = research_call::failure(response, allowed, success, "ai_source_unavailable");
    let mut result = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    result["executorReceipt"] = json!(item.lease_token);
    result["promptVersion"] = json!(prepared.call.prompt_version_ref);
    if let Some(report) = &assessment {
        if prepared.purpose == ConsolidationPurpose::JudgeOnly {
            result["pairReceipts"] = json!(pair_receipts(&pairs, report));
        } else {
            // The frozen dispatch already maps pair keys to definitions. Store only the verdict
            // and apply outcome here, without retaining model-generated reason text.
            let receipts: Vec<_> = report.decisions.iter().map(|decision| {
                let application = if redirects.contains(&decision.pair_key) {
                    "redirect_applied"
                } else if decision.verdict == Verdict::Same {
                    "pair_no_longer_current"
                } else {
                    "kept_separate"
                };
                json!({"pairKey":decision.pair_key,"verdict":decision.verdict,"application":application})
            }).collect();
            result["pairDecisions"] = json!(receipts);
        }
    }
    receipt::observe_in(&mut tx, invocation, response).await?;
    finish_invocation_in(&mut tx, invocation, response, success, failure, &result).await?;
    let mut output: Value = json!({
        "methodVersion":CONSOLIDATION_CONTRACT,
        "decidedPairs":assessment.as_ref().map_or(0, |report| report.decisions.iter()
            .filter(|decision| decision.verdict != Verdict::Uncertain).count()),
        "redirects":redirects.len(),
        "askedPairs":pairs.len(),
    });
    if let (Some(report), ConsolidationPurpose::JudgeOnly) = (&assessment, prepared.purpose) {
        output["unmappedPairEntries"] = json!(report.unmapped_entries);
    }
    if let (Value::Object(output), Value::Object(pairing)) = (&mut output, &prepared.pairing) {
        output.extend(pairing.clone());
    }
    receipt::write_item_in(
        &mut tx,
        item,
        ItemResult {
            success,
            cancelled,
            output: success.then_some(&output),
            failure,
            counts_as_failure: !success && allowed && !receipt::not_dispatched(response),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

fn pair_receipts(
    pairs: &BTreeMap<String, [Uuid; 2]>,
    report: &ConsolidationAssessment,
) -> Vec<Value> {
    let outcomes = report.outcomes();
    pairs
        .iter()
        .map(|(key, refs)| {
            let mut receipt = json!(
                outcomes
                    .get(key.as_str())
                    .copied()
                    .unwrap_or(PairOutcome::Omitted)
            );
            receipt["pairKey"] = json!(key);
            receipt["problemRefs"] = json!(refs);
            receipt
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    #[test]
    fn judgment_receipt_accounts_for_every_asked_pair_without_retaining_reason_text() {
        let pairs: BTreeMap<_, _> = (2..=7)
            .map(|n| (format!("q1-{n}"), [id(1), id(n)]))
            .collect();
        let synthetic_reply = json!({"contract":CONSOLIDATION_CONTRACT,"pairs":[
            {"pairKey":"q1-2","verdict":"same","reason":"synthetic match"},
            {"pairKey":"q1-3","verdict":"uncertain","reason":"synthetic gap"},
            {"pairKey":"q1-5","verdict":"invalid","reason":"synthetic invalid verdict"},
            {"pairKey":"q1-6","verdict":"different","reason":" "},
            {"pairKey":"q1-7","verdict":"same","reason":"synthetic duplicate"},
            {"pairKey":"q1-7","verdict":"narrower"},
            {"pairKey":"q8-9","verdict":"same","reason":"synthetic extra key"},
            {"verdict":"uncertain","reason":"synthetic missing key"},
        ]});
        let assessment = assess_consolidation(
            &synthetic_reply.to_string(),
            &pairs.keys().cloned().collect(),
            ConsolidationPurpose::JudgeOnly,
        )
        .unwrap();
        let receipts = pair_receipts(&pairs, &assessment);
        assert_eq!(assessment.unmapped_entries, 2);
        assert_eq!(receipts.len(), pairs.len());
        assert_eq!(
            receipts[0],
            json!({"pairKey":"q1-2","problemRefs":[id(1),id(2)],"status":"decided","verdict":"same"})
        );
        assert_eq!(receipts[1]["status"], "uncertain");
        assert_eq!(receipts[2]["status"], "omitted");
        for (receipt, code) in
            receipts[3..]
                .iter()
                .zip(["invalid_entry", "invalid_reason", "duplicate_pair_key"])
        {
            assert_eq!(receipt["status"], "filtered");
            assert_eq!(receipt["code"], code);
        }
        assert!(
            receipts
                .iter()
                .all(|receipt| receipt.get("reason").is_none())
        );
        assert!(
            assess_consolidation(
                "[]",
                &pairs.keys().cloned().collect(),
                ConsolidationPurpose::JudgeOnly
            )
            .is_err()
        );
    }

    #[test]
    fn bound_pairs_filters_by_locked_state_and_counts_what_does_not_fit() {
        let mut states = BTreeMap::new();
        for n in 1..=12 {
            states.insert(
                id(n),
                if n <= 3 { "candidate" } else { "formal" }.to_owned(),
            );
        }
        // Candidate 1 pairs with live neighbours only; 99 is no longer live.
        // Candidate 4 became formal after ranking and is out of scope.
        let neighbours: Neighbours = vec![
            (id(1), vec![id(99), id(5), id(6)]),
            (id(4), vec![id(7)]),
            (id(2), (5..=12).map(id).collect()),
        ];
        let (pairs, stats) = bound_pairs(&neighbours, &states, 1, "r");
        assert!(pairs.contains(&[id(1), id(5)]) && pairs.contains(&[id(1), id(6)]));
        assert!(!pairs.iter().flatten().any(|p| *p == id(99)));
        assert!(!pairs.contains(&[id(4), id(7)]));
        assert_eq!(pairs.len(), 2 + PAIR_TOP_K);
        assert_eq!(stats["candidatesInScope"], 3);
        assert_eq!(stats["unvectoredCandidates"], 1);
        assert_eq!(stats["deferredCandidates"], 0);

        // A candidate whose pairs would exceed the call's bound is left for later, with the rest.
        let many: Neighbours = (0..60u128)
            .map(|n| {
                (
                    id(1000 + n),
                    (0..PAIR_TOP_K as u128)
                        .map(|k| id(5000 + n * 100 + k))
                        .collect(),
                )
            })
            .collect();
        let mut wide = BTreeMap::new();
        for (candidate, others) in &many {
            wide.insert(*candidate, "candidate".to_owned());
            for other in others {
                wide.insert(*other, "formal".to_owned());
            }
        }
        let (pairs, stats) = bound_pairs(&many, &wide, 0, "r");
        assert!(pairs.len() <= VECTOR_PAIRS_MAX);
        assert!(pairs.iter().flatten().collect::<BTreeSet<_>>().len() <= VECTOR_PROBLEMS_MAX);
        assert!(stats["deferredCandidates"].as_u64().unwrap() > 0);
        assert_eq!(
            stats["pairedCandidates"].as_u64().unwrap()
                + stats["deferredCandidates"].as_u64().unwrap(),
            60
        );
    }
}
