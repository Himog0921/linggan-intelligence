//! Automatic consolidation belongs to a terminal research run, even when its last unit was
//! skipped or cancelled. The origin link and AI command commit with the new batch.
use crate::ai_foundation::{
    TaskKey,
    batch_store::{self, BatchInput, BatchKind, InputRef},
    store::{Command, FoundationError},
    task_config,
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

const TASK: TaskKey = TaskKey::CommentProblemConsolidation;
pub(crate) const MAX_EVALUATION_PAIRS: usize = 16;
const PILOT_BATCH_ENV: &str = "LINGGAN_COMMENT_CONSOLIDATION_PILOT_BATCH";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConsolidationMode {
    Normal,
    Pilot(Uuid),
    Invalid,
}

impl ConsolidationMode {
    pub(crate) fn configured() -> Self {
        Self::from_batch(std::env::var_os(PILOT_BATCH_ENV).as_deref())
    }

    fn from_batch(value: Option<&std::ffi::OsStr>) -> Self {
        match value {
            None => Self::Normal,
            Some(value) => value
                .to_str()
                .and_then(|value| Uuid::parse_str(value).ok())
                .map_or(Self::Invalid, Self::Pilot),
        }
    }

    pub(crate) fn allows(self, pilot_batch: Option<Uuid>) -> bool {
        match self {
            Self::Normal => pilot_batch.is_none(),
            Self::Pilot(batch) => pilot_batch == Some(batch),
            Self::Invalid => false,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartConsolidation {
    pub command_ref: Uuid,
    pub domain_ref: Uuid,
    pub expected_task_revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub research_batch_ref: Option<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub judgment_only: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evaluation_pairs: Vec<[Uuid; 2]>,
}

pub async fn start_consolidation(
    db: &Database,
    request: &StartConsolidation,
) -> Result<Value, FoundationError> {
    start_in_mode(db, request, ConsolidationMode::configured()).await
}

pub(super) async fn start_in_mode(
    db: &Database,
    request: &StartConsolidation,
    mode: ConsolidationMode,
) -> Result<Value, FoundationError> {
    let mut command =
        Command::begin(db, request.command_ref, "comment_consolidation", request).await?;
    if let Some(receipt) = command.replay()? {
        return Ok(receipt);
    }
    if !mode.allows(request.research_batch_ref)
        || request.judgment_only != request.research_batch_ref.is_some()
        || (!request.evaluation_pairs.is_empty() && !request.judgment_only)
    {
        return Err(FoundationError::AdmissionDenied(vec![
            "comment_consolidation_pilot_scope".into(),
        ]));
    }
    let evaluation_pairs = normalize_evaluation_pairs(&request.evaluation_pairs)?;
    if let Some(origin) = request.research_batch_ref {
        lock_pilot_origin(
            &mut command.tx,
            request.domain_ref,
            origin,
            &evaluation_pairs,
        )
        .await?;
    }
    let config =
        task_config::lock_setting(&mut command.tx, TASK, request.expected_task_revision).await?;
    let batch = enqueue_in(
        &mut command.tx,
        request.command_ref,
        config,
        request.domain_ref,
        request.research_batch_ref.map(|origin| (origin, 1)),
        BatchKind::Interactive,
        evaluation_pairs,
    )
    .await?;
    command.finish(json!({"batchRef":batch})).await
}

fn normalize_evaluation_pairs(pairs: &[[Uuid; 2]]) -> Result<Vec<[Uuid; 2]>, FoundationError> {
    let mut unique = std::collections::BTreeSet::new();
    if pairs.len() > MAX_EVALUATION_PAIRS
        || pairs
            .iter()
            .any(|&[a, b]| a == b || !unique.insert([a.min(b), a.max(b)]))
    {
        return Err(FoundationError::Invalid);
    }
    Ok(unique.into_iter().collect())
}

async fn lock_pilot_origin(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    origin: Uuid,
    evaluation_pairs: &[[Uuid; 2]],
) -> Result<(), FoundationError> {
    let source: Option<Uuid> = sqlx::query_scalar(
        "SELECT batch.batch_ref FROM linggan_ai_batch batch
         JOIN linggan_ai_batch_control control USING(batch_ref)
         WHERE batch.batch_ref=$1 AND batch.task_key='comment_understanding'
           AND control.state<>'open'
           AND EXISTS(SELECT 1 FROM linggan_ai_batch_item item
             JOIN linggan_comment_research_unit unit USING(item_ref)
             JOIN linggan_ai_batch_item_control state USING(item_ref)
             WHERE item.batch_ref=batch.batch_ref AND unit.domain_ref=$2
               AND state.output->'newCandidates'>'0'::jsonb)
           AND NOT EXISTS(SELECT 1 FROM linggan_ai_batch_item item
             JOIN linggan_ai_batch_item_control state USING(item_ref)
             WHERE item.batch_ref=batch.batch_ref AND state.state IN ('pending','running'))
         FOR UPDATE OF control",
    )
    .bind(origin)
    .bind(domain)
    .fetch_optional(&mut **tx)
    .await?;
    if source.is_none() {
        return Err(FoundationError::AdmissionDenied(vec![
            "comment_consolidation_pilot_origin_ineligible".into(),
        ]));
    }
    let already_linked: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM linggan_comment_problem_consolidation_batch scope
            JOIN linggan_ai_batch_item item USING(batch_ref)
            WHERE (NOT $2 AND scope.research_batch_ref=$1)
               OR (item.input_ref @> jsonb_build_object('pilotBatchRef',$1::uuid,'judgmentOnly',true)
                 AND (COALESCE(jsonb_array_length(item.input_ref->'evaluationPairs'),0)>0)=$2)
         )",
    )
    .bind(origin)
    .bind(!evaluation_pairs.is_empty())
    .fetch_one(&mut **tx)
    .await?;
    if already_linked {
        return Err(FoundationError::AdmissionDenied(vec![
            "comment_consolidation_pilot_already_linked".into(),
        ]));
    }
    if !evaluation_pairs.is_empty() {
        let problem_refs: Vec<_> = evaluation_pairs
            .iter()
            .flatten()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let found: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM linggan_comment_problem_current p
             WHERE p.domain_ref=$1 AND p.problem_ref=ANY($2) AND NOT EXISTS (
               SELECT 1 FROM linggan_comment_problem_withdrawn_source w WHERE w.problem_ref=p.problem_ref)",
        ).bind(domain).bind(&problem_refs).fetch_one(&mut **tx).await?;
        return if found == problem_refs.len() as i64 {
            Ok(())
        } else {
            Err(FoundationError::NotFound)
        };
    }
    match super::vector::check_in(tx).await {
        Ok(_) => Ok(()),
        Err(super::vector::VectorError::Denied(_)) => Err(FoundationError::AdmissionDenied(vec![
            "comment_consolidation_pilot_requires_vectors".into(),
        ])),
        Err(super::vector::VectorError::Foundation(error)) => Err(error),
        Err(super::vector::VectorError::Runtime(_)) => {
            unreachable!("gate only reads configuration")
        }
    }
}

pub(crate) async fn tick(db: &Database) -> Result<(), FoundationError> {
    tick_in_mode(db, ConsolidationMode::configured()).await
}

pub(super) async fn tick_in_mode(
    db: &Database,
    mode: ConsolidationMode,
) -> Result<(), FoundationError> {
    if mode != ConsolidationMode::Normal {
        return Ok(());
    }
    let pending: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT batch.batch_ref, unit.domain_ref
         FROM linggan_ai_batch batch
         JOIN linggan_ai_batch_control control USING(batch_ref)
         JOIN linggan_ai_control switch ON switch.scope_key='task:comment_problem_consolidation' AND switch.enabled
         JOIN LATERAL (
          SELECT unit.domain_ref FROM linggan_ai_batch_item item
          JOIN linggan_comment_research_unit unit USING(item_ref)
          JOIN linggan_ai_batch_item_control item_control USING(item_ref)
          WHERE item.batch_ref=batch.batch_ref AND item_control.output->'newCandidates' > '0'::jsonb
          LIMIT 1
         ) unit ON true
         WHERE batch.task_key='comment_understanding' AND control.state<>'open'
           AND NOT EXISTS(SELECT 1 FROM linggan_ai_batch_item item
             JOIN linggan_ai_batch_item_control item_control USING(item_ref)
             WHERE item.batch_ref=batch.batch_ref AND item_control.state IN ('pending','running'))
           AND linggan_comment_consolidation_next_registration(batch.batch_ref) IS NOT NULL
         ORDER BY control.finished_at,batch.batch_ref LIMIT 1",
    )
    .fetch_optional(db.pool())
    .await?;
    let Some((origin, domain)) = pending else {
        return Ok(());
    };
    let command_ref = Uuid::new_v4();
    let payload = json!({"researchBatchRef":origin,"domainRef":domain});
    let mut command =
        Command::begin(db, command_ref, "comment_consolidation_automatic", &payload).await?;
    // Serialize producers by origin without sharing a lock between different runs.
    sqlx::query("SELECT 1 FROM linggan_ai_batch_control WHERE batch_ref=$1 FOR UPDATE")
        .bind(origin)
        .execute(&mut *command.tx)
        .await?;
    let config = sqlx::query_scalar(
        "SELECT current_config_ref FROM linggan_ai_task_setting WHERE task_key=$1 FOR SHARE",
    )
    .bind(TASK.as_str())
    .fetch_one(&mut *command.tx)
    .await?;
    let registration: Option<i16> =
        sqlx::query_scalar("SELECT linggan_comment_consolidation_next_registration($1)")
            .bind(origin)
            .fetch_one(&mut *command.tx)
            .await?;
    let Some(registration) = registration else {
        return Ok(());
    };
    match enqueue_in(
        &mut command.tx,
        command_ref,
        config,
        domain,
        Some((origin, registration)),
        BatchKind::Automatic,
        Vec::new(),
    )
    .await
    {
        Ok(batch) => {
            command.finish(json!({"batchRef":batch})).await?;
            Ok(())
        }
        // A fresh configuration or permission can unblock the next tick.
        Err(FoundationError::AdmissionDenied(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

async fn enqueue_in(
    tx: &mut Transaction<'_, Postgres>,
    command: Uuid,
    config: Uuid,
    domain: Uuid,
    origin: Option<(Uuid, i16)>,
    kind: BatchKind,
    evaluation_pairs: Vec<[Uuid; 2]>,
) -> Result<Uuid, FoundationError> {
    let (source, registration) = origin.map_or((None, 1), |(source, registration)| {
        (Some(source), registration)
    });
    let pilot_batch_ref = source.filter(|_| kind == BatchKind::Interactive);
    let inputs = [BatchInput {
        item_key: domain.to_string(),
        input: InputRef::CommentProblemConsolidation {
            domain_ref: domain,
            pilot_batch_ref,
            judgment_only: pilot_batch_ref.is_some(),
            evaluation_pairs,
        },
    }];
    let hash = batch_store::input_hash(TASK, &inputs, false)?;
    let batch = batch_store::insert_batch(tx, command, TASK, config, kind, &inputs, &hash).await?;
    let changed = sqlx::query(
        "INSERT INTO linggan_comment_problem_consolidation_batch(batch_ref,domain_ref,research_batch_ref,registration_no)
         SELECT $1,domain_ref,$3,$4 FROM observation_domain WHERE domain_ref=$2",
    )
    .bind(batch)
    .bind(domain)
    // The pilot's source is frozen in the item. It does not claim the source's formal
    // consolidation slot, which is used to select the automatic backlog.
    .bind(source.filter(|_| pilot_batch_ref.is_none()))
    .bind(registration)
    .execute(&mut **tx)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(FoundationError::NotFound);
    }
    Ok(batch)
}

#[test]
fn consolidation_mode_denies_unselected_work() {
    use std::ffi::OsStr;

    let selected = Uuid::new_v4();
    let other = Uuid::new_v4();
    let selected_text = selected.to_string();

    let normal = ConsolidationMode::from_batch(None);
    assert!(normal.allows(None));
    assert!(!normal.allows(Some(selected)));

    let pilot = ConsolidationMode::from_batch(Some(OsStr::new(&selected_text)));
    assert!(pilot.allows(Some(selected)));
    assert!(!pilot.allows(Some(other)));
    assert!(!pilot.allows(None));

    for invalid_value in ["", "d7275696"] {
        let invalid = ConsolidationMode::from_batch(Some(OsStr::new(invalid_value)));
        assert_eq!(invalid, ConsolidationMode::Invalid);
        assert!(!invalid.allows(None));
        assert!(!invalid.allows(Some(selected)));
    }
}
