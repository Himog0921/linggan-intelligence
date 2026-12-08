//! Topic workflow ownership. Each work window queues one frozen model call.
pub use super::topic_research_packet::replay_author;
use super::{
    TaskKey,
    batch_store::{self, BatchInput, BatchKind, InputRef},
    selected_collection_scope,
    store::{Command, FoundationError},
    task_config::lock_setting,
};
use crate::topic_map_research::{self as source, ResearchInput};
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
    start_inner(db, request, kind, expected_core, None).await
}

pub(super) async fn retry_automatic(
    db: &Database,
    request: &Start,
    core: Uuid,
    previous_window: Uuid,
) -> Result<Receipt, FoundationError> {
    start_inner(
        db,
        request,
        BatchKind::Automatic,
        Some(core),
        Some(previous_window),
    )
    .await
}

/// Author v6 keeps the old prompt contract during P1, while the provider,
/// Skill and quota come from the same revision of the current task setting.
async fn author_v2_config_in(
    tx: &mut Transaction<'_, Postgres>,
    active: Uuid,
) -> Result<Uuid, FoundationError> {
    let selects_unit_prompt: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_ai_task_config cfg
         JOIN linggan_ai_selectable_prompt_version prompt ON prompt.version_ref=cfg.prompt_version_ref
         WHERE cfg.task_config_ref=$1)",
    ).bind(active).fetch_one(&mut **tx).await?;
    if !selects_unit_prompt {
        return Ok(active);
    }
    let legacy: Uuid = sqlx::query_scalar(
        "SELECT cfg.prompt_version_ref FROM linggan_topic_research_v2_config compatible
         JOIN linggan_ai_task_config cfg USING(task_config_ref)
         JOIN linggan_ai_prompt_version prompt ON prompt.version_ref=cfg.prompt_version_ref
         ORDER BY prompt.version_no DESC LIMIT 1",
    )
    .fetch_one(&mut **tx)
    .await?;
    let configuration: Uuid = sqlx::query_scalar(
        "SELECT md5('topic-assignment-v2-config:'||$1::uuid::text||':'||$2::uuid::text)::uuid",
    )
    .bind(active)
    .bind(legacy)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query("INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,skill_version_ref,
         execution_contract,material_columns,budget_mode,daily_token_limit,allowed_tools,origin,prompt_version_ref)
        SELECT $1,task_key,model_config_ref,skill_version_ref,execution_contract,material_columns,
               budget_mode,daily_token_limit,allowed_tools,'seed',$2
        FROM linggan_ai_task_config WHERE task_config_ref=$3 ON CONFLICT(task_config_ref) DO NOTHING")
        .bind(configuration).bind(legacy).bind(active).execute(&mut **tx).await?;
    Ok(configuration)
}

