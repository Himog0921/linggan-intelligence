//! The dedicated AI process. Its session heartbeat runs while claims and child calls await.
use super::{ExecutorError, ExecutorSession, ocr_recognition, probe, queue, schema, writing};
use crate::{
    ai_foundation::{TaskKey, comment_understanding::consolidation_queue::ConsolidationMode},
    model_secrets::ModelSecretStore,
    model_worker_drain::ModelWorkerDrain,
    pi_adapter::PiAdapter,
};
use linggan_contracts::ai_limits::AI_LIMITS;
use linggan_evidence::selected_collection_run;
use linggan_storage_postgres::Database;
use serde::Serialize;
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    task::JoinSet,
    time::{Instant, MissedTickBehavior},
};
use uuid::Uuid;
mod comment_problem_consolidation;
#[cfg(test)]
pub(crate) use comment_problem_consolidation::execute as execute_comment_problem_consolidation;
mod comment_understanding;
mod content_understanding;
mod content_understanding_deep;
mod creator_account_research;
mod creator_research;
mod opportunity_sync;
mod ops_title_label;
mod operating_direction;
mod research_call;
mod returned;
mod topic_assignment_unit;
mod topic_g4;
mod topic_research;
mod topic_work_research_points;
mod work_comparison;
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrainReceipt {
    pub instance_ref: Uuid,
    pub generation: String,
    pub process_id: u32,
    pub source_revision: String,
}
/// Saving configuration or starting this process never enables execution controls.
pub async fn run(
    db: Database,
    source_revision: &str,
    concurrency: u32,
    secrets: Arc<dyn ModelSecretStore>,
    adapter: PiAdapter,
    drain: ModelWorkerDrain,
) -> Result<DrainReceipt, ExecutorError> {
    schema::require_ready(&db).await?;
    let mut session = ExecutorSession::acquire(&db, source_revision, concurrency).await?;
    let fence = session.fence();
    let (work_db, work_drain) = (db.clone(), drain.clone());
    let opportunity_sync = (!selected_collection_run::configured())
        .then(opportunity_sync::OpportunitySync::from_environment)
        .flatten();
    // Read-only readiness evaluation; it stops on drain and is aborted when this set drops,
    // on every return path. Its failure never fails the executor.
    let mut readiness = JoinSet::new();
    if !selected_collection_run::configured() {
        // One dedicated connection: the executor's own pool is never borrowed.
        let own = db.dedicated(1, Duration::from_secs(2));
        readiness.spawn(crate::automation_readiness::run(own, drain.clone(), "ai_executor"));
    }
    let g4_selection = (!selected_collection_run::configured())
        .then(topic_g4::configured)
        .flatten();
    let g4_canary = !selected_collection_run::configured()
        && std::env::var("LINGGAN_G4_SHARED_CANARY").is_ok_and(|value| value == "1");
    let g4_idle = if g4_selection.is_some() || g4_canary {
        let (ready, idle) = watch::channel(false);
        let (g4_db, g4_adapter, g4_drain) = (
            db.dedicated(2, Duration::from_secs(2)),
            adapter.clone(),
            drain.clone(),
        );
        readiness.spawn(async move {
            if g4_canary {
                if !topic_g4::canary(g4_adapter.clone(), idle.clone(), g4_drain.clone()).await {
                    return;
                }
                if !topic_g4::wait_for_activation(&g4_drain).await {
                    return;
                }
            }
            if let Some(selection) = g4_selection
                && let Err(error) = topic_g4::run(g4_db, selection, g4_adapter, idle, g4_drain).await
            {
                eprintln!("topic G4 shared queue deferred: {error}");
            }
        });
        Some(ready)
    } else {
        None
    };
    let mut work = JoinSet::new();
    work.spawn(async move {
        work_loop(
            &work_db,
            fence,
            concurrency,
            secrets,
            adapter,
            work_drain,
            opportunity_sync,
            g4_idle,
        )
        .await
    });
    let mut stopping = drain.subscribe();
    let mut heartbeat = tokio::time::interval(Duration::from_secs(5));
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut deadline = None;
    loop {
        if drain.is_requested() && deadline.is_none() {
            deadline = Some(Instant::now() + Duration::from_secs(AI_LIMITS.drain_grace_seconds()));
            tokio::time::timeout(Duration::from_secs(5), session.request_drain())
                .await
                .map_err(|_| ExecutorError::HeartbeatTimedOut)??;
        }
        tokio::select! {
            biased;
            _=stopping.changed(),if deadline.is_none()=>{},
            _=tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now)),if deadline.is_some()=>{return Err(ExecutorError::DrainTimedOut);},
            _=heartbeat.tick()=>{tokio::time::timeout(Duration::from_secs(5),session.heartbeat()).await.map_err(|_|ExecutorError::HeartbeatTimedOut)??;},
            result=work.join_next()=>{result.ok_or(ExecutorError::TaskFailed)?.map_err(|_|ExecutorError::TaskFailed)??;break;}
        }
    }
    if deadline.is_none() {
        tokio::time::timeout(Duration::from_secs(5), session.request_drain())
            .await
            .map_err(|_| ExecutorError::HeartbeatTimedOut)??;
    }
    session.complete_drain().await?;
    Ok(DrainReceipt {
        instance_ref: fence.instance_ref(),
        generation: fence.generation().to_string(),
        process_id: std::process::id(),
        source_revision: source_revision.into(),
    })
}

