//! Own the independent, versioned research-points request for a qualified Core.
use super::{
    TaskKey, admission,
    batch_store::{self, BatchInput, BatchKind, InputRef},
    content_understanding, selected_collection_scope,
    store::{Command, FoundationError},
    task_config::lock_setting,
    topic_research_packet::work_research_points::{self as packet, CONTRACT, Packet},
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

mod read;
pub(crate) use read::{ResearchPoints, read_current_in, read_reference_in};

pub(super) const TASK: TaskKey = TaskKey::TopicWorkResearchPoints;
pub(crate) const METHOD: &str = CONTRACT;
pub(super) const QUEUE_LIMIT: i64 = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Source {
    pub domain_ref: Uuid,
    pub work_ref: Uuid,
    pub core_request_ref: Uuid,
    pub core_revision_ref: Option<Uuid>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Receipt {
    pub request_ref: Uuid,
}

fn unavailable() -> FoundationError {
    FoundationError::AdmissionDenied(vec!["ai_source_unavailable".into()])
}

async fn qualify_in(
    tx: &mut Transaction<'_, Postgres>,
    source: &Source,
    selected_collection: bool,
) -> Result<(String, Packet), FoundationError> {
    let cutoff = linggan_evidence::research_dossier::cutoff_in(tx, None).await?;
    let domain: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('domainRef',domain_ref,'name',name,
                'description',description,'researchGoal',research_goal)
         FROM observation_domain WHERE domain_ref=$1 AND status='active'
           AND EXISTS(SELECT 1 FROM linggan_material_domain_usage usage
             WHERE usage.domain_ref=$1 AND usage.content_public_ref=$2 AND usage.use_kind='domain_research')",
    )
    .bind(source.domain_ref)
    .bind(source.work_ref)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(unavailable)?;

    if selected_collection {
        content_understanding::check_selected_video_core_in(
            tx, source.domain_ref, source.work_ref, source.core_request_ref, &cutoff,
        )
        .await?;
    }

    let base =
        content_understanding::core_cards_in(tx, source.domain_ref, source.work_ref, &cutoff)
            .await?
            .into_iter()
            .find(|card| card["analysisRef"] == json!(source.core_request_ref))
            .ok_or_else(unavailable)?;
    let revision: Option<(Uuid, Value)> = sqlx::query_as(
        "SELECT revision_ref,result->'card' FROM linggan_content_understanding_core_revision
         WHERE base_request_ref=$1 AND created_at<=$2::text::timestamptz
         ORDER BY created_at DESC,revision_ref DESC LIMIT 1",
    )
    .bind(source.core_request_ref)
    .bind(&cutoff)
    .fetch_optional(&mut **tx)
    .await?;
    if revision.as_ref().map(|(reference, _)| *reference) != source.core_revision_ref {
        return Err(unavailable());
    }
    let card = revision.map_or(base, |(_, card)| card);
    let fragments = crate::topic_map_research::card_fragments(source.work_ref, &card)
        .ok_or_else(unavailable)?;
    let packet =
        packet::prepare(domain, source.work_ref, &card, fragments).map_err(|_| unavailable())?;
    Ok((
        linggan_evidence::creator_discovery::hash(&packet.payload.to_string()),
        packet,
    ))
}

pub(super) async fn enqueue(
    db: &Database,
    command_ref: Uuid,
    source: &Source,
) -> Result<bool, FoundationError> {
    let mut command = Command::begin(db, command_ref, METHOD, source).await?;
    if command.replay::<Receipt>()?.is_some() {
        return Ok(false);
    }

    let enabled: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM linggan_topic_research_automation WHERE domain_ref=$1 FOR UPDATE",
    )
    .bind(source.domain_ref)
    .fetch_optional(&mut *command.tx)
    .await?;
    if enabled != Some(true) {
        return Ok(false);
    }

    let collection_run_ref = selected_collection_scope::queue_automatic_in(
        &mut command.tx,
        source.domain_ref,
        source.work_ref,
    )
    .await?;
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_topic_work_research_points_request r
         JOIN linggan_ai_batch_item_control c USING(item_ref)
         WHERE r.domain_ref=$1 AND c.state IN('pending','running')",
    )
    .bind(source.domain_ref)
    .fetch_one(&mut *command.tx)
    .await?;
    if pending >= QUEUE_LIMIT {
        return Ok(false);
    }

    let already_accounted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_topic_work_research_points_request r
         JOIN linggan_ai_batch_item_control c USING(item_ref)
         LEFT JOIN linggan_topic_work_research_points_result result USING(request_ref)
         WHERE r.domain_ref=$1 AND r.core_request_ref=$2
           AND r.core_revision_ref IS NOT DISTINCT FROM $3 AND r.method_version=$4
           AND (c.state IN('pending','running') OR result.research_points IS NOT NULL
                OR c.failure_code='ai_dispatch_unknown'))",
    )
    .bind(source.domain_ref)
    .bind(source.core_request_ref)
    .bind(source.core_revision_ref)
    .bind(METHOD)
    .fetch_one(&mut *command.tx)
    .await?;
    if already_accounted {
        return Ok(false);
    }

    let current_revision: i64 =
        sqlx::query_scalar("SELECT revision FROM linggan_ai_task_setting WHERE task_key=$1")
            .bind(TASK.as_str())
            .fetch_one(&mut *command.tx)
            .await?;
    let config = lock_setting(&mut command.tx, TASK, current_revision).await?;
    admission::check_queue_configuration(&mut command.tx, TASK, config, false).await?;
    let request_ref = Uuid::new_v4();
    let inputs = [BatchInput {
        item_key: request_ref.to_string(),
        input: InputRef::TopicWorkResearchPoints {
            request_ref,
            collection_run_ref,
        },
    }];
    admission::check_queue_input_scope(&mut command.tx, TASK, config, &inputs[0].input).await?;
    let (input_hash, _) = qualify_in(&mut command.tx, source, collection_run_ref.is_some()).await?;
    let hash = batch_store::input_hash(TASK, &inputs, false)?;
    let batch = batch_store::insert_batch_records(
        &mut command.tx,
        command_ref,
        TASK,
        config,
        BatchKind::Automatic,
        &inputs,
        &hash,
    )
    .await?;
    let item: Uuid =
        sqlx::query_scalar("SELECT item_ref FROM linggan_ai_batch_item WHERE batch_ref=$1")
            .bind(batch)
            .fetch_one(&mut *command.tx)
            .await?;
    sqlx::query(
        "INSERT INTO linggan_topic_work_research_points_request
         (request_ref,command_ref,domain_ref,work_ref,core_request_ref,core_revision_ref,
          method_version,input_hash,input_manifest,batch_ref,item_ref)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(request_ref)
    .bind(command_ref)
    .bind(source.domain_ref)
    .bind(source.work_ref)
    .bind(source.core_request_ref)
    .bind(source.core_revision_ref)
    .bind(METHOD)
    .bind(input_hash)
    .bind(json!(source))
    .bind(batch)
    .bind(item)
    .execute(&mut *command.tx)
    .await?;
    command.finish(Receipt { request_ref }).await?;
    Ok(true)
}

