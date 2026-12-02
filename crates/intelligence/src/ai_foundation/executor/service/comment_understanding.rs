//! T1/T2 for one research unit: one model call over the comments of one work.
//!
//! Prepare freezes what the call sees (the L1 context, the catalog, the targets still eligible)
//! and records it before dispatch. Settle re-checks the sources, admits the output piece by piece
//! and writes results, Problems and support in the one transaction that settles the invocation.
use super::super::{
    ExecutorError,
    queue::ClaimedItem,
    receipt::{self, ItemResult},
};
use crate::{
    ai_foundation::{
        TaskKey, admission,
        batch_store::InputRef,
        comment_understanding::{
            self as understanding, CONTRACT, TargetFrame, TargetInput,
            catalog::{self, CATALOG_FULL_MAX},
            publish, read_target_in, recall, target_alias, unit,
            vector::{self, CATALOG_RECALL_CAP, Purpose, RECALL_TOP_K, VectorError},
        },
        store::FoundationError,
        transport::ResponseSchema,
    },
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    pi_adapter::{PiAdapter, PiRequest, PiResponse, safe_result},
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

struct Prepared {
    invocation: Uuid,
    request: PiRequest,
    unit_ref: Uuid,
    prompt_version_ref: Uuid,
    sent_comments: Vec<String>,
    catalog: Value,
}

/// Transient recall queries for one unit (G4): each target's research text hash and vector.
/// They live only for this execution and are never written anywhere.
struct Recall {
    revision: String,
    queries: HashMap<Uuid, (String, String)>,
}

/// What happens to a unit before its preparation transaction.
enum Before {
    /// Prepare with this recall, or with the whole catalog (`None`).
    Prepare(Option<Recall>),
    /// Not ready yet; wait without charging (definition vectors still missing).
    Defer(&'static str),
    /// Skip before any model call (the runtime is backing off, failed, or out of budget).
    Skip(&'static str),
}

/// Prepares recall before any transaction holds locks. The whole catalog is used when it is
/// within the full limit, recall is not qualified, the item would be refused anyway, or the
/// `comment_embedding` gate is closed (an oversized catalog is then skipped exactly as before
/// G4). Definition vectors are filled by the executor's maintenance step, never here; only the
/// unit's own comment texts are encoded, under lease renewal.
async fn recall_for(
    db: &Database,
    item: &ClaimedItem,
    adapter: &PiAdapter,
) -> Result<Before, ExecutorError> {
    let InputRef::CommentResearchUnit { unit_ref } = item.input else {
        return Err(ExecutorError::Invalid);
    };
    let mut tx = db.pool().begin().await.map_err(FoundationError::from)?;
    // A unit that its own admission would defer encodes nothing: preparation reports the
    // denial, and a deferred unit must not be charged again on every retry.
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
        Err(FoundationError::AdmissionDenied(_)) => return Ok(Before::Prepare(None)),
        Err(error) => return Err(error.into()),
    }
    let unit = unit::load_in(&mut tx, unit_ref).await?;
    if catalog::count_in(&mut tx, unit.domain_ref).await? <= CATALOG_FULL_MAX
        || !recall::recall_qualified(adapter.wemm_revision())
    {
        return Ok(Before::Prepare(None));
    }
    match vector::readiness_in(&mut tx).await? {
        vector::Readiness::Closed => return Ok(Before::Prepare(None)),
        vector::Readiness::BackingOff | vector::Readiness::BudgetExhausted => {
            return Ok(Before::Skip("comment_embedding_unavailable"));
        }
        vector::Readiness::Open => {}
    }
    let texts = recall_texts_in(&mut tx, &unit).await?;
    tx.rollback().await.map_err(FoundationError::from)?;
    if vector::missing_count(db, unit.domain_ref, adapter.wemm_revision())
        .await
        .map_err(vector_failure)?
        > 0
    {
        return Ok(Before::Defer("comment_vectors_pending"));
    }
    if texts.is_empty() {
        return Ok(Before::Prepare(None));
    }
    let bodies: Vec<String> = texts.iter().map(|(_, text)| text.clone()).collect();
    let encoded = super::super::dispatch::renewing(
        db,
        item,
        vector::embed(db, adapter, unit.domain_ref, Purpose::RecallQuery, &bodies),
    )
    .await;
    let vectors = match encoded {
        Ok(vectors) => vectors,
        Err(VectorError::Foundation(error)) => return Err(error.into()),
        Err(VectorError::Denied(_) | VectorError::Runtime(_)) => {
            return Ok(Before::Skip("comment_embedding_unavailable"));
        }
    };
    Ok(Before::Prepare(Some(Recall {
        revision: adapter.wemm_revision().to_owned(),
        queries: texts
            .into_iter()
            .zip(vectors)
            .map(|((request, text), vector)| {
                (
                    request,
                    (content_hash(&text), vector::vector_literal(&vector)),
                )
            })
            .collect(),
    })))
}

fn vector_failure(error: VectorError) -> ExecutorError {
    match error {
        VectorError::Foundation(error) => error.into(),
        _ => ExecutorError::Invalid,
    }
}

/// The cleaned text of every unsettled target that can still be read.
async fn recall_texts_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    unit: &unit::Unit,
) -> Result<Vec<(Uuid, String)>, ExecutorError> {
    let mut texts = Vec::new();
    for frozen in unit.targets.iter().filter(|target| !target.settled) {
        if let Ok(target) = read_target_in(
            tx,
            unit.domain_ref,
            unit.work_ref,
            frozen.source_ref,
            frozen.role,
            &frozen.knowledge_cutoff,
        )
        .await?
        {
            texts.push((frozen.request_ref, target.cleaned.text));
        }
    }
    Ok(texts)
}

fn denied(reason: &str) -> ExecutorError {
    FoundationError::AdmissionDenied(vec![reason.into()]).into()
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    recall: Option<&Recall>,
) -> Result<Prepared, ExecutorError> {
    let InputRef::CommentResearchUnit { unit_ref } = item.input else {
        return Err(ExecutorError::Invalid);
    };
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_in(&mut tx).await? {
        return Err(denied("batch_cancelled"));
    }
    admission::check_queue_configuration(
        &mut tx,
        TaskKey::CommentUnderstanding,
        item.task_config_ref,
        true,
    )
    .await?;
    admission::check_queue_input_scope(
        &mut tx,
        TaskKey::CommentUnderstanding,
        item.task_config_ref,
        &item.input,
    )
    .await?;
    let unit = unit::load_in(&mut tx, unit_ref).await?;
    let linked: bool = sqlx::query_scalar(
        "SELECT $2=(SELECT item_ref FROM linggan_comment_research_unit WHERE unit_ref=$1)
          AND NOT EXISTS(SELECT 1 FROM linggan_comment_research_unit_target ut
           JOIN linggan_comment_research_request r ON r.request_ref=ut.request_ref
           WHERE ut.unit_ref=$1 AND NOT (r.task_config_ref=$3 AND r.batch_ref=$4 AND r.method_version=$5))",
    )
    .bind(unit_ref)
    .bind(item.item_ref)
    .bind(item.task_config_ref)
    .bind(item.batch_ref)
    .bind(CONTRACT)
    .fetch_one(&mut *tx)
    .await?;
    if !linked || unit.item_ref != item.item_ref {
        return Err(ExecutorError::Invalid);
    }

    // Only comments that are still researchable are sent; the others fail on their own.
    let mut sent = Vec::new();
    let mut withheld = Vec::new();
    for frozen in unit.targets.iter().filter(|target| !target.settled) {
        match read_target_in(
            &mut tx,
            unit.domain_ref,
            unit.work_ref,
            frozen.source_ref,
            frozen.role,
            &frozen.knowledge_cutoff,
        )
        .await?
        {
            Ok(target) => sent.push((frozen, target)),
            Err(_) => withheld.push(frozen),
        }
    }
    if sent.is_empty() {
        return Err(denied("ai_source_unavailable"));
    }
    let work_context = unit::l1_card_in(&mut tx, unit.l1_request_ref)
        .await?
        .as_ref()
        .and_then(understanding::work_context)
        .ok_or_else(|| denied("comment_l1_unavailable"))?;
    let (problems, recalled, catalog_receipt) = catalog_in(&mut tx, &unit, &sent, recall).await?;
    let catalog_refs: Vec<Uuid> = problems.iter().map(|p| p.problem_ref).collect();
    let inputs: Vec<TargetInput> = sent
        .iter()
        .map(|(frozen, target)| TargetInput {
            alias: target_alias(frozen.position as usize - 1),
            research_text: target.cleaned.text.clone(),
            parent_context: target.parent.payload(),
        })
        .collect();
    let fingerprint = content_hash(
        &json!([
            unit.l1_request_ref,
            catalog_refs,
            sent.iter()
                .map(|(_, target)| target.input_hash())
                .collect::<Vec<_>>(),
        ])
        .to_string(),
    );
    let payload = understanding::payload(&work_context, &catalog::entries(&problems), &inputs);
    let super::research_call::Call {
        invocation,
        request,
        prompt_version_ref,
    } = super::research_call::prepare_in(
        &mut tx,
        item,
        secrets,
        super::research_call::Input {
            contract: CONTRACT,
            reference: unit_ref,
            fingerprint: &fingerprint,
            payload,
            response_schema: ResponseSchema {
                name: "comment_understanding".into(),
                schema: understanding::response_schema(),
            },
            material_class: "comment_material",
        },
    )
    .await?;
    unit::record_dispatch_in(&mut tx, unit_ref, invocation, &catalog_refs, recalled).await?;
    for frozen in withheld {
        publish::write_failure_in(
            &mut tx,
            frozen.request_ref,
            invocation,
            "ai_source_unavailable",
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Prepared {
        invocation,
        request,
        unit_ref,
        prompt_version_ref,
        sent_comments: sent
            .into_iter()
            .flat_map(|(_, target)| [target.raw_text, target.cleaned.text])
            .collect(),
        catalog: catalog_receipt,
    })
}

/// The catalog a unit shows and the live catalog's size: the whole live catalog within the full
/// limit; past it, the recall selection (G4), or a skip exactly as before G4 when recall was not
/// prepared.
async fn catalog_in<'a>(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    unit: &unit::Unit,
    sent: &[(&unit::FrozenTarget, understanding::Target)],
    recall: Option<&'a Recall>,
) -> Result<(Vec<catalog::CatalogProblem>, Option<&'a str>, Value), ExecutorError> {
    let mut problems = catalog::read_in(tx, unit.domain_ref).await?;
    let total = problems.len();
    let receipt = |mode: &str, shown: usize| json!({"catalogMode": mode, "catalogShown": shown, "catalogTotal": total});
    if total <= CATALOG_FULL_MAX {
        return Ok((problems, None, receipt("full", total)));
    }
    let recall = recall.ok_or_else(|| denied("comment_catalog_too_large"))?;
    let mut rankings = Vec::new();
    for (frozen, target) in sent {
        let query = recall
            .queries
            .get(&frozen.request_ref)
            .filter(|(hash, _)| *hash == content_hash(&target.cleaned.text))
            .map(|(_, query)| query)
            .ok_or_else(|| denied("comment_recall_input_changed"))?;
        let nearest = vector::nearest_in(
            tx,
            unit.domain_ref,
            &recall.revision,
            query,
            RECALL_TOP_K,
            None,
        )
        .await?;
        rankings.push(nearest.into_iter().map(|(problem, _)| problem).collect());
    }
    let supported: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT problem_ref FROM linggan_comment_problem_support WHERE domain_ref=$1 AND work_ref=$2",
    )
    .bind(unit.domain_ref)
    .bind(unit.work_ref)
    .fetch_all(&mut **tx)
    .await
    .map_err(FoundationError::from)?
    .into_iter()
    .collect();
    let supported: Vec<Uuid> = problems
        .iter()
        .map(|problem| problem.problem_ref)
        .filter(|problem| supported.contains(problem))
        .collect();
    let chosen = recall::select(&supported, &rankings, CATALOG_RECALL_CAP);
    problems.retain(|problem| chosen.contains(&problem.problem_ref));
    let mut receipt = receipt("recall", problems.len());
    receipt["rejectedDefinitions"] =
        json!(vector::rejected_count_in(tx, unit.domain_ref, &recall.revision).await?);
    Ok((problems, Some(recall.revision.as_str()), receipt))
}