async fn work_loop(
    db: &Database,
    fence: super::ExecutorFence,
    concurrency: u32,
    secrets: Arc<dyn ModelSecretStore>,
    adapter: PiAdapter,
    drain: ModelWorkerDrain,
    opportunity_sync: Option<Arc<opportunity_sync::OpportunitySync>>,
    g4_idle: Option<watch::Sender<bool>>,
) -> Result<(), ExecutorError> {
    let mut tasks = JoinSet::new();
    let mut corpus_jobs = JoinSet::new();
    corpus_jobs.spawn(scan_corpus_automation(db.clone(), drain.clone(), false));
    corpus_jobs.spawn(scan_corpus_automation(db.clone(), drain.clone(), true));
    let mut opportunity_jobs = JoinSet::new();
    let mut opportunity_weekly_jobs = JoinSet::new();
    let mut next_opportunity_weekly = Instant::now();
    let opportunity_weekly_enabled = opportunity_sync.is_some();
    let mut selection_jobs = JoinSet::new();
    let mut lens_jobs = JoinSet::new();
    let mut vector_jobs = JoinSet::new();
    let mut failure = None;
    let mut poll = tokio::time::interval(Duration::from_millis(200));
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut recovery = Instant::now();
    let mut automation_scan = Instant::now();
    let scoped = selected_collection_run::configured();
    let (consolidation_mode, pilot_batch) = match ConsolidationMode::configured() {
        ConsolidationMode::Normal => ("normal", None),
        ConsolidationMode::Pilot(batch) => ("pilot", Some(batch)),
        ConsolidationMode::Invalid => ("invalid", None),
    };
    eprintln!(
        "{}",
        serde_json::json!({
            "event":"comment_consolidation_mode", "instanceRef":fence.instance_ref(),
            "processId":std::process::id(), "mode":consolidation_mode, "researchBatchRef":pilot_batch,
        })
    );
    let lens_enabled = !scoped && crate::ops_content_lens::enabled_from_env();
    loop {
        if drain.is_requested() && tasks.is_empty() {
            corpus_jobs.shutdown().await;
            selection_jobs.shutdown().await;
            lens_jobs.shutdown().await;
            return failure.map_or(Ok(()), Err);
        }
        tokio::select! {
            result=corpus_jobs.join_next(),if !corpus_jobs.is_empty()=>{
                if let Some(Err(error)) = result {
                    eprintln!("corpus automation scan interrupted: {error}");
                    failure.get_or_insert(ExecutorError::TaskFailed);
                    drain.request();
                }
            },
            result=opportunity_jobs.join_next(),if !opportunity_jobs.is_empty()=>{
                if let Some(Err(error)) = result {
                    eprintln!("opportunity v2 snapshot task interrupted: {error}");
                }
            },
            result=opportunity_weekly_jobs.join_next(),if !opportunity_weekly_jobs.is_empty()=>{
                if let Some(Err(error)) = result {
                    eprintln!("opportunity v2 weekly selection interrupted: {error}");
                }
            },
            result=lens_jobs.join_next(),if !lens_jobs.is_empty()=>{
                if let Some(Err(error))=result {
                    eprintln!("content lens refresh interrupted: {error}");
                }
            },
            result=selection_jobs.join_next(),if !selection_jobs.is_empty()=>{
                if let Some(Err(error))=result {
                    eprintln!("comment research selection scan interrupted: {error}");
                }
            },
            result=tasks.join_next(),if !tasks.is_empty()=>{
                let result=result.expect("a nonempty JoinSet yields a task").map_err(|_|ExecutorError::TaskFailed).and_then(|r|r);
                if let Err(error)=result{failure.get_or_insert(error);drain.request();}
            },
            _=poll.tick()=>{
                if drain.is_requested(){continue;}
                if !scoped && opportunity_weekly_enabled && opportunity_weekly_jobs.is_empty()
                    && Instant::now() >= next_opportunity_weekly
                {
                    next_opportunity_weekly = Instant::now() + Duration::from_secs(60);
                    let db = db.clone();
                    opportunity_weekly_jobs.spawn(async move {
                        crate::opportunity::tick_weekly_selection(
                            &db,
                            Duration::from_secs(AI_LIMITS.drain_grace_seconds()),
                        ).await;
                    });
                }
                if !scoped && Instant::now() >= automation_scan {
                    if opportunity_jobs.is_empty() && let Some(sync) = &opportunity_sync {
                        let sync = sync.clone();
                        let db = db.clone();
                        let opportunity_drain = drain.clone();
                        opportunity_jobs.spawn(async move {
                            if !opportunity_drain.is_requested() {
                                sync.run_v2_if_pending(&db).await;
                            }
                        });
                    }
                    if lens_enabled && lens_jobs.is_empty() {
                        let lens_db = db.clone();
                        lens_jobs.spawn(async move {
                            if let Err(error) = crate::ops_content_lens::label::advance(&lens_db).await {
                                eprintln!("content lens follow-up deferred: {error}");
                            }
                            if let Err(error) = crate::ops_content_lens::refresh_pending(&lens_db).await {
                                eprintln!("content lens refresh deferred: {error}");
                            }
                        });
                    }
                    if selection_jobs.is_empty() {
                        let selection_db = db.clone();
                        selection_jobs.spawn(async move {
                            if let Err(error) = crate::ai_foundation::comment_understanding::automation::tick(&selection_db).await {
                                eprintln!("comment research selection scan deferred: {error}");
                            }
                        });
                    }
                    if let Err(error) = crate::ai_foundation::comment_understanding::consolidation_queue::tick(db).await {
                        eprintln!("comment consolidation scan deferred: {error}");
                    }
                    maintain_vectors(&mut vector_jobs, db, &adapter); automation_scan = Instant::now() + Duration::from_secs(5);
                }
                if let Err(error)=fill_slots(db,fence,concurrency,&mut tasks,&secrets,&adapter,&drain,&mut recovery,&opportunity_sync,lens_enabled).await{
                    failure.get_or_insert(error);drain.request();
                }
                if let Some(g4_idle) = &g4_idle {
                    reap_vector_jobs(&mut vector_jobs);
                    let idle = tasks.is_empty() && vector_jobs.is_empty() && !drain.is_requested();
                    g4_idle.send_if_modified(|last| {
                        let changed = *last != idle;
                        *last = idle;
                        changed
                    });
                }
            }
        }
    }
}

