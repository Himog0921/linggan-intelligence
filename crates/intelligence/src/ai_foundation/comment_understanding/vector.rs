//! G4 (Mog 2026-11-30, root fix for the catalog limit): local WeMM vectors for Problem
//! definitions, used to rank consolidation pairs (T3) and to recall a bounded catalog for a unit
//! whose domain is past the full-catalog limit (T1).
//!
//! Only definitions are stored as vectors. A comment is embedded transiently for recall and its
//! vector never leaves the call that computed it. Vectors rank and recall only; whether two
//! Problems are the same, or which Problem a comment supports, is always decided by the model
//! under the ordinary contracts and admitted by this crate.
//!
//! Every encoding request passes the `comment_embedding` task gate first: the task must be
//! connected, its three switches (global, executor, task) on, its budget configured and, when
//! capped, not exhausted for the budget day. The runtime is the local WeMM process owned by
//! [`PiAdapter`]; nothing is sent off the machine.
use crate::{
    ai_foundation::store::FoundationError, model_settings::ModelError, pi_adapter::PiAdapter,
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub const EMBEDDING_CONTRACT: &str = "comment-embedding.local-wemm.v1";
pub const DEFINITION_TEXT_VERSION: &str = "comment-problem-definition-text.v1";
/// Plan §5.7: neighbours asked per new candidate, and the similarity a pair must reach.
pub const PAIR_TOP_K: usize = 8;
pub const PAIR_FLOOR: f64 = 0.45;
/// Plan §5.7: definitions recalled per target, and the most a recalled catalog may show.
pub const RECALL_TOP_K: usize = 25;
pub const CATALOG_RECALL_CAP: usize = 150;
/// The most definitions one pass of the operator backfill encodes; it holds no item lease.
pub const FILL_LIMIT: usize = 1024;
const TASK: &str = "comment_embedding";

/// Live Problems as the catalog shows them: current after redirects, created by V2, and not
/// derived from a withdrawn comment. `d` is the definition alias.
macro_rules! live_definition {
    () => {
        " JOIN linggan_comment_problem_resolution live_resolution
  ON live_resolution.problem_ref=d.problem_ref AND live_resolution.current_ref=d.problem_ref
  WHERE d.origin_invocation_ref IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=d.problem_ref) "
    };
}

#[derive(Debug, thiserror::Error)]
pub enum VectorError {
    /// The `comment_embedding` gate refused; nothing was encoded or charged.
    #[error("comment_embedding_denied: {0:?}")]
    Denied(Vec<String>),
    /// The local runtime failed or answered outside its contract.
    #[error("comment_embedding_unavailable")]
    Runtime(ModelError),
    #[error("{0}")]
    Foundation(#[from] FoundationError),
}

impl From<sqlx::Error> for VectorError {
    fn from(error: sqlx::Error) -> Self {
        Self::Foundation(error.into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    DefinitionVector,
    RecallQuery,
}

impl Purpose {
    fn as_str(self) -> &'static str {
        match self {
            Self::DefinitionVector => "definition_vector",
            Self::RecallQuery => "recall_query",
        }
    }
}

/// The canonical text a definition is encoded from (plan §5.5: label + actor + goal + barrier).
/// `context` is left out on purpose: it only qualifies a barrier and would pull unrelated
/// Problems with the same circumstances together.
pub fn definition_text(label: &str, actor: Option<&str>, goal: &str, barrier: &str) -> String {
    let mut text = format!("需求：{}\n", label.trim());
    if let Some(actor) = actor.map(str::trim).filter(|actor| !actor.is_empty()) {
        text.push_str(&format!("主体：{actor}\n"));
    }
    text.push_str(&format!("目标：{}\n障碍：{}", goal.trim(), barrier.trim()));
    text
}

pub(crate) fn vector_literal(values: &[f32]) -> String {
    let mut literal = String::with_capacity(values.len() * 12 + 2);
    literal.push('[');
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            literal.push(',');
        }
        literal.push_str(&value.to_string());
    }
    literal.push(']');
    literal
}

