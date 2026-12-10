//! One queue item owns the dispatch of several separately qualified windows.
use super::FoundationError;
use crate::ai_foundation::{
    TaskKey, admission,
    batch_store::{self, BatchInput, BatchKind, InputRef},
    prompt,
    store::Command,
    task_config::lock_setting,
    topic_research::Receipt,
    topic_research_packet::assignment_unit,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(super) struct Window {
    pub work: Uuid,
    pub cutoff: String,
    pub hash: String,
    pub manifest: Value,
    pub packet: crate::ai_foundation::topic_research_packet::Packet,
}

pub(super) async fn active_config_in(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Uuid, FoundationError> {
    let task = TaskKey::TopicResearch;
    let revision =
        sqlx::query_scalar("SELECT revision FROM linggan_ai_task_setting WHERE task_key=$1")
            .bind(task.as_str())
            .fetch_one(&mut **tx)
            .await?;
    lock_setting(tx, task, revision).await
}

pub(super) async fn check_domain_capacity(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
) -> Result<(), FoundationError> {
    let enabled: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM linggan_topic_research_automation WHERE domain_ref=$1 FOR SHARE",
    )
    .bind(domain)
    .fetch_optional(&mut **tx)
    .await?;
    if enabled != Some(true) {
        return Err(FoundationError::AdmissionDenied(vec![
            "topic_automation_disabled".into(),
        ]));
    }
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT s.item_ref) FROM linggan_topic_research_run r
         JOIN linggan_topic_research_window w USING(run_ref)
         JOIN linggan_topic_research_stage s USING(window_ref)
         JOIN linggan_ai_batch_item i USING(item_ref)
         JOIN linggan_ai_batch b USING(batch_ref)
         JOIN linggan_ai_batch_item_control c USING(item_ref)
         WHERE r.domain_ref=$1 AND b.kind='automatic' AND c.state IN('pending','running')",
    )
    .bind(domain)
    .fetch_one(&mut **tx)
    .await?;
    if pending >= 8 {
        return Err(FoundationError::AdmissionDenied(vec![
            "topic_automatic_queue_full".into(),
        ]));
    }
    Ok(())
}

pub(super) async fn prompt_in(
    tx: &mut Transaction<'_, Postgres>,
    config: Uuid,
) -> Result<(String, String), FoundationError> {
    let (_, mut system, instruction, skill) =
        prompt::frozen_in(tx, config, TaskKey::TopicResearch).await?;
    if let Some(skill) = skill {
        system.push_str("\n\n");
        system.push_str(&skill);
    }
    Ok((system, instruction))
}

pub(super) async fn insert(
    mut command: Command<'_>,
    command_ref: Uuid,
    domain: Uuid,
    config: Uuid,
    kind: BatchKind,
    source_kind: &str,
    versions: &Value,
    sources: Vec<(Uuid, Window)>,
) -> Result<Receipt, FoundationError> {
    let task = TaskKey::TopicResearch;
    admission::check_queue_configuration(&mut command.tx, task, config, false).await?;
    admission::check_topic_assignment_scope(&mut command.tx, config, source_kind == "comment")
        .await?;
    let unit = Uuid::new_v4();
    let run = Uuid::new_v4();
    let inputs = [BatchInput {
        item_key: unit.to_string(),
        input: InputRef::TopicAssignmentUnit {
            unit_ref: unit,
            collection_run_ref: None,
        },
    }];
    let hash = batch_store::input_hash(task, &inputs, false)?;
    let batch = batch_store::insert_batch_records(
        &mut command.tx,
        command_ref,
        task,
        config,
        kind,
        &inputs,
        &hash,
    )
    .await?;
    let item: Uuid =
        sqlx::query_scalar("SELECT item_ref FROM linggan_ai_batch_item WHERE batch_ref=$1")
            .bind(batch)
            .fetch_one(&mut *command.tx)
            .await?;
    let works: Vec<_> = sources
        .iter()
        .map(|(_, source)| source.work)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let cutoff = sources
        .first()
        .ok_or(FoundationError::Invalid)?
        .1
        .cutoff
        .as_str();
    sqlx::query("INSERT INTO linggan_topic_research_run(run_ref,command_ref,domain_ref,work_refs,knowledge_cutoff,configurations)
                 VALUES($1,$2,$3,$4,$5::text::timestamptz,$6)")
        .bind(run).bind(command_ref).bind(domain).bind(works).bind(cutoff).bind(json!([config]))
        .execute(&mut *command.tx).await?;
    sqlx::query("INSERT INTO linggan_topic_assignment_unit(unit_ref,item_ref,domain_ref,source_kind,catalog_versions,method_version)
                 VALUES($1,$2,$3,$4,$5,$6)")
        .bind(unit).bind(item).bind(domain).bind(source_kind).bind(versions)
        .bind(crate::topic_map_research_analysis::METHOD_VERSION)
        .execute(&mut *command.tx).await?;
    let count = sources.len();
    for (index, (window, source)) in sources.into_iter().enumerate() {
        let Window {
            work,
            hash,
            cutoff,
            mut manifest,
            ..
        } = source;
        manifest["assignmentUnitRef"] = json!(unit);
        manifest["assignmentSourceCutoff"] = json!(cutoff);
        sqlx::query("INSERT INTO linggan_topic_research_window(window_ref,run_ref,work_ref,input_hash,input_refs)
                     VALUES($1,$2,$3,$4,$5)")
            .bind(window).bind(run).bind(work).bind(hash).bind(manifest)
            .execute(&mut *command.tx).await?;
        sqlx::query("INSERT INTO linggan_topic_research_stage(item_ref,window_ref,stage_number) VALUES($1,$2,0)")
            .bind(item).bind(window).execute(&mut *command.tx).await?;
        sqlx::query("INSERT INTO linggan_topic_assignment_unit_window(unit_ref,window_ref,position) VALUES($1,$2,$3)")
            .bind(unit).bind(window).bind((index + 1) as i16).execute(&mut *command.tx).await?;
    }
    command
        .finish(Receipt {
            skipped_works: Vec::new(),
            run_ref: run,
            window_count: count,
            stage_count: 1,
        })
        .await
}

pub(super) fn fit_count(
    sources: &[(Uuid, Window)],
    system: &str,
    instruction: &str,
) -> Result<usize, FoundationError> {
    let mut packets = Vec::new();
    for (window, source) in sources.iter().take(assignment_unit::MAX_SOURCES) {
        packets.push((*window, source.packet.clone()));
        if !assignment_unit::within_targets(
            &assignment_unit::assemble(&packets)?,
            system,
            instruction,
        ) {
            packets.pop();
            break;
        }
    }
    Ok(packets.len())
}