/// One bounded definition-vector maintenance step at a time, off the work loop: a cold local
/// runtime must not delay claims, and research items never fill vectors themselves. A step
/// still running when the loop returns is aborted with its `JoinSet`. The runtime process is
/// held outside the adapter's shared slot during each request, so an aborted request drops it
/// and the process is killed (`kill_on_drop`); the next request starts a fresh one. A call
/// charged before the abort simply has no outcome.
fn reap_vector_jobs(jobs: &mut JoinSet<()>) {
    while let Some(result) = jobs.try_join_next() {
        if let Err(error) = result {
            eprintln!("comment definition vector maintenance interrupted: {error}");
        }
    }
}

fn maintain_vectors(jobs: &mut JoinSet<()>, db: &Database, adapter: &PiAdapter) {
    reap_vector_jobs(jobs);
    if !jobs.is_empty() {
        return;
    }
    let (db, adapter) = (db.clone(), adapter.clone());
    jobs.spawn(async move {
        match crate::ai_foundation::comment_understanding::vector::maintain(&db, &adapter).await {
            Ok(Some((domain, fill))) if fill.rejected > 0 => eprintln!(
                "{}",
                serde_json::json!({
                    "event": "comment_definition_vector_rejected",
                    "domainRef": domain,
                    "rejected": fill.rejected,
                    "computed": fill.computed,
                    "modelRevision": adapter.wemm_revision(),
                })
            ),
            Ok(_) => {}
            Err(error) => eprintln!("comment definition vector maintenance deferred: {error}"),
        }
    });
}