pub(super) async fn frozen_in(
    tx: &mut Transaction<'_, Postgres>,
    request_ref: Uuid,
    item_ref: Uuid,
    batch_ref: Uuid,
    selected_collection: bool,
) -> Result<(String, Packet), FoundationError> {
    let row = sqlx::query(
        "SELECT input_hash,input_manifest FROM linggan_topic_work_research_points_request
         WHERE request_ref=$1 AND item_ref=$2 AND batch_ref=$3 AND method_version=$4",
    )
    .bind(request_ref)
    .bind(item_ref)
    .bind(batch_ref)
    .bind(METHOD)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(FoundationError::NotFound)?;
    let source: Source =
        serde_json::from_value(row.get("input_manifest")).map_err(|_| FoundationError::Invalid)?;
    let (hash, packet) = qualify_in(tx, &source, selected_collection).await?;
    if hash != row.get::<String, _>("input_hash") {
        return Err(unavailable());
    }
    Ok((hash, packet))
}

pub(super) async fn progress(db: &Database, domain: Uuid) -> Result<Value, FoundationError> {
    Ok(sqlx::query_scalar(
        "WITH receipts AS MATERIALIZED (
         SELECT r.work_ref,c.state,r.request_ref,r.created_at,result.research_points IS NOT NULL AS usable
         FROM linggan_topic_work_research_points_request r
         JOIN linggan_ai_research_item_outcome c USING(item_ref)
         LEFT JOIN linggan_topic_work_research_points_result result USING(request_ref)
         WHERE r.domain_ref=$1
        ), latest AS (
         SELECT DISTINCT ON(work_ref) work_ref,state,usable
         FROM receipts ORDER BY work_ref,created_at DESC,request_ref DESC
        )
        SELECT jsonb_build_object(
          'pendingStageCount',count(*) FILTER(WHERE state IN('pending','running')),
          'succeededStageCount',count(*) FILTER(WHERE usable AND state='succeeded'),
          'failedStageCount',count(*) FILTER(WHERE state IN('failed','skipped')),
          'completedReceiptCount',(SELECT count(*) FROM receipts WHERE usable)
        ) FROM latest",
    ).bind(domain).fetch_one(db.pool()).await?)
}