pub(super) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    let recall = match recall_for(db, item, adapter).await {
        Ok(Before::Prepare(recall)) => recall,
        Ok(Before::Defer(reason)) => return item.defer(db, reason).await,
        Ok(Before::Skip(reason)) => return item.skip_unattempted(db, reason).await,
        Err(error) => return super::super::preparation::handle(db, item, error).await,
    };
    let prepared = match prepare(db, item, secrets, recall.as_ref()).await {
        Ok(value) => value,
        Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(reasons))) => {
            match reasons
                .first()
                .map(String::as_str)
                .unwrap_or("admission_denied")
            {
                "ai_source_unavailable" => {
                    item.skip_unattempted(db, "ai_source_unavailable").await?
                }
                "comment_l1_unavailable" => {
                    item.skip_unattempted(db, "comment_l1_unavailable").await?
                }
                "comment_catalog_too_large" => {
                    item.skip_unattempted(db, "comment_catalog_too_large")
                        .await?
                }
                reason => item.defer(db, reason).await?,
            }
            return Ok(());
        }
        Err(error) => return super::super::preparation::handle(db, item, error).await,
    };
    let response = super::super::dispatch::call(db, item, adapter, &prepared.request).await;
    receipt::finalize(db, item, prepared.invocation, response.as_ref(), || {
        settle(db, item, &prepared, response.as_ref())
    })
    .await
}