/// Whether the gate would admit a request now, without charging anything. Returns the current
/// task configuration. Budget usage is checked only when charging.
pub(crate) async fn check_in(tx: &mut Transaction<'_, Postgres>) -> Result<Uuid, VectorError> {
    let row = sqlx::query(
        "SELECT t.lifecycle,t.handler_contract,c.task_config_ref,c.execution_contract,c.budget_mode,c.model_config_ref
         FROM linggan_ai_task t JOIN linggan_ai_task_setting s USING(task_key)
         JOIN linggan_ai_task_config c ON c.task_config_ref=s.current_config_ref AND c.task_key=s.task_key
         WHERE t.task_key=$1 FOR SHARE OF s",
    )
    .bind(TASK)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(FoundationError::NotFound)?;
    let mut denied = Vec::new();
    if row.get::<String, _>("lifecycle") != "active" {
        denied.push("task_not_connected".to_owned());
    }
    let handler: Option<String> = row.get("handler_contract");
    if handler.as_deref() != Some(EMBEDDING_CONTRACT)
        || row.get::<Option<String>, _>("execution_contract") != handler
    {
        denied.push("handler_version_not_connected".to_owned());
    }
    if row.get::<String, _>("budget_mode") == "unconfigured" {
        denied.push("daily_budget_unconfigured".to_owned());
    }
    // The runtime is fixed by the adapter; a configured provider model would be ignored, so it
    // is refused rather than silently overridden.
    if row.get::<Option<Uuid>, _>("model_config_ref").is_some() {
        denied.push("model_configuration_unqualified".to_owned());
    }
    let controls = sqlx::query(
        "SELECT scope_key,enabled FROM linggan_ai_control WHERE scope_key IN ('global','executor',$1)
         ORDER BY scope_key FOR SHARE",
    )
    .bind(format!("task:{TASK}"))
    .fetch_all(&mut **tx)
    .await?;
    if controls.len() != 3 {
        denied.push("control_not_configured".to_owned());
    }
    for control in controls {
        if !control.get::<bool, _>("enabled") {
            denied.push(format!(
                "{}_off",
                control.get::<String, _>("scope_key").replace(':', "_")
            ));
        }
    }
    if denied.is_empty() {
        Ok(row.get("task_config_ref"))
    } else {
        Err(VectorError::Denied(denied))
    }
}

/// Admits and charges one encoding request in the caller's transaction. The charge is final:
/// the local runtime has no unknown usage, and a failed call stays charged.
async fn charge_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    purpose: Purpose,
    model_revision: &str,
    texts: &[String],
) -> Result<Uuid, VectorError> {
    let config = check_in(tx).await?;
    // The same per-task day lock as model budgets, so the read and the charge share one day.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended(current_database()||':'||current_schema()||':ai-budget:'||$1,4540139))")
        .bind(TASK)
        .execute(&mut **tx)
        .await?;
    let chars: i64 = texts.iter().map(|text| text.chars().count() as i64).sum();
    let row = sqlx::query(
        "SELECT c.budget_mode,c.daily_token_limit,
          (SELECT COALESCE(sum(char_count),0)::bigint FROM linggan_comment_embedding_call
           WHERE budget_day=linggan_ai_budget_day(scope_001_now())) AS used
         FROM linggan_ai_task_config c WHERE c.task_config_ref=$1",
    )
    .bind(config)
    .fetch_one(&mut **tx)
    .await?;
    if row.get::<String, _>("budget_mode") == "capped"
        && row
            .get::<i64, _>("used")
            .checked_add(chars)
            .is_none_or(|total| total > row.get::<Option<i64>, _>("daily_token_limit").unwrap_or(0))
    {
        return Err(VectorError::Denied(vec!["daily_budget_exhausted".into()]));
    }
    let call = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_comment_embedding_call(call_ref,task_config_ref,purpose,domain_ref,model_revision,text_count,char_count,budget_day)
         VALUES($1,$2,$3,$4,$5,$6,$7,linggan_ai_budget_day(scope_001_now()))",
    )
    .bind(call)
    .bind(config)
    .bind(purpose.as_str())
    .bind(domain)
    .bind(model_revision)
    .bind(texts.len() as i32)
    .bind(chars)
    .execute(&mut **tx)
    .await?;
    Ok(call)
}

/// What the `comment_embedding` gate and the runtime's recent health allow right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    /// The gate refuses (not configured, or a switch is off).
    Closed,
    /// Recent runtime failures back encoding off; nothing is attempted or charged.
    BackingOff,
    /// A capped budget is used up for the budget day.
    BudgetExhausted,
    Open,
}

