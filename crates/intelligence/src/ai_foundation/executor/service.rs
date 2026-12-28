//! The dedicated AI process. Its session heartbeat runs while claims and child calls await.
use super::{ExecutorError, ExecutorSession, ocr_recognition, probe, queue, schema, writing};
use crate::{
    ai_foundation::{TaskKey, batch_store::InputRef},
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
    task::JoinSet,
    time::{Instant, MissedTickBehavior},
};
use uuid::Uuid;
mod creator_account_research;
mod creator_research;
mod insights_research;
mod operating_direction;
mod ops_title_label;
mod research_call;
mod returned;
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
    // Read-only readiness evaluation; it stops on drain and is aborted when this set drops,
    // on every return path. Its failure never fails the executor.
    let mut readiness = JoinSet::new();
    if !selected_collection_run::configured() {
        // One dedicated connection: the executor's own pool is never borrowed.
        let own = db.dedicated(1, Duration::from_secs(2));
        readiness.spawn(crate::automation_readiness::run(
            own,
            drain.clone(),
            "ai_executor",
        ));
    }
    let mut work = JoinSet::new();
    work.spawn(async move {
        work_loop(
            &work_db,
            fence,
            concurrency,
            secrets,
            adapter,
            work_drain,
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
) -> Result<(), ExecutorError> {
    let mut tasks = JoinSet::new();
    let mut lens_jobs = JoinSet::new();
    let mut failure = None;
    let mut poll = tokio::time::interval(Duration::from_millis(200));
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut recovery = Instant::now();
    let mut automation_scan = Instant::now();
    let scoped = selected_collection_run::configured();
    let lens_enabled = !scoped && crate::ops_content_lens::enabled_from_env();
    loop {
        if drain.is_requested() && tasks.is_empty() {
            lens_jobs.shutdown().await;
            return failure.map_or(Ok(()), Err);
        }
        tokio::select! {
            result=lens_jobs.join_next(),if !lens_jobs.is_empty()=>{
                if let Some(Err(error))=result {
                    eprintln!("content lens refresh interrupted: {error}");
                }
            },
            result=tasks.join_next(),if !tasks.is_empty()=>{
                let result=result.expect("a nonempty JoinSet yields a task").map_err(|_|ExecutorError::TaskFailed).and_then(|r|r);
                if let Err(error)=result{failure.get_or_insert(error);drain.request();}
            },
            _=poll.tick()=>{
                if drain.is_requested(){continue;}
                if !scoped && Instant::now() >= automation_scan {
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
                    automation_scan = Instant::now() + Duration::from_secs(5);
                }
                if let Err(error)=fill_slots(db,fence,concurrency,&mut tasks,&secrets,&adapter,&drain,&mut recovery).await{
                    failure.get_or_insert(error);drain.request();
                }

            }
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
) -> Result<(), ExecutorError> {
    let recovering = Instant::now() >= *recovery;
    if recovering {
        queue::recover_expired(db, fence).await?;
        queue::retire_legacy_research(db, fence).await?;
        *recovery = Instant::now() + Duration::from_secs(5);
    }
    while tasks.len() < concurrency as usize && !drain.is_requested() {
        if recovering && let Some((claimed, receipt)) = returned::claim(db, fence).await? {
            let db = db.clone();
            tasks.spawn(async move { returned::publish(&db, &claimed, receipt).await });
            continue;
        }
        let claimed = match queue::claim_next(db, fence).await {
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
        let (db, secrets, adapter) = (db.clone(), secrets.clone(), adapter.clone());
        tasks.spawn(async move {
            if matches!(item.input, InputRef::InsightsResearch { .. }) {
                return insights_research::execute(&db, &item, secrets.as_ref(), &adapter).await;
            }
            if let Err(error) = super::budget::preflight(&db, &item).await {
                return super::preparation::handle(&db, &item, error).await;
            }
            match item.task_key {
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
                TaskKey::CreatorAccountResearch | TaskKey::CreatorResearch => {
                    creator_research::execute(&db, &item, secrets.as_ref(), &adapter).await
                }
                _ => Err(ExecutorError::Invalid),
            }
        });
    }
    Ok(())
}

#[cfg(test)]
pub(crate) async fn execute_insights_research_for_test(
    db: &Database,
    item: &queue::ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    assert!(secrets.is_synthetic());
    insights_research::execute(db, item, secrets, adapter).await
}