/// The adapter reports an output cut off by the token limit as a failed call, not as a short
/// answer, so a cut-off unit is recognized by its failure and finish reason.
fn is_truncated(response: &PiResponse) -> bool {
    response.failure_code.as_deref() == Some("output_limit")
        || response
            .diagnostic
            .as_ref()
            .and_then(|d| d.finish_reason.as_deref())
            == Some("length")
}

async fn settle(
    db: &Database,
    item: &ClaimedItem,
    prepared: &Prepared,
    response: Option<&PiResponse>,
) -> Result<(), ExecutorError> {
    let (mut tx, cancelled) = receipt::lock_in(db, item, prepared.invocation, response).await?;
    let unit = unit::load_in(&mut tx, prepared.unit_ref).await?;
    let catalog_refs = unit::dispatch_in(&mut tx, prepared.unit_ref, prepared.invocation)
        .await?
        .ok_or(ExecutorError::Invalid)?;
    // The targets that were sent are those with no result yet; any that can no longer be read are
    // withheld, so a comment withdrawn during the call never gets a published result.
    let mut frames = Vec::new();
    let mut withheld = Vec::new();
    for frozen in unit.targets.iter().filter(|target| !target.settled) {
        match read_target_in(
            &mut tx,
            unit.domain_ref,
            unit.work_ref,
            frozen.source_ref,
            frozen.role,
            &frozen.knowledge_cutoff,
        )
        .await?
        {
            Ok(target) => frames.push(TargetFrame {
                alias: target_alias(frozen.position as usize - 1),
                raw_text: target.raw_text,
                cleaned: target.cleaned,
            }),
            Err(_) => withheld.push(frozen),
        }
    }
    // A withdrawn definition was visible to the provider and may be repeated anywhere in
    // the response. Preserve the usage receipt without admitting that response.
    let catalog_withdrawn: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_comment_problem_withdrawn_source WHERE problem_ref=ANY($1))",
    )
    .bind(&catalog_refs)
    .fetch_one(&mut *tx)
    .await?;
    let allowed = !cancelled
        && !catalog_withdrawn
        && admission::check_queue_configuration(&mut tx, item.task_key, item.task_config_ref, true)
            .await
            .is_ok()
        && admission::check_queue_input_scope(
            &mut tx,
            item.task_key,
            item.task_config_ref,
            &item.input,
        )
        .await
        .is_ok();
    let aliases: HashSet<String> = (0..catalog_refs.len())
        .map(understanding::catalog_alias)
        .collect();
    let sent_comments: Vec<_> = prepared.sent_comments.iter().map(String::as_str).collect();
    let admitted = if !allowed {
        None
    } else if response.is_some_and(is_truncated) {
        Some(Err("unit_truncated"))
    } else {
        response.filter(|r| r.ok).map(|r| {
            match r
                .text
                .as_deref()
                .map(|text| understanding::accept_unit(text, &frames, &sent_comments, &aliases))
            {
                Some(Ok(unit)) => Ok(unit),
                _ => Err("unit_output_invalid"),
            }
        })
    };
    let mut success = matches!(admitted, Some(Ok(_)));
    let mut failure =
        super::research_call::failure(response, allowed, success, "comment_publication_withheld");
    if let Some(Err(code)) = &admitted {
        failure = Some(code);
    }
    let published = match admitted {
        Some(Ok(accepted)) => {
            let published = publish::publish_in(
                &mut tx,
                &unit,
                prepared.invocation,
                &catalog_refs,
                &accepted,
            )
            .await?;
            for frozen in &withheld {
                publish::write_failure_in(
                    &mut tx,
                    frozen.request_ref,
                    prepared.invocation,
                    "comment_publication_withheld",
                )
                .await?;
            }
            Some(published)
        }
        _ => {
            let code = failure.unwrap_or("ai_output_invalid");
            let unsettled = unit.targets.iter().filter(|target| !target.settled);
            for frozen in unsettled {
                publish::write_failure_in(&mut tx, frozen.request_ref, prepared.invocation, code)
                    .await?;
            }
            None
        }
    };
    if published
        .as_ref()
        .is_some_and(|result| result.accepted == 0)
    {
        success = false;
        failure = Some(if frames.is_empty() {
            "comment_publication_withheld"
        } else {
            "unit_output_invalid"
        });
    }
    let mut result = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    result["executorReceipt"] = json!(item.lease_token);
    result["unitRef"] = json!(prepared.unit_ref);
    result["promptVersion"] = json!(prepared.prompt_version_ref);
    receipt::observe_in(&mut tx, prepared.invocation, response).await?;
    finish_invocation_in(
        &mut tx,
        prepared.invocation,
        response,
        success,
        failure,
        &result,
    )
    .await?;
    let safe_output: Value = match &published {
        Some(p) => json!({
            "unitRef": prepared.unit_ref, "methodVersion": CONTRACT,
            "acceptedTargets": p.accepted, "rejectedTargets": p.rejected,
            "newProblems": p.new_problems, "newCandidates": p.new_candidates, "withheldTargets": withheld.len(),
            "ignoredEntries": p.ignored_entries, "catalog": prepared.catalog,
        }),
        None => json!({"unitRef": prepared.unit_ref, "methodVersion": CONTRACT}),
    };
    receipt::write_item_in(
        &mut tx,
        item,
        ItemResult {
            success,
            cancelled,
            output: success.then_some(&safe_output),
            failure,
            counts_as_failure: !success
                && allowed
                && !receipt::not_dispatched(response)
                && failure != Some("comment_publication_withheld"),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
