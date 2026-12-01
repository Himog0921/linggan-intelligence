//! Prepare one scoped consolidation call and settle its accepted decisions with its receipt.
//!
//! Pairs are proposed by the program in one of two recorded modes. `vector` (G4, Mog
//! 2026-11-30) ranks, for each candidate the run created, its `PAIR_TOP_K` most similar live
//! Problems at or above `PAIR_FLOOR`; it works at any catalog size and every call is bounded.
//! `full` (the pre-G4 mode) asks every candidate pair of a catalog within the full limits and
//! is used only while the `comment_embedding` gate is closed. Either way the model only judges
//! the listed pairs and the program writes the redirects.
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
            CONSOLIDATION_RESPONSE_REQUIREMENTS, Verdict, accept_consolidation, catalog,
            consolidation_schema, redirect,
            vector::{self, FILL_LIMIT, PAIR_FLOOR, PAIR_TOP_K, VectorError},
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

#[derive(Debug, Clone)]
enum Pairing {
    Full,
    Vector { revision: String },
}

struct Prepared {
    call: research_call::Call,
    domain: Uuid,
    pairing: Value,
}

enum Preparation {
    Ready(Box<Prepared>),
    Skip(&'static str),
}

/// Chooses the pairing mode before any transaction is open: filling missing definition vectors
/// calls the local runtime and must not hold locks. A closed gate keeps the pre-G4 mode; an open
/// gate whose runtime then fails skips the item, never falls back silently.
async fn pairing_for(
    db: &Database,
    item: &ClaimedItem,
    adapter: &PiAdapter,
) -> Result<Result<Pairing, &'static str>, ExecutorError> {
    let InputRef::CommentProblemConsolidation { domain_ref: domain } = item.input else {
        return Err(ExecutorError::Invalid);
    };
    let mut tx = db.pool().begin().await.map_err(FoundationError::from)?;
    let open = match vector::check_in(&mut tx).await {
        Ok(_) => true,
        Err(VectorError::Denied(_)) => false,
        Err(VectorError::Foundation(error)) => return Err(error.into()),
        Err(VectorError::Runtime(_)) => unreachable!("the gate check calls no runtime"),
    };
    tx.rollback().await.map_err(FoundationError::from)?;
    if !open {
        return Ok(Ok(Pairing::Full));
    }
    match vector::fill_domain(db, adapter, domain, FILL_LIMIT).await {
        Ok(_) => Ok(Ok(Pairing::Vector {
            revision: adapter.wemm_revision().to_owned(),
        })),
        Err(VectorError::Foundation(error)) => Err(error.into()),
        Err(VectorError::Denied(_) | VectorError::Runtime(_)) => {
            Ok(Err("comment_embedding_unavailable"))
        }
    }
}

struct ProposedPairs {
    /// Problems shown, oldest first; alias `p<n>` is the n-th.
    problems: Vec<Uuid>,
    pairs: BTreeMap<String, [Uuid; 2]>,
    stats: Value,
}