async fn start_inner(
    db: &Database,
    request: &Start,
    kind: BatchKind,
    expected_core: Option<Uuid>,
    previous_window: Option<Uuid>,
) -> Result<Receipt, FoundationError> {
    if !matches!(kind, BatchKind::Interactive | BatchKind::Automatic)
        || (kind == BatchKind::Automatic
            && (expected_core.is_none() || request.work_refs.len() != 1))
    {
        return Err(FoundationError::Invalid);
    }

    if request.work_refs.is_empty()
        || request.work_refs.len() > 10
        || request.work_refs.iter().any(Uuid::is_nil)
        || request
            .work_refs
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != request.work_refs.len()
    {
        return Err(FoundationError::Invalid);
    }
    let mut command = Command::begin(db, request.command_ref, "topic_research", request).await?;
    if let Some(receipt) = command.replay()? {
        return Ok(receipt);
    }
    if kind == BatchKind::Automatic {
        let enabled: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM linggan_topic_research_automation WHERE domain_ref=$1 FOR SHARE",
        )
        .bind(request.domain_ref)
        .fetch_optional(&mut *command.tx)
        .await?;
        if enabled != Some(true) {
            return Err(FoundationError::AdmissionDenied(vec![
                "topic_automation_disabled".into(),
            ]));
        }
    }
    let collection_run_ref = if kind == BatchKind::Automatic {
        selected_collection_scope::queue_automatic_in(
            &mut command.tx,
            request.domain_ref,
            request.work_refs[0],
        )
        .await?
    } else {
        None
    };
    let mut configurations = Vec::new();
    for task in CURRENT_TASKS {
        let revision: i64 =
            sqlx::query_scalar("SELECT revision FROM linggan_ai_task_setting WHERE task_key=$1")
                .bind(task.as_str())
                .fetch_one(&mut *command.tx)
                .await?;
        let active = lock_setting(&mut command.tx, task, revision).await?;
        configurations.push(author_v2_config_in(&mut command.tx, active).await?);
    }
    let cutoff = linggan_evidence::research_dossier::cutoff_in(&mut command.tx, None).await?;
    if let Some(core) = expected_core.filter(|_| collection_run_ref.is_some()) {
        super::content_understanding::check_selected_video_core_in(
            &mut command.tx,
            request.domain_ref,
            request.work_refs[0],
            core,
            &cutoff,
        )
        .await?;
    }
    let (windows, eligibility) = eligibility::qualify(
        &mut command.tx,
        request.domain_ref,
        configurations[0],
        &request.work_refs,
        &cutoff,
        expected_core,
    )
    .await?;
    let (skipped_works, accepted): (Vec<_>, Vec<_>) = eligibility
        .into_iter()
        .partition(|work| work.reason.is_some());
    if accepted.is_empty() {
        let reasons = skipped_works
            .iter()
            .filter_map(|work| work.reason.clone())
            .collect::<std::collections::BTreeSet<_>>();
        return Err(FoundationError::AdmissionDenied(
            reasons.into_iter().collect(),
        ));
    }
    let work_refs: Vec<_> = accepted.into_iter().map(|work| work.work_ref).collect();
    if let Some(previous) = previous_window {
        let eligible: Option<(Uuid, Uuid, Uuid, Uuid, Uuid)> =
            sqlx::query_as(super::topic_research_automation::RETRY_CANDIDATES)
                .bind(previous)
                .bind(crate::topic_map_research_analysis::METHOD_VERSION)
                .bind(Option::<Uuid>::None)
                .bind(collection_run_ref)
                .bind(Some(request.domain_ref))
                .bind(Some(request.work_refs.as_slice()))
                .fetch_optional(&mut *command.tx)
                .await?;
        if eligible
            != expected_core.map(|core| {
                (
                    request.domain_ref,
                    request.work_refs[0],
                    previous,
                    core,
                    request.command_ref,
                )
            })
        {
            return Err(FoundationError::AdmissionDenied(vec![
                "topic_retry_not_available".into(),
            ]));
        }
    } else if kind == BatchKind::Automatic {
        let existing = sqlx::query("SELECT r.run_ref,count(DISTINCT w.window_ref) AS windows,count(s.item_ref) AS stages FROM linggan_topic_research_run r JOIN linggan_topic_research_window w USING(run_ref) JOIN linggan_topic_research_stage s USING(window_ref) WHERE r.domain_ref=$1 AND EXISTS(SELECT 1 FROM linggan_topic_research_window frozen WHERE frozen.run_ref=r.run_ref AND frozen.input_refs#>>'{coverage,coreRef}'=$2 AND frozen.input_refs->>'methodVersion'=$3) GROUP BY r.run_ref,r.created_at ORDER BY r.created_at DESC LIMIT 1")
            .bind(request.domain_ref).bind(expected_core.map(|reference| reference.to_string())).bind(crate::topic_map_research_analysis::METHOD_VERSION).fetch_optional(&mut *command.tx).await?;
        if let Some(row) = existing {
            return command
                .finish(Receipt {
                    run_ref: row.get("run_ref"),
                    window_count: row.get::<i64, _>("windows") as usize,
                    stage_count: row.get::<i64, _>("stages") as usize,
                    skipped_works: Vec::new(),
                })
                .await;
        }
    }
    if kind == BatchKind::Automatic {
        let pending: i64 = sqlx::query_scalar("SELECT count(DISTINCT s.item_ref) FROM linggan_topic_research_run r JOIN linggan_topic_research_window w USING(run_ref) JOIN linggan_topic_research_stage s USING(window_ref) JOIN linggan_ai_batch_item i USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref) JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE r.domain_ref=$1 AND b.kind='automatic' AND c.state IN('pending','running') AND i.input_ref->>'collectionRunRef' IS NOT DISTINCT FROM $2::uuid::text")
            .bind(request.domain_ref).bind(collection_run_ref).fetch_one(&mut *command.tx).await?;
        if pending >= 8 {
            return Err(FoundationError::AdmissionDenied(vec![
                "topic_automatic_queue_full".into(),
            ]));
        }
    }
    if windows.is_empty() || windows.len() > 50 {
        return Err(FoundationError::AdmissionDenied(vec![
            "research_scope_too_large".into(),
        ]));
    }
    let run = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_topic_research_run(run_ref,command_ref,domain_ref,work_refs,knowledge_cutoff,configurations) VALUES($1,$2,$3,$4,$5::timestamptz,$6)")
        .bind(run).bind(request.command_ref).bind(request.domain_ref).bind(&work_refs).bind(cutoff).bind(json!(configurations)).execute(&mut *command.tx).await?;
    for window in &windows {
        let reference = Uuid::new_v4();
        sqlx::query("INSERT INTO linggan_topic_research_window(window_ref,run_ref,work_ref,input_hash,input_refs) VALUES($1,$2,$3,$4,$5)")
            .bind(reference).bind(run).bind(window.work.work_ref).bind(&window.hash).bind(single_manifest(window)).execute(&mut *command.tx).await?;
        for (index, task) in CURRENT_TASKS.into_iter().enumerate() {
            let inputs = vec![BatchInput {
                item_key: format!("{reference}:{index}"),
                input: InputRef::TopicResearch {
                    window_ref: reference,
                    stage_number: index as u8,
                    collection_run_ref,
                },
            }];
            let hash = batch_store::input_hash(task, &inputs, false)?;
            let batch = batch_store::insert_batch(
                &mut command.tx,
                request.command_ref,
                task,
                configurations[index],
                kind,
                &inputs,
                &hash,
            )
            .await?;
            sqlx::query("INSERT INTO linggan_topic_research_stage(item_ref,window_ref,stage_number) SELECT item_ref,$2,$3 FROM linggan_ai_batch_item WHERE batch_ref=$1")
                .bind(batch).bind(reference).bind(index as i32).execute(&mut *command.tx).await?;
        }
    }
    command
        .finish(Receipt {
            run_ref: run,
            window_count: windows.len(),
            stage_count: windows.len(),
            skipped_works,
        })
        .await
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
fn single_manifest(input: &ResearchInput) -> Value {
    let mut manifest = source::reference_manifest(input);
    manifest["executionMode"] = json!("single_pass");
    manifest["singlePassPacketVersion"] = json!(2);
    manifest
}
pub async fn read(db: &Database, domain: Uuid) -> Result<Value, FoundationError> {
    let rows=sqlx::query(concat!(include_str!("topic_research/observed_stages.sql"), "SELECT r.run_ref,r.work_refs,r.created_at::text AS created_at,count(DISTINCT w.window_ref) AS windows,bool_and(w.input_refs->>'executionMode'='single_pass') AS single_pass,count(*) FILTER(WHERE c.state='succeeded') AS succeeded,count(*) FILTER(WHERE c.state='failed' OR (c.state='skipped' AND c.failure_code IS DISTINCT FROM 'topic_assignment_not_required')) AS failed,count(*) FILTER(WHERE c.state IN('pending','running')) AS pending,jsonb_agg(jsonb_build_object('windowRef',w.window_ref,'workRef',w.work_ref,'stageNumber',c.stage_number,'taskKey',b.task_key,'state',c.state,'failureCode',c.failure_code,'waitReason',c.wait_reason,'nextAttemptAt',schedule.next_attempt_at,'researchFailure',(SELECT result.core_json->>'researchFailure' FROM linggan_topic_research_result result WHERE result.window_ref=w.window_ref),'rejectedUnitCount',coalesce((SELECT jsonb_array_length(result.core_json->'rejectedUnits') FROM linggan_topic_research_result result WHERE result.window_ref=w.window_ref AND w.input_refs->>'executionMode'='single_pass'),0),'batchRef',b.batch_ref) ORDER BY w.window_ref,c.stage_number) AS stages FROM observed_stages c JOIN linggan_topic_research_run r USING(run_ref) JOIN linggan_topic_research_window w USING(window_ref) JOIN linggan_ai_batch_item item USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref) JOIN linggan_ai_batch_item_control schedule USING(item_ref) WHERE r.domain_ref=$1 GROUP BY r.run_ref ORDER BY r.created_at DESC,r.run_ref DESC LIMIT 30"))
        .bind(domain).fetch_all(db.pool()).await?;
    let summary:Value=sqlx::query_scalar(concat!(include_str!("topic_research/observed_stages.sql"), "SELECT jsonb_build_object('pendingStageCount',count(*) FILTER(WHERE c.state IN('pending','running')),'succeededStageCount',count(*) FILTER(WHERE c.state='succeeded'),'failedStageCount',count(*) FILTER(WHERE c.state='failed' OR (c.state='skipped' AND c.failure_code IS DISTINCT FROM 'topic_assignment_not_required'))) FROM observed_stages c WHERE c.domain_ref=$1")).bind(domain).fetch_one(db.pool()).await?;
    Ok(
        json!({"summary":summary,"domainRef":domain,"methodVersion":CONTRACT,"runs":rows.iter().map(|r|json!({"runRef":r.get::<Uuid,_>("run_ref"),"executionMode":if r.get::<Option<bool>,_>("single_pass")==Some(true){"single_pass"}else{"legacy_four_stage"},"workRefs":r.get::<Vec<Uuid>,_>("work_refs"),"createdAt":r.get::<String,_>("created_at"),"windowCount":r.get::<i64,_>("windows"),"succeededStageCount":r.get::<i64,_>("succeeded"),"failedStageCount":r.get::<i64,_>("failed"),"pendingStageCount":r.get::<i64,_>("pending"),"stages":r.get::<Value,_>("stages")})).collect::<Vec<_>>()}),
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