/// Reads readiness without charging: the gate, the failure backoff and, for a capped budget,
/// whether anything is left today.
pub async fn readiness_in(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Readiness, FoundationError> {
    let config = match check_in(tx).await {
        Ok(config) => config,
        Err(VectorError::Denied(_)) => return Ok(Readiness::Closed),
        Err(VectorError::Foundation(error)) => return Err(error),
        Err(VectorError::Runtime(_)) => return Ok(Readiness::BackingOff),
    };
    let (backing_off, exhausted): (bool, bool) = sqlx::query_as(
        "SELECT COALESCE(linggan_comment_embedding_backoff_until()>scope_001_now(),false),
          c.budget_mode='capped' AND (SELECT COALESCE(sum(char_count),0) FROM linggan_comment_embedding_call
            WHERE budget_day=linggan_ai_budget_day(scope_001_now()))>=c.daily_token_limit
         FROM linggan_ai_task_config c WHERE c.task_config_ref=$1",
    )
    .bind(config)
    .fetch_one(&mut **tx)
    .await?;
    Ok(if backing_off {
        Readiness::BackingOff
    } else if exhausted {
        Readiness::BudgetExhausted
    } else {
        Readiness::Open
    })
}

/// Whether a unit past the full-catalog limit could be dispatched in recall mode now: recall
/// is qualified by a real-comment evaluation for the pinned runtime, the gate is open, the
/// runtime is not backing off and the budget is not used up. Missing definition vectors only
/// delay a unit (it waits without being charged), so they do not count here.
pub async fn recall_available_in(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<bool, FoundationError> {
    if !super::recall::recall_qualified(crate::pi_adapter::WEMM_REVISION) {
        return Ok(false);
    }
    Ok(readiness_in(tx).await? == Readiness::Open)
}

/// Encodes `texts` in runtime-sized chunks, each admitted and charged in its own short
/// transaction before the runtime is called, and records whether the call succeeded. No
/// transaction is held across a model call.
pub(crate) async fn embed(
    db: &Database,
    adapter: &PiAdapter,
    domain: Uuid,
    purpose: Purpose,
    texts: &[String],
) -> Result<Vec<Vec<f32>>, VectorError> {
    let mut vectors = Vec::with_capacity(texts.len());
    for chunk in texts.chunks(crate::pi_adapter::WEMM_MAX_TEXTS) {
        let mut tx = db.pool().begin().await?;
        let call = charge_in(&mut tx, domain, purpose, adapter.wemm_revision(), chunk).await?;
        tx.commit().await?;
        let encoded = adapter.embed_wemm_documents(chunk).await;
        let result = match &encoded {
            Ok(_) => "ok",
            Err(error) if rejected(error) => "rejected",
            Err(_) => "runtime_failure",
        };
        sqlx::query("INSERT INTO linggan_comment_embedding_outcome(call_ref,result) VALUES($1,$2)")
            .bind(call)
            .bind(result)
            .execute(db.pool())
            .await?;
        vectors.extend(encoded.map_err(VectorError::Runtime)?);
    }
    Ok(vectors)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fill {
    pub computed: usize,
    /// Definitions the runtime refused on their own and that are recorded as rejected.
    pub rejected: usize,
    /// Live definitions still without a vector after this pass (more than [`FILL_LIMIT`]).
    pub remaining: usize,
}

struct Missing {
    definition_ref: Uuid,
    text: String,
}

async fn missing_in(
    db: &Database,
    domain: Uuid,
    revision: &str,
    limit: usize,
) -> Result<(Vec<Missing>, usize), VectorError> {
    let total: i64 = sqlx::query_scalar(concat!(
        "SELECT count(*) FROM linggan_comment_problem_definition d",
        live_definition!(),
        "AND d.domain_ref=$1 AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector v
           WHERE v.definition_ref=d.definition_ref AND v.model_revision=$2)
         AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector_active_rejection x
           WHERE x.definition_ref=d.definition_ref AND x.model_revision=$2)"
    ))
    .bind(domain)
    .bind(revision)
    .fetch_one(db.pool())
    .await?;
    let rows = sqlx::query(concat!(
        "SELECT d.definition_ref,d.label,d.actor,d.goal,d.barrier
         FROM linggan_comment_problem_definition d",
        live_definition!(),
        "AND d.domain_ref=$1 AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector v
           WHERE v.definition_ref=d.definition_ref AND v.model_revision=$2)
         AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector_active_rejection x
           WHERE x.definition_ref=d.definition_ref AND x.model_revision=$2)
         ORDER BY d.created_at,d.definition_ref LIMIT $3"
    ))
    .bind(domain)
    .bind(revision)
    .bind(limit as i64)
    .fetch_all(db.pool())
    .await?;
    let missing = rows
        .into_iter()
        .map(|row| {
            Ok(Missing {
                definition_ref: row.try_get("definition_ref")?,
                text: definition_text(
                    row.try_get::<String, _>("label")?.as_str(),
                    row.try_get::<Option<String>, _>("actor")?.as_deref(),
                    row.try_get::<String, _>("goal")?.as_str(),
                    row.try_get::<String, _>("barrier")?.as_str(),
                ),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    Ok((missing, total as usize))
}

/// Number of live definitions of the domain that still have no vector for `revision`.
pub async fn missing_count(
    db: &Database,
    domain: Uuid,
    revision: &str,
) -> Result<usize, VectorError> {
    Ok(missing_in(db, domain, revision, 0).await?.1)
}

/// Computes the vectors the domain's live definitions are missing, at most `limit` per pass.
/// Concurrent fills are harmless: the first vector for a definition and revision is kept.
pub async fn fill_domain(
    db: &Database,
    adapter: &PiAdapter,
    domain: Uuid,
    limit: usize,
) -> Result<Fill, VectorError> {
    let revision = adapter.wemm_revision().to_owned();
    let (missing, total) = missing_in(db, domain, &revision, limit).await?;
    if missing.is_empty() {
        return Ok(Fill::default());
    }
    let mut computed = 0;
    let mut rejected_count = 0;
    for batch in missing.chunks(crate::pi_adapter::WEMM_MAX_TEXTS) {
        let texts: Vec<String> = batch.iter().map(|m| m.text.clone()).collect();
        match embed(db, adapter, domain, Purpose::DefinitionVector, &texts).await {
            Ok(vectors) => computed += store_vectors(db, &revision, batch, &vectors).await?,
            // The runtime refused this batch's input: find the definition it refuses by encoding
            // the batch one by one, keep the rest, and record the refused one so it is not
            // retried for this revision instead of holding the domain back.
            Err(VectorError::Runtime(error)) if rejected(&error) => {
                for definition in batch {
                    let single = std::slice::from_ref(&definition.text);
                    match embed(db, adapter, domain, Purpose::DefinitionVector, single).await {
                        Ok(vectors) => {
                            computed += store_vectors(
                                db,
                                &revision,
                                std::slice::from_ref(definition),
                                &vectors,
                            )
                            .await?;
                        }
                        Err(VectorError::Runtime(error)) if rejected(&error) => {
                            rejected_count += sqlx::query(
                                "INSERT INTO linggan_comment_problem_definition_vector_rejection(rejection_ref,definition_ref,model_revision,text_sha256)
                                 VALUES($1,$2,$3,$4)",
                            )
                            .bind(Uuid::new_v4())
                            .bind(definition.definition_ref)
                            .bind(&revision)
                            .bind(content_hash(&definition.text))
                            .execute(db.pool())
                            .await?
                            .rows_affected() as usize;
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(Fill {
        computed,
        rejected: rejected_count,
        remaining: total.saturating_sub(missing.len()),
    })
}

/// Only an input the runtime explicitly refuses (`invalid_request`) or that fails the local
/// bounds is a rejection. A runtime that failed (`runtime_failed`, memory pressure, a dead or
/// out-of-step process, an unusable vector) says nothing about the input: it is a runtime
/// failure, backs the runtime off and is never recorded against a definition.
fn rejected(error: &ModelError) -> bool {
    matches!(error, ModelError::InputLimit)
}

async fn store_vectors(
    db: &Database,
    revision: &str,
    definitions: &[Missing],
    vectors: &[Vec<f32>],
) -> Result<usize, VectorError> {
    let mut tx = db.pool().begin().await?;
    let mut stored = 0;
    for (definition, vector) in definitions.iter().zip(vectors) {
        stored += sqlx::query(
            "INSERT INTO linggan_comment_problem_definition_vector(definition_ref,model_revision,text_version,text_sha256,vector)
             VALUES($1,$2,$3,$4,$5::text::public.vector) ON CONFLICT DO NOTHING",
        )
        .bind(definition.definition_ref)
        .bind(revision)
        .bind(DEFINITION_TEXT_VERSION)
        .bind(content_hash(&definition.text))
        .bind(vector_literal(vector))
        .execute(&mut *tx)
        .await?
        .rows_affected() as usize;
    }
    tx.commit().await?;
    Ok(stored)
}

/// Definitions one maintenance step encodes: two runtime requests.
pub const MAINTENANCE_LIMIT: usize = 64;

/// One bounded maintenance step of the executor (S1): while the gate is open and the runtime is
/// not backing off, encode up to [`MAINTENANCE_LIMIT`] missing definition vectors of the domain
/// whose oldest live definition lacks one. Research and consolidation items never encode
/// definitions themselves; they wait until this step (or the backfill) has filled them.
pub async fn maintain(
    db: &Database,
    adapter: &PiAdapter,
) -> Result<Option<(Uuid, Fill)>, VectorError> {
    let mut tx = db.pool().begin().await?;
    if readiness_in(&mut tx).await? != Readiness::Open {
        return Ok(None);
    }
    let domain: Option<Uuid> = sqlx::query_scalar(concat!(
        "SELECT d.domain_ref FROM linggan_comment_problem_definition d",
        live_definition!(),
        "AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector v
           WHERE v.definition_ref=d.definition_ref AND v.model_revision=$1)
         AND NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector_active_rejection x
           WHERE x.definition_ref=d.definition_ref AND x.model_revision=$1)
         ORDER BY d.created_at,d.definition_ref LIMIT 1"
    ))
    .bind(adapter.wemm_revision())
    .fetch_optional(&mut *tx)
    .await?;
    tx.rollback().await?;
    let Some(domain) = domain else {
        return Ok(None);
    };
    Ok(Some((
        domain,
        fill_domain(db, adapter, domain, MAINTENANCE_LIMIT).await?,
    )))
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackfillDomain {
    pub domain_ref: Uuid,
    pub live_definitions: usize,
    pub missing_before: usize,
    pub computed: usize,
    /// Definitions the runtime refused on their own; recorded and no longer missing.
    pub rejected: usize,
    pub missing_after: usize,
}

/// Operator backfill (G4). A dry run only counts, per domain, the live definitions that have no
/// vector for the pinned revision; it neither starts the runtime nor writes. `apply` computes
/// them through the ordinary `comment_embedding` gate and charge, so it requires the task to be
/// configured and switched on, and stops at the first refusal or runtime failure.
pub async fn backfill(
    db: &Database,
    adapter: Option<&PiAdapter>,
    domain: Option<Uuid>,
) -> Result<Vec<BackfillDomain>, VectorError> {
    let revision = adapter.map_or(crate::pi_adapter::WEMM_REVISION, PiAdapter::wemm_revision);
    let domains: Vec<(Uuid, i64)> = sqlx::query_as(concat!(
        "SELECT d.domain_ref,count(*) FROM linggan_comment_problem_definition d",
        live_definition!(),
        "AND ($1::uuid IS NULL OR d.domain_ref=$1) GROUP BY d.domain_ref ORDER BY d.domain_ref"
    ))
    .bind(domain)
    .fetch_all(db.pool())
    .await?;
    let mut receipts = Vec::new();
    for (domain, live) in domains {
        let missing_before = missing_count(db, domain, revision).await?;
        let (mut computed, mut rejected) = (0, 0);
        if let Some(adapter) = adapter {
            loop {
                let fill = fill_domain(db, adapter, domain, FILL_LIMIT).await?;
                computed += fill.computed;
                rejected += fill.rejected;
                if fill.remaining == 0 || fill.computed + fill.rejected == 0 {
                    break;
                }
            }
        }
        receipts.push(BackfillDomain {
            domain_ref: domain,
            live_definitions: live as usize,
            missing_before,
            computed,
            rejected,
            missing_after: missing_count(db, domain, revision).await?,
        });
    }
    Ok(receipts)
}

/// Live definitions of `domain` whose encoding is actively rejected for `revision`.
pub async fn rejected_count_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    revision: &str,
) -> Result<i64, FoundationError> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT count(*) FROM linggan_comment_problem_definition d",
        live_definition!(),
        "AND d.domain_ref=$1 AND EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector_active_rejection x
           WHERE x.definition_ref=d.definition_ref AND x.model_revision=$2)"
    ))
    .bind(domain)
    .bind(revision)
    .fetch_one(&mut **tx)
    .await?)
}

/// Operator retry of actively rejected definitions (append-only). With `apply`, a retry record
/// is appended for each, which ends its rejection, so the next fill encodes it again (and, if
/// the runtime still refuses it, records a new rejection). Returns how many are rejected now.
pub async fn retry_rejected(
    db: &Database,
    domain: Option<Uuid>,
    revision: &str,
    reason: &str,
    apply: bool,
) -> Result<u64, VectorError> {
    if !crate::ai_foundation::store::valid_reason(reason, 300) {
        return Err(FoundationError::Invalid.into());
    }
    let mut tx = db.pool().begin().await?;
    let rejected: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT d.definition_ref FROM linggan_comment_problem_definition d",
        live_definition!(),
        "AND ($1::uuid IS NULL OR d.domain_ref=$1)
         AND EXISTS(SELECT 1 FROM linggan_comment_problem_definition_vector_active_rejection x
           WHERE x.definition_ref=d.definition_ref AND x.model_revision=$2)
         ORDER BY d.definition_ref"
    ))
    .bind(domain)
    .bind(revision)
    .fetch_all(&mut *tx)
    .await?;
    if apply {
        for definition in &rejected {
            sqlx::query(
                "INSERT INTO linggan_comment_problem_definition_vector_retry(retry_ref,definition_ref,model_revision,reason)
                 VALUES($1,$2,$3,$4)",
            )
            .bind(Uuid::new_v4())
            .bind(definition)
            .bind(revision)
            .bind(reason)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(rejected.len() as u64)
}

/// The live Problems nearest to `query` by cosine similarity, best first, ties by reference.
/// Only definitions with a vector for `revision` take part.
pub(crate) async fn nearest_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    revision: &str,
    query: &str,
    limit: usize,
    floor: Option<f64>,
) -> Result<Vec<(Uuid, f64)>, FoundationError> {
    let rows: Vec<(Uuid, f64)> = sqlx::query_as(concat!(
        "SELECT d.problem_ref,1-(v.vector OPERATOR(public.<=>) $3::text::public.vector) AS similarity
         FROM linggan_comment_problem_definition d
         JOIN linggan_comment_problem_definition_vector v ON v.definition_ref=d.definition_ref AND v.model_revision=$2",
        live_definition!(),
        "AND d.domain_ref=$1
         ORDER BY v.vector OPERATOR(public.<=>) $3::text::public.vector,d.problem_ref LIMIT $4"
    ))
    .bind(domain)
    .bind(revision)
    .bind(query)
    .bind(limit as i64)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|(_, similarity)| floor.is_none_or(|floor| *similarity >= floor))
        .collect())
}

