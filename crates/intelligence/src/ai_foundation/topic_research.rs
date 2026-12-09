//! Own frozen topic windows and their assignment units.
pub use super::topic_research_packet::replay_author;
use super::{
    TaskKey,
    batch_store::{self, BatchKind},
    selected_collection_scope,
    store::{Command, FoundationError},
    topic_comment_source,
    topic_research_automation::units,
    topic_research_packet::assignment_unit,
};
use crate::{
    topic_map_research::{self as source, ResearchInput},
    topic_map_research_analysis::{AUTHOR_ASSIGNMENT_METHOD, METHOD_VERSION},
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub const CONTRACT: &str = "topic-research-stage.v1";
pub const CURRENT_TASKS: [TaskKey; 1] = [TaskKey::TopicResearch];
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Start {
    pub command_ref: Uuid,
    pub domain_ref: Uuid,
    pub work_refs: Vec<Uuid>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub run_ref: Uuid,
    pub window_count: usize,
    pub stage_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_works: Vec<WorkEligibility>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkEligibility {
    pub work_ref: Uuid,
    pub reason: Option<String>,
}

mod eligibility;
pub use eligibility::read as read_eligibility;
fn source_error(error: source::ResearchError) -> FoundationError {
    match error {
        source::ResearchError::Database(e) => FoundationError::Database(e),
        _ => FoundationError::AdmissionDenied(vec!["ai_source_unavailable".into()]),
    }
}
pub async fn start(db: &Database, request: &Start) -> Result<Receipt, FoundationError> {
    start_with_kind(db, request, BatchKind::Interactive, None).await
}

pub(crate) async fn start_with_kind(
    db: &Database,
    request: &Start,
    kind: BatchKind,
    expected_core: Option<Uuid>,
) -> Result<Receipt, FoundationError> {
    let expected: Vec<_> = expected_core
        .zip(request.work_refs.first().copied())
        .map(|(core, work)| (work, core))
        .into_iter()
        .collect();
    start_inner(db, request, kind, &expected, None).await
}

pub(super) async fn start_author_group(
    db: &Database,
    request: &Start,
    expected: &[(Uuid, Uuid)],
) -> Result<Receipt, FoundationError> {
    start_inner(db, request, BatchKind::Automatic, expected, None).await
}

pub(super) async fn retry_automatic(
    db: &Database,
    request: &Start,
    core: Uuid,
    previous_window: Uuid,
) -> Result<Receipt, FoundationError> {
    let work = *request.work_refs.first().ok_or(FoundationError::Invalid)?;
    start_inner(db, request, BatchKind::Automatic, &[(work, core)], Some(previous_window)).await
}

async fn start_inner(
    db: &Database,
    request: &Start,
    kind: BatchKind,
    expected: &[(Uuid, Uuid)],
    previous_window: Option<Uuid>,
) -> Result<Receipt, FoundationError> {
    let requested: std::collections::BTreeSet<_> = request.work_refs.iter().copied().collect();
    if !matches!(kind, BatchKind::Interactive | BatchKind::Automatic)
        || request.work_refs.is_empty() || request.work_refs.len() > 10
        || request.work_refs.iter().any(Uuid::is_nil)
        || requested.len() != request.work_refs.len()
        || kind == BatchKind::Automatic && (
            expected.len() != requested.len()
            || expected.iter().map(|(work, _)| *work).collect::<std::collections::BTreeSet<_>>() != requested
        )
    {
        return Err(FoundationError::Invalid);
    }
    let mut command = Command::begin(db, request.command_ref, "topic_research", request).await?;
    if let Some(receipt) = command.replay()? {
        return Ok(receipt);
    }

    let collection_run_ref = collection_scope_in(&mut command.tx, request, kind).await?;
    let config = units::active_config_in(&mut command.tx).await?;
    let cutoff = linggan_evidence::research_dossier::cutoff_in(&mut command.tx, None).await?;
    let (mut windows, mut skipped) = eligible_author_windows(
        &mut command.tx, request, config, &cutoff, expected, previous_window, collection_run_ref,
    ).await?;
    if windows.len() > 50 {
        return Err(FoundationError::AdmissionDenied(vec!["research_scope_too_large".into()]));
    }

    let group_limit = if kind == BatchKind::Automatic {
        let pending: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT s.item_ref) FROM linggan_topic_research_run r
             JOIN linggan_topic_research_window w USING(run_ref)
             JOIN linggan_topic_research_stage s USING(window_ref)
             JOIN linggan_ai_batch_item i USING(item_ref)
             JOIN linggan_ai_batch b USING(batch_ref)
             JOIN linggan_ai_batch_item_control c USING(item_ref)
             WHERE r.domain_ref=$1 AND b.kind='automatic' AND c.state IN('pending','running')
              AND i.input_ref->>'collectionRunRef' IS NOT DISTINCT FROM $2::uuid::text",
        ).bind(request.domain_ref).bind(collection_run_ref).fetch_one(&mut *command.tx).await?;
        if pending >= 8 {
            return Err(FoundationError::AdmissionDenied(vec!["topic_automatic_queue_full".into()]));
        }
        (8 - pending) as usize
    } else {
        usize::MAX
    };
    let catalog = crate::topic_map_core::catalog_in(&mut command.tx, request.domain_ref).await
        .map_err(|error| match error {
            crate::model_settings::ModelError::Database(error) => FoundationError::Database(error),
            _ => FoundationError::Invalid,
        })?;
    let versions = topic_comment_source::catalog_versions(&catalog);
    let (system, instruction) = units::prompt_in(&mut command.tx, config).await?;
    let mut candidates = Vec::new();
    windows.sort_by_key(|window| request.work_refs.iter().position(|work| *work == window.work.work_ref));
    for mut input in windows {
        let reference = Uuid::new_v4();
        input.coverage["assignmentMethodVersion"] = json!(AUTHOR_ASSIGNMENT_METHOD);
        let packet = assignment_unit::source_packet(&mut command.tx, reference, &input, &catalog).await?;
        let mut manifest = source::author_assignment_manifest(&input);
        manifest["executionMode"] = json!("single_pass");
        manifest["singlePassPacketVersion"] = json!(2);
        manifest["catalogVersions"] = versions.clone();
        let hash = manifest["inputHash"].as_str().ok_or(FoundationError::Invalid)?.to_owned();
        candidates.push((reference, units::Window {
            work: input.work.work_ref,
            hash,
            cutoff: cutoff.clone(),
            manifest,
            packet,
        }));
    }
    let mut groups = Vec::new();
    while !candidates.is_empty() && groups.len() < group_limit {
        let take = units::fit_count(&candidates, &system, &instruction)?;
        if take == 0 {
            let (_, source) = candidates.remove(0);
            skipped.push(WorkEligibility { work_ref: source.work, reason: Some("ai_input_limit_before_dispatch".into()) });
        } else {
            groups.push(candidates.drain(..take).collect());
        }
    }
    if groups.is_empty() {
        return Err(FoundationError::AdmissionDenied(vec!["ai_input_limit_before_dispatch".into()]));
    }
    units::insert_groups(command, request.command_ref, request.domain_ref, config,
        kind, "author", &versions, groups, collection_run_ref, skipped).await
}
async fn collection_scope_in(
    tx: &mut Transaction<'_, Postgres>,
    request: &Start,
    kind: BatchKind,
) -> Result<Option<Uuid>, FoundationError> {
    if kind == BatchKind::Automatic {
        let enabled: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM linggan_topic_research_automation WHERE domain_ref=$1 FOR SHARE",
        )
        .bind(request.domain_ref).fetch_optional(&mut **tx).await?;
        if enabled != Some(true) {
            return Err(FoundationError::AdmissionDenied(vec!["topic_automation_disabled".into()]));
        }
        let mut selected = None;
        for work in &request.work_refs {
            selected = selected_collection_scope::queue_automatic_in(
                tx, request.domain_ref, *work,
            ).await?;
        }
        Ok(selected)
    } else {
        Ok(None)
    }
}