/// Vector pairing: for each candidate in scope, its nearest live Problems at or above the floor.
/// Candidates are taken in order until the call's bounds are reached; the rest are counted.
async fn vector_pairs_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item: &ClaimedItem,
    domain: Uuid,
    revision: &str,
    states: &BTreeMap<Uuid, String>,
) -> Result<ProposedPairs, ExecutorError> {
    let origin: Option<Uuid> = sqlx::query_scalar(
        "SELECT research_batch_ref FROM linggan_comment_problem_consolidation_batch WHERE batch_ref=$1",
    )
    .bind(item.batch_ref)
    .fetch_one(&mut **tx)
    .await
    .map_err(FoundationError::from)?;
    // An automatic call pairs the candidates its research run created; a manual one pairs the
    // domain's current candidates, newest first.
    let scope: Vec<Uuid> = match origin {
        Some(origin) => sqlx::query_scalar(
            "SELECT d.problem_ref FROM linggan_comment_problem_definition d
             JOIN linggan_comment_research_unit_dispatch dispatch ON dispatch.invocation_ref=d.origin_invocation_ref
             JOIN linggan_comment_research_unit unit USING(unit_ref)
             JOIN linggan_ai_batch_item batch_item ON batch_item.item_ref=unit.item_ref
             WHERE batch_item.batch_ref=$1 AND d.domain_ref=$2
             ORDER BY d.created_at,d.problem_ref",
        )
        .bind(origin)
        .bind(domain)
        .fetch_all(&mut **tx)
        .await
        .map_err(FoundationError::from)?,
        None => sqlx::query_scalar(
            "SELECT problem_ref FROM linggan_comment_problem_definition
             WHERE domain_ref=$1 AND origin_invocation_ref IS NOT NULL
             ORDER BY created_at DESC,problem_ref",
        )
        .bind(domain)
        .fetch_all(&mut **tx)
        .await
        .map_err(FoundationError::from)?,
    };
    let candidates: Vec<Uuid> = scope
        .into_iter()
        .filter(|problem| states.get(problem).map(String::as_str) == Some("candidate"))
        .collect();
    let mut pairs: BTreeSet<[Uuid; 2]> = BTreeSet::new();
    let mut involved: BTreeSet<Uuid> = BTreeSet::new();
    let (mut paired, mut unvectored, mut deferred) = (0usize, 0usize, 0usize);
    for (index, candidate) in candidates.iter().enumerate() {
        let Some(query) = vector::problem_vector_in(tx, *candidate, revision).await? else {
            unvectored += 1;
            continue;
        };
        let neighbours = vector::nearest_in(
            tx,
            domain,
            revision,
            &query,
            PAIR_TOP_K + 1,
            Some(PAIR_FLOOR),
        )
        .await?;
        let mut next_pairs = pairs.clone();
        let mut next_involved = involved.clone();
        for (neighbour, _) in neighbours
            .into_iter()
            .filter(|(neighbour, _)| neighbour != candidate && states.contains_key(neighbour))
            .take(PAIR_TOP_K)
        {
            let pair = if candidate < &neighbour {
                [*candidate, neighbour]
            } else {
                [neighbour, *candidate]
            };
            next_pairs.insert(pair);
            next_involved.extend(pair);
        }
        if next_pairs.len() > VECTOR_PAIRS_MAX || next_involved.len() > VECTOR_PROBLEMS_MAX {
            deferred = candidates.len() - index;
            break;
        }
        if next_pairs.len() > pairs.len() {
            paired += 1;
        }
        pairs = next_pairs;
        involved = next_involved;
    }
    // Aliases follow catalog order (oldest first), as in every other catalog the model sees.
    let problems: Vec<Uuid> = sqlx::query_scalar(
        "SELECT problem_ref FROM linggan_comment_problem_definition
         WHERE problem_ref=ANY($1) ORDER BY created_at,problem_ref",
    )
    .bind(involved.iter().copied().collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await
    .map_err(FoundationError::from)?;
    let position: BTreeMap<Uuid, usize> = problems
        .iter()
        .enumerate()
        .map(|(index, problem)| (*problem, index + 1))
        .collect();
    let keyed = pairs
        .into_iter()
        .map(|[a, b]| {
            let (left, right) = (
                position[&a].min(position[&b]),
                position[&a].max(position[&b]),
            );
            let refs = if position[&a] < position[&b] {
                [a, b]
            } else {
                [b, a]
            };
            (format!("q{left}-{right}"), refs)
        })
        .collect();
    Ok(ProposedPairs {
        problems,
        pairs: keyed,
        stats: json!({
            "candidatesInScope": candidates.len(),
            "pairedCandidates": paired,
            "unvectoredCandidates": unvectored,
            "deferredCandidates": deferred,
        }),
    })
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    pairing: &Pairing,
) -> Result<Preparation, ExecutorError> {
    let InputRef::CommentProblemConsolidation { domain_ref: domain } = item.input else {
        return Err(ExecutorError::Invalid);
    };
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_in(&mut tx).await? {
        return Ok(Preparation::Skip("batch_cancelled"));
    }
    let linked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_comment_problem_consolidation_batch
         WHERE batch_ref=$1 AND domain_ref=$2)",
    )
    .bind(item.batch_ref)
    .bind(domain)
    .fetch_one(&mut *tx)
    .await?;
    if !linked {
        return Err(ExecutorError::Invalid);
    }
    admission::check_queue_configuration(&mut tx, item.task_key, item.task_config_ref, true)
        .await?;
    admission::check_queue_input_scope(&mut tx, item.task_key, item.task_config_ref, &item.input)
        .await?;
    redirect::lock_in(&mut tx, domain).await?;
    let states: BTreeMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT current.problem_ref,current.state FROM linggan_comment_problem_current current
         JOIN linggan_comment_problem_definition definition USING(problem_ref)
         WHERE current.domain_ref=$1 AND definition.origin_invocation_ref IS NOT NULL
         AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=current.problem_ref)",
    )
    .bind(domain)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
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
    let (problems, pairs, pairing_receipt, listed) = match pairing {
        Pairing::Full => {
            if candidate_count > CONSOLIDATE_FULL_MAX || states.len() > catalog::CATALOG_FULL_MAX {
                return Ok(Preparation::Skip("comment_catalog_too_large"));
            }
            let mut pairs = BTreeMap::new();
            for (left_index, left) in catalog_order.iter().enumerate() {
                for (right_index, right) in catalog_order.iter().enumerate().skip(left_index + 1) {
                    if states[&left.problem_ref] == "candidate"
                        || states[&right.problem_ref] == "candidate"
                    {
                        let key = format!("q{}-{}", left_index + 1, right_index + 1);
                        pairs.insert(key, [left.problem_ref, right.problem_ref]);
                    }
                }
            }
            (catalog_order, pairs, json!({"pairingMode":"full"}), false)
        }
        Pairing::Vector { revision } => {
            let proposed = vector_pairs_in(&mut tx, item, domain, revision, &states).await?;
            if proposed.pairs.is_empty() {
                return Ok(Preparation::Skip("comment_consolidation_no_pairs"));
            }
            let by_ref: BTreeMap<Uuid, _> = catalog_order
                .into_iter()
                .map(|problem| (problem.problem_ref, problem))
                .collect();
            let shown = proposed
                .problems
                .iter()
                .map(|problem| by_ref.get(problem).cloned().ok_or(ExecutorError::Invalid))
                .collect::<Result<Vec<_>, _>>()?;
            let mut receipt = proposed.stats;
            receipt["pairingMode"] = json!("vector");
            receipt["modelRevision"] = json!(revision);
            (shown, proposed.pairs, receipt, true)
        }
    };
    let entries: Vec<_> = catalog::entries(&problems)
        .into_iter()
        .zip(&problems)
        .map(|(entry, problem)| json!({
            "ref":entry.alias, "state":states[&problem.problem_ref], "label":entry.label,
            "actor":entry.actor, "goal":entry.goal, "barrier":entry.barrier, "context":entry.context,
        }))
        .collect();
    let fingerprint = content_hash(&json!([entries, pairs]).to_string());
    let call = research_call::prepare_in(
        &mut tx,
        item,
        secrets,
        research_call::Input {
            contract: CONSOLIDATION_CONTRACT,
            reference: item.batch_ref,
            fingerprint: &fingerprint,
            payload: if listed {
                let aliases: BTreeMap<Uuid, String> = catalog::entries(&problems)
                    .into_iter()
                    .zip(&problems)
                    .map(|(entry, problem)| (problem.problem_ref, entry.alias))
                    .collect();
                let listed_pairs: Vec<Value> = pairs
                    .iter()
                    .map(|(key, [left, right])| {
                        json!({"pairKey":key,"left":aliases[left],"right":aliases[right]})
                    })
                    .collect();
                json!({"contract":CONSOLIDATION_CONTRACT,"catalog":entries,"pairs":listed_pairs,
                    "responseRequirements":format!("{CONSOLIDATION_RESPONSE_REQUIREMENTS}\n{CONSOLIDATION_LISTED_PAIRS_REQUIREMENT}")})
            } else {
                json!({"contract":CONSOLIDATION_CONTRACT,"catalog":entries,
                    "responseRequirements":CONSOLIDATION_RESPONSE_REQUIREMENTS})
            },
            response_schema: ResponseSchema {
                name: "comment_problem_consolidation".into(),
                schema: consolidation_schema(),
            },
            material_class: "comment_material",
        },
    )
    .await?;
    let (mode, revision) = match pairing {
        Pairing::Full => ("full", None),
        Pairing::Vector { revision } => ("vector", Some(revision.as_str())),
    };
    sqlx::query(
        "INSERT INTO linggan_comment_problem_consolidation_dispatch(invocation_ref,item_ref,pairs,pairing_mode,pairing_model_revision)
         VALUES($1,$2,$3,$4,$5)",
    )
    .bind(call.invocation)
    .bind(item.item_ref)
    .bind(sqlx::types::Json(&pairs))
    .bind(mode)
    .bind(revision)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Preparation::Ready(Box::new(Prepared {
        call,
        domain,
        pairing: pairing_receipt,
    })))
}