/// The stored vector of a live Problem's definition, as a pgvector literal.
pub(crate) async fn problem_vector_in(
    tx: &mut Transaction<'_, Postgres>,
    problem: Uuid,
    revision: &str,
) -> Result<Option<String>, FoundationError> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT v.vector::text FROM linggan_comment_problem_definition d
         JOIN linggan_comment_problem_definition_vector v ON v.definition_ref=d.definition_ref AND v.model_revision=$2",
        live_definition!(),
        "AND d.problem_ref=$1",
    ))
    .bind(problem)
    .bind(revision)
    .fetch_optional(&mut **tx)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition_text_names_each_frame_field_and_skips_an_unknown_actor() {
        assert_eq!(
            definition_text(
                " 孩子写作业启动困难 ",
                Some("小学生的孩子"),
                "按时开始",
                "迟迟不动笔"
            ),
            "需求：孩子写作业启动困难\n主体：小学生的孩子\n目标：按时开始\n障碍：迟迟不动笔"
        );
        assert_eq!(
            definition_text("成人拖延", None, "开始工作", "一直拖"),
            "需求：成人拖延\n目标：开始工作\n障碍：一直拖"
        );
        assert_eq!(
            definition_text("成人拖延", Some("  "), "开始工作", "一直拖"),
            "需求：成人拖延\n目标：开始工作\n障碍：一直拖"
        );
    }

    #[test]
    fn vector_literal_is_pgvector_text() {
        assert_eq!(vector_literal(&[0.5, -0.25, 1.0]), "[0.5,-0.25,1]");
    }
}