async fn eligible_author_windows(
    tx: &mut Transaction<'_, Postgres>,
    request: &Start,
    config: Uuid,
    cutoff: &str,
    expected: &[(Uuid, Uuid)],
    previous_window: Option<Uuid>,
    collection_run_ref: Option<Uuid>,
) -> Result<(Vec<ResearchInput>, Vec<WorkEligibility>), FoundationError> {
    if let Some(previous) = previous_window {
        let eligible: Option<(Uuid, Uuid, Uuid, Uuid, Uuid)> =
            sqlx::query_as(super::topic_research_automation::RETRY_CANDIDATES)
                .bind(previous).bind(AUTHOR_ASSIGNMENT_METHOD).bind(Option::<Uuid>::None)
                .bind(collection_run_ref).bind(Some(request.domain_ref))
                .bind(Some(request.work_refs.as_slice())).fetch_optional(&mut **tx).await?;
        if eligible != expected.first().map(|(work, core)| (
            request.domain_ref, *work, previous, *core, request.command_ref,
        )) {
            return Err(FoundationError::AdmissionDenied(vec!["topic_retry_not_available".into()]));
        }
    }
    let retry_core = previous_window.and_then(|_| expected.first().map(|(_, core)| *core));
    let (mut windows, results) = eligibility::qualify(
        tx, request.domain_ref, config, &request.work_refs, cutoff, retry_core,
    ).await?;
    let mut skipped: Vec<_> = results.into_iter().filter(|result| result.reason.is_some()).collect();
    if collection_run_ref.is_some() {
        let mut qualified = Vec::new();
        for window in windows {
            let work = window.work.work_ref;
            let Some(core) = expected.iter().find_map(|(target, core)| (*target == work).then_some(*core)) else {
                continue;
            };
            match super::content_understanding::check_selected_video_core_in(
                tx, request.domain_ref, work, core, cutoff,
            ).await {
                Ok(()) => qualified.push(window),
                Err(FoundationError::AdmissionDenied(reasons)) => {
                    skipped.push(WorkEligibility { work_ref: work, reason: reasons.into_iter().next() });
                }
                Err(error) => return Err(error),
            }
        }
        windows = qualified;
    }
    if !expected.is_empty() && previous_window.is_none() {
        let mut fresh = Vec::new();
        for window in windows {
            let work = window.work.work_ref;
            let core = expected.iter().find_map(|(target, core)| (*target == work).then_some(*core));
            let current = window.coverage["coreRef"].as_str();
            if core.is_none_or(|core| window.coverage["coreRef"] != json!(core)) {
                continue;
            }
            let prior: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM linggan_topic_research_window w
                 JOIN linggan_topic_research_run r USING(run_ref)
                 LEFT JOIN linggan_topic_research_result result USING(window_ref)
                 WHERE r.domain_ref=$1 AND w.input_refs#>>'{coverage,coreRef}'=$2
                 AND (w.input_refs->>'methodVersion'=$3
                   OR (w.input_refs->>'methodVersion'=$4 AND result.result_ref IS NOT NULL)))",
            )
            .bind(request.domain_ref).bind(current)
            .bind(AUTHOR_ASSIGNMENT_METHOD).bind(METHOD_VERSION)
            .fetch_one(&mut **tx).await?;
            if !prior {
                fresh.push(window);
            }
        }
        windows = fresh;
    }
    if windows.is_empty() {
        let reasons = skipped.iter().filter_map(|w| w.reason.clone()).collect::<std::collections::BTreeSet<_>>();
        return Err(FoundationError::AdmissionDenied(reasons.into_iter().collect()));
    }
    Ok((windows, skipped))
}