pub(super) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    let pairing = match pairing_for(db, item, adapter).await {
        Ok(Ok(pairing)) => pairing,
        Ok(Err(reason)) => return item.skip_unattempted(db, reason).await,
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
    let decisions = response
        .filter(|response| allowed && response.ok)
        .and_then(|response| response.text.as_deref())
        .and_then(|text| accept_consolidation(text, &pairs.keys().cloned().collect()).ok());
    let decided = decisions.as_deref().unwrap_or_default();
    let redirects = if decisions.is_some() {
        redirect::apply_in(&mut tx, prepared.domain, invocation, &pairs, decided).await?
    } else {
        Default::default()
    };
    let success = decisions.is_some();
    let failure = research_call::failure(response, allowed, success, "ai_source_unavailable");
    let mut result = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    result["executorReceipt"] = json!(item.lease_token);
    result["promptVersion"] = json!(prepared.call.prompt_version_ref);
    if success {
        // The frozen dispatch already maps pair keys to definitions. Store only the verdict
        // and apply outcome here, without retaining model-generated reason text.
        result["pairDecisions"] = json!(decided.iter().map(|decision| {
            let application = if redirects.contains(&decision.pair_key) {
                "redirect_applied"
            } else if decision.verdict == Verdict::Same {
                "pair_no_longer_current"
            } else {
                "kept_separate"
            };
            json!({"pairKey":decision.pair_key,"verdict":decision.verdict,"application":application})
        }).collect::<Vec<_>>());
    }
    receipt::observe_in(&mut tx, invocation, response).await?;
    finish_invocation_in(&mut tx, invocation, response, success, failure, &result).await?;
    let mut output: Value = json!({
        "methodVersion":CONSOLIDATION_CONTRACT,
        "decidedPairs":decided.len(),
        "redirects":redirects.len(),
        "askedPairs":pairs.len(),
    });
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