/// Source reads may take longer than the dispatch poll. Keep the reconciliation
/// cursors independently, so an expensive topic scan cannot delay the next L1 tick.
async fn scan_corpus_automation(db: Database, drain: ModelWorkerDrain, topics: bool) {
    let mut stopping = drain.subscribe();
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut topic_cursor = None;
    let mut understanding_cursor = None;
    while !drain.is_requested() {
        tokio::select! {
            biased;
            _ = stopping.changed() => break,
            _ = tick.tick() => {}
        }
        if topics {
            if let Err(error) = crate::ai_foundation::topic_research_automation::tick(&db, &mut topic_cursor).await {
                eprintln!("topic automation scan deferred: {error}");
            }
        } else if let Err(error) = crate::ai_foundation::content_understanding::automation_tick(&db, &mut understanding_cursor).await
        {
            eprintln!("content understanding automation scan deferred: {error}");
        }
    }
}
async fn fill_slots(
    db: &Database,
    fence: super::ExecutorFence,
    concurrency: u32,
    tasks: &mut JoinSet<Result<(), ExecutorError>>,
    secrets: &Arc<dyn ModelSecretStore>,
    adapter: &PiAdapter,
    drain: &ModelWorkerDrain,
    recovery: &mut Instant,
    opportunity_sync: &Option<Arc<opportunity_sync::OpportunitySync>>,
    lens_enabled: bool,
) -> Result<(), ExecutorError> {
    let recovering = Instant::now() >= *recovery;
    if recovering {
        queue::recover_expired(db, fence).await?;
        *recovery = Instant::now() + Duration::from_secs(5);
    }
    while tasks.len() < concurrency as usize && !drain.is_requested() {
        if recovering && let Some((claimed, receipt)) = returned::claim(db, fence).await? {
            let db = db.clone();
            tasks.spawn(async move { returned::publish(&db, &claimed, receipt).await });
            continue;
        }
        let claimed = match queue::claim_with_lens(db, fence, lens_enabled).await {
            Err(ExecutorError::FenceLost) if drain.is_requested() => {
                fence.begin(db, false).await?.commit().await?;
                break;
            }
            result => result?,
        };
        let Some(item) = claimed else { break };
        if drain.is_requested() {
            item.defer(db, "executor_draining").await?;
            break;
        }
        let (db, secrets, adapter, opportunity_sync) = (
            db.clone(),
            secrets.clone(),
            adapter.clone(),
            opportunity_sync.clone(),
        );
        tasks.spawn(async move {
            if topic_research::retire_queued_author_v6(&db, &item).await? {
                return Ok(());
            }
            if let Err(error) = super::budget::preflight(&db, &item).await {
                return super::preparation::handle(&db, &item, error).await;
            }
            let result = match item.task_key {
                TaskKey::ContentUnderstanding => {
                    content_understanding::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::ContentUnderstandingDeep => {
                    content_understanding_deep::execute(&db, &item, secrets.as_ref(), &adapter)
                        .await
                }
                TaskKey::ModelProbe => {
                    probe::execute_probe(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::OcrRecognition => {
                    ocr_recognition::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::WritingLegacy | TaskKey::CreationTitle => {
                    writing::execute_writing(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::WorkComparison => {
                    work_comparison::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::DirectionListDraft | TaskKey::DirectionProposal => {
                    operating_direction::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::OpsTitleLabel => {
                    ops_title_label::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::CommentProblemConsolidation => {
                    let mode = ConsolidationMode::configured();
                    comment_problem_consolidation::execute(&db, &item, secrets.as_ref(), &adapter, mode).await
                }
                TaskKey::CommentUnderstanding => {
                    comment_understanding::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::CreatorAccountResearch => {
                    creator_account_research::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::CreatorResearch => {
                    creator_research::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::TopicWorkResearchPoints => {
                    topic_work_research_points::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                TaskKey::TopicResearch => {
                    if matches!(
                        &item.input,
                        super::super::batch_store::InputRef::TopicAssignmentUnit { .. }
                    ) {
                        topic_assignment_unit::execute(&db, &item, secrets.as_ref(), &adapter).await
                    } else {
                        topic_research::execute(&db, &item, secrets.as_ref(), &adapter).await
                    }
                }
                _ => Err(ExecutorError::Invalid),
            };
            if result.is_ok()
                && let Some(sync) = opportunity_sync
                && matches!(
                    item.task_key,
                    TaskKey::CommentUnderstanding | TaskKey::CommentProblemConsolidation
                )
            {
                let succeeded = sqlx::query_scalar(
                    "SELECT state='succeeded' FROM linggan_ai_batch_item_control WHERE item_ref=$1",
                )
                .bind(item.item_ref)
                .fetch_one(db.pool())
                .await;
                match succeeded {
                    Ok(true) => sync.request_v2(),
                    Ok(false) => {}
                    Err(error) => eprintln!("opportunity v2 publication check deferred: {error}"),
                }
            }
            result
        });
    }
    Ok(())
}