pub(crate) async fn frozen(db: &Database, window: Uuid) -> Result<ResearchInput, FoundationError> {
    let mut tx = db.pool().begin().await?;
    let input = frozen_in(&mut tx, window).await?;
    tx.commit().await?;
    Ok(input)
}

pub(crate) async fn frozen_in(
    tx: &mut Transaction<'_, Postgres>,
    window: Uuid,
) -> Result<ResearchInput, FoundationError> {
    let row=sqlx::query("SELECT w.work_ref,w.input_refs,r.domain_ref,COALESCE(w.input_refs->>'configRef',r.configurations->>0)::uuid AS config_ref,COALESCE(w.input_refs->>'assignmentSourceCutoff',to_char(r.knowledge_cutoff AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')) AS cutoff FROM linggan_topic_research_window w JOIN linggan_topic_research_run r USING(run_ref) WHERE window_ref=$1").bind(window).fetch_optional(&mut **tx).await?.ok_or(FoundationError::NotFound)?;
    let manifest: Value = row.get("input_refs");
    if manifest["inputContract"] == super::topic_comment_source::CONTRACT {
        let request = serde_json::from_value(manifest["semanticRequestRef"].clone())
            .map_err(|_| FoundationError::Invalid)?;
        let input = super::topic_comment_source::load_in(tx, request).await?;
        if input.hash != manifest["inputHash"].as_str().unwrap_or("")
            || input.domain["domainRef"] != serde_json::json!(row.get::<Uuid, _>("domain_ref"))
        {
            return Err(FoundationError::AdmissionDenied(vec![
                "ai_source_unavailable".into(),
            ]));
        }
        let mut input = input;
        input.coverage["executionMode"] = manifest["executionMode"].clone();
        return Ok(input);
    }
    let work: Uuid = row.get("work_ref");
    let refs = source::manifest_source_work_refs(work, &manifest);
    let loaded = source::load_inputs_for_works_at_in(
        tx,
        row.get("domain_ref"),
        row.get("config_ref"),
        &refs,
        &row.get::<String, _>("cutoff"),
    )
    .await
    .map_err(source_error)?;
    let mut input = source::restore_scoped_window(&loaded, work, &manifest)
        .ok_or_else(|| FoundationError::AdmissionDenied(vec!["ai_source_unavailable".into()]))?;
    input.coverage["executionMode"] = manifest["executionMode"].clone();
    input.coverage["reusedExtractionWindow"] = manifest["reusedExtractionWindow"].clone();
    Ok(input)
}
pub async fn read(db: &Database, domain: Uuid) -> Result<Value, FoundationError> {
    let rows=sqlx::query(concat!(include_str!("topic_research/observed_stages.sql"), "SELECT r.run_ref,r.work_refs,r.created_at::text AS created_at,count(DISTINCT w.window_ref) AS windows,bool_and(w.input_refs->>'executionMode'='single_pass') AS single_pass,count(*) FILTER(WHERE c.state='succeeded') AS succeeded,count(*) FILTER(WHERE c.state='failed' OR (c.state='skipped' AND c.failure_code IS DISTINCT FROM 'topic_assignment_not_required')) AS failed,count(*) FILTER(WHERE c.state IN('pending','running')) AS pending,jsonb_agg(jsonb_build_object('windowRef',w.window_ref,'workRef',w.work_ref,'stageNumber',c.stage_number,'taskKey',b.task_key,'sourceCount',(SELECT count(*) FROM linggan_topic_research_stage same_item WHERE same_item.item_ref=c.item_ref),'state',c.state,'failureCode',c.failure_code,'waitReason',c.wait_reason,'nextAttemptAt',schedule.next_attempt_at,'researchFailure',(SELECT result.core_json->>'researchFailure' FROM linggan_topic_research_result result WHERE result.window_ref=w.window_ref),'rejectedUnitCount',coalesce((SELECT jsonb_array_length(result.core_json->'rejectedUnits') FROM linggan_topic_research_result result WHERE result.window_ref=w.window_ref AND w.input_refs->>'executionMode'='single_pass'),0),'batchRef',b.batch_ref) ORDER BY w.window_ref,c.stage_number) AS stages FROM observed_stages c JOIN linggan_topic_research_run r USING(run_ref) JOIN linggan_topic_research_window w USING(window_ref) JOIN linggan_ai_batch_item item USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref) JOIN linggan_ai_batch_item_control schedule USING(item_ref) WHERE r.domain_ref=$1 GROUP BY r.run_ref ORDER BY r.created_at DESC,r.run_ref DESC LIMIT 30"))
        .bind(domain).fetch_all(db.pool()).await?;
    let summary:Value=sqlx::query_scalar(concat!(include_str!("topic_research/observed_stages.sql"), "SELECT jsonb_build_object('pendingStageCount',count(*) FILTER(WHERE c.state IN('pending','running')),'succeededStageCount',count(*) FILTER(WHERE c.state='succeeded'),'failedStageCount',count(*) FILTER(WHERE c.state='failed' OR (c.state='skipped' AND c.failure_code IS DISTINCT FROM 'topic_assignment_not_required'))) FROM observed_stages c WHERE c.domain_ref=$1")).bind(domain).fetch_one(db.pool()).await?;
    let points = super::topic_work_research_points::progress(db, domain).await?;
    Ok(
        json!({"summary":summary,"progress":{"assignments":summary,"workResearchPoints":points},"domainRef":domain,"methodVersion":CONTRACT,"runs":rows.iter().map(|r|json!({"runRef":r.get::<Uuid,_>("run_ref"),"executionMode":if r.get::<Option<bool>,_>("single_pass")==Some(true){"single_pass"}else{"legacy_four_stage"},"workRefs":r.get::<Vec<Uuid>,_>("work_refs"),"createdAt":r.get::<String,_>("created_at"),"windowCount":r.get::<i64,_>("windows"),"succeededStageCount":r.get::<i64,_>("succeeded"),"failedStageCount":r.get::<i64,_>("failed"),"pendingStageCount":r.get::<i64,_>("pending"),"stages":r.get::<Value,_>("stages")})).collect::<Vec<_>>()}),
    )
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cancel {
    pub command_ref: Uuid,
    pub domain_ref: Uuid,
    pub run_ref: Uuid,
}
pub async fn cancel(db: &Database, request: &Cancel) -> Result<Value, FoundationError> {
    let mut command =
        Command::begin(db, request.command_ref, "topic_research_cancel", request).await?;
    if let Some(receipt) = command.replay()? {
        return Ok(receipt);
    }
    let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_topic_research_run WHERE run_ref=$1 AND domain_ref=$2)").bind(request.run_ref).bind(request.domain_ref).fetch_one(&mut *command.tx).await?;
    if !exists {
        return Err(FoundationError::NotFound);
    }
    let batches:Vec<Uuid>=sqlx::query_scalar("SELECT DISTINCT i.batch_ref FROM linggan_topic_research_window w JOIN linggan_topic_research_stage s USING(window_ref) JOIN linggan_ai_batch_item i USING(item_ref) WHERE w.run_ref=$1 ORDER BY i.batch_ref").bind(request.run_ref).fetch_all(&mut *command.tx).await?;
    for batch in batches {
        batch_store::cancel_in(&mut command.tx, batch).await?;
    }
    command
        .finish(json!({"runRef":request.run_ref,"cancelRequested":true}))
        .await
}
