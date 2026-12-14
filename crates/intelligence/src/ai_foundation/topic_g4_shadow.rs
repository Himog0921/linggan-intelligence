//! Local, opt-in observation of the assignment directory. No assignment or admission reads it.
mod catalog;
mod ranking;
mod source;

use crate::{
    model_settings::ModelError,
    pi_adapter::{PiAdapter, WEMM_REVISION},
};
use catalog::Catalog;
use linggan_storage_postgres::Database;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction, postgres::PgListener};
use std::time::Instant;
use uuid::Uuid;

const ENCODING_VERSION: &str = "topic-g4-label-definition-inclusions.v1";
pub const MAX_WINDOWS: u32 = 8;
// Keep optional G4 inference batches small when the production database shares the host.
const EMBEDDING_BATCH_SIZE: usize = 4;

fn embedding_batch_size(adapter: &PiAdapter) -> usize {
    if adapter.uses_shared_g4() {
        1
    } else {
        EMBEDDING_BATCH_SIZE
    }
}

pub struct Selection {
    pub domain: Uuid,
    /// PostgreSQL timestamptz input. Provide an explicit UTC offset for reproducible replay.
    pub since: Option<String>,
    pub max_windows: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum ShadowError {
    #[error("无法读取或保存旁路数据")]
    Database(#[from] sqlx::Error),
    #[error("无法读取当前主题目录")]
    Directory(#[from] ModelError),
    #[error("主题目录格式无效")]
    InvalidCatalog,
    #[error("向量索引无效")]
    InvalidIndex,
    #[error("领域或窗口数量无效")]
    InvalidSelection,
    #[error("找不到所选领域")]
    DomainNotFound,
    #[error("本地向量编码失败")]
    Encoder(ModelError),
}

#[derive(Clone, Copy)]
enum Outcome {
    Ranked,
    CatalogChanged,
    SourceUnavailable,
    SourceChanged,
    InputRejected,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ranked => "ranked",
            Self::CatalogChanged => "catalog_changed",
            Self::SourceUnavailable => "source_unavailable",
            Self::SourceChanged => "source_changed",
            Self::InputRejected => "input_rejected",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    domain_ref: Uuid,
    model_revision: &'static str,
    encoding_version: &'static str,
    catalog_hash: String,
    catalog_size: usize,
    missing_vectors: usize,
    pending_windows: i64,
    archived_ranked_windows: i64,
    withheld_windows: i64,
    domain_active: bool,
    automation_enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tick {
    outcome: &'static str,
    vectors_written: usize,
    ranked_written: usize,
    withheld_written: usize,
    encoder_error: Option<&'static str>,
    elapsed_ms: u128,
    receipts: Vec<TickReceipt>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TickReceipt {
    window_ref: Uuid,
    outcome: &'static str,
}

impl Tick {
    fn new() -> Self {
        Self {
            outcome: "complete",
            vectors_written: 0,
            ranked_written: 0,
            withheld_written: 0,
            encoder_error: None,
            elapsed_ms: 0,
            receipts: Vec::new(),
        }
    }

    fn stop(mut self, outcome: &'static str) -> Self {
        self.outcome = outcome;
        self
    }

    fn encoder_error(mut self, error: ModelError) -> Self {
        self.encoder_error = Some(error.code());
        self.stop("encoder_unavailable")
    }
}

impl Status {
    pub fn has_pending_work(&self) -> bool {
        self.missing_vectors > 0 || self.pending_windows > 0
    }
}

impl Tick {
    pub fn made_progress(&self) -> bool {
        self.vectors_written > 0 || self.ranked_written > 0 || self.withheld_written > 0
    }

    pub fn can_continue(&self) -> bool {
        matches!(self.outcome, "complete" | "indexing" | "empty_catalog")
    }
}

pub struct WorkQueue {
    listener: PgListener,
}

impl WorkQueue {
    pub async fn listen(db: &Database) -> Result<Self, ShadowError> {
        let mut listener = PgListener::connect_with(db.pool()).await?;
        listener.listen("linggan_topic_g4_work").await?;
        Ok(Self { listener })
    }

    pub async fn notified(&mut self, domain: &str) -> Result<(), ShadowError> {
        loop {
            if self.listener.recv().await?.payload() == domain {
                return Ok(());
            }
        }
    }

    pub async fn pending(db: &Database, domain: Uuid) -> Result<Option<i64>, ShadowError> {
        Ok(sqlx::query_scalar(
            "SELECT generation FROM linggan_topic_g4_work_queue
             WHERE domain_ref=$1 AND handled_generation<generation",
        )
        .bind(domain)
        .fetch_optional(db.pool())
        .await?)
    }

    pub async fn enqueue(db: &Database, domain: Uuid) -> Result<(), ShadowError> {
        sqlx::query("SELECT linggan_topic_g4_enqueue($1)")
            .bind(domain)
            .execute(db.pool())
            .await?;
        Ok(())
    }

    pub async fn acknowledge(
        db: &Database,
        domain: Uuid,
        generation: i64,
    ) -> Result<(), ShadowError> {
        sqlx::query(
            "UPDATE linggan_topic_g4_work_queue SET handled_generation=$2
             WHERE domain_ref=$1 AND generation=$2 AND handled_generation<$2",
        )
        .bind(domain)
        .bind(generation)
        .execute(db.pool())
        .await?;
        Ok(())
    }
}

async fn begin_read(db: &Database) -> Result<Transaction<'_, Postgres>, ShadowError> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

fn validate(selection: &Selection) -> Result<(), ShadowError> {
    if selection.domain.is_nil() || !(1..=MAX_WINDOWS).contains(&selection.max_windows) {
        return Err(ShadowError::InvalidSelection);
    }
    Ok(())
}

async fn ready(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
) -> Result<(bool, bool), ShadowError> {
    let (domain_active, automation_enabled): (Option<bool>, bool) = sqlx::query_as(
        "SELECT (SELECT status='active' FROM observation_domain WHERE domain_ref=$1),
                (SELECT count(*)=2 FROM linggan_ai_control
                 WHERE scope_key IN ('global','executor') AND enabled)",
    )
    .bind(domain)
    .fetch_one(&mut **tx)
    .await?;
    Ok((
        domain_active.ok_or(ShadowError::DomainNotFound)?,
        automation_enabled,
    ))
}

pub async fn status(db: &Database, selection: &Selection) -> Result<Status, ShadowError> {
    validate(selection)?;
    let mut tx = begin_read(db).await?;
    let (domain_active, automation_enabled) = ready(&mut tx, selection.domain).await?;
    let catalog = Catalog::read(&mut tx, selection.domain).await?;
    let missing_vectors = catalog.index(&mut tx).await?.missing.len();
    let (pending_windows, ranked_windows, withheld_windows) =
        source::counts(&mut tx, selection).await?;
    tx.commit().await?;
    Ok(Status {
        domain_ref: selection.domain,
        model_revision: WEMM_REVISION,
        encoding_version: ENCODING_VERSION,
        catalog_size: catalog.len(),
        catalog_hash: catalog.hash,
        missing_vectors,
        pending_windows,
        archived_ranked_windows: ranked_windows,
        withheld_windows,
        domain_active,
        automation_enabled,
    })
}

/// Compute at most one definition batch and one bounded group of assignment windows per tick.
pub async fn run_once(
    db: &Database,
    adapter: &PiAdapter,
    selection: &Selection,
) -> Result<Tick, ShadowError> {
    let started = Instant::now();
    let mut tick = process_once(db, adapter, selection).await?;
    tick.elapsed_ms = started.elapsed().as_millis();
    Ok(tick)
}

async fn process_once(
    db: &Database,
    adapter: &PiAdapter,
    selection: &Selection,
) -> Result<Tick, ShadowError> {
    validate(selection)?;
    let mut tick = Tick::new();
    if adapter.wemm_revision() != WEMM_REVISION {
        return Ok(tick.stop("encoder_revision_mismatch"));
    }
    let mut tx = begin_read(db).await?;
    if ready(&mut tx, selection.domain).await? != (true, true) {
        return Ok(tick.stop("paused"));
    }
    let catalog = Catalog::read(&mut tx, selection.domain).await?;
    let mut index = catalog.index(&mut tx).await?;
    let windows = source::pending(&mut tx, selection).await?;
    let mut prepared = Vec::with_capacity(windows.len());
    for window in &windows {
        prepared.push(source::prepare(&mut tx, selection.domain, window, &catalog).await?);
    }
    tx.commit().await?;

    if !index.missing.is_empty() {
        let batch = &index.missing[..index.missing.len().min(embedding_batch_size(adapter))];
        let inputs: Vec<_> = batch.iter().map(|item| item.text.clone()).collect();
        match adapter.embed_wemm_documents(&inputs).await {
            Ok(vectors) => {
                let mut tx = db.pool().begin().await?;
                if let Some(reason) = changed(&mut tx, selection.domain, &catalog).await? {
                    return Ok(tick.stop(reason));
                }
                tick.vectors_written = catalog::save(&mut tx, batch, &vectors).await?;
                index = catalog.index(&mut tx).await?;
                tx.commit().await?;
            }
            Err(ModelError::InputLimit) => tick = tick.stop("definition_input_rejected"),
            Err(error) => tick = tick.encoder_error(error),
        }
    }
    let mut outcomes = Vec::new();
    for (window, prepared) in windows.iter().zip(prepared) {
        let (outcome, ranking) = match prepared {
            source::Preparation::Withheld(reason) => (reason, None),
            source::Preparation::Eligible(signals) => {
                if tick.outcome != "complete" || catalog.is_empty() || !index.missing.is_empty() {
                    continue;
                }
                match rank_signals(adapter, &signals, &index).await {
                    Ok(ranking) => (Outcome::Ranked, Some(ranking)),
                    Err(ShadowError::Encoder(ModelError::InputLimit)) => {
                        (Outcome::InputRejected, None)
                    }
                    Err(ShadowError::Encoder(error)) => {
                        tick = tick.encoder_error(error);
                        continue;
                    }
                    Err(error) => return Err(error),
                }
            }
        };
        outcomes.push((window, outcome, ranking));
    }
    if tick.outcome == "complete" && (catalog.is_empty() || !index.missing.is_empty()) {
        tick.outcome = if catalog.is_empty() {
            "empty_catalog"
        } else {
            "indexing"
        };
    }
    if outcomes.is_empty() {
        return Ok(tick);
    }
    let mut tx = db.pool().begin().await?;
    if let Some(reason) = changed(&mut tx, selection.domain, &catalog).await? {
        return Ok(tick.stop(reason));
    }
    for (window, mut outcome, mut ranking) in outcomes {
        if ranking.is_some() && !source::still_eligible(&mut tx, window.reference).await? {
            outcome = Outcome::SourceUnavailable;
            ranking = None;
        }
        let inserted = source::save(&mut tx, window, outcome, ranking).await?;
        if inserted == 1 {
            tick.receipts.push(TickReceipt {
                window_ref: window.reference,
                outcome: outcome.as_str(),
            });
            match outcome {
                Outcome::Ranked => tick.ranked_written += 1,
                _ => tick.withheld_written += 1,
            }
        }
    }
    tx.commit().await?;
    Ok(tick)
}

async fn changed(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    catalog: &Catalog,
) -> Result<Option<&'static str>, ShadowError> {
    if ready(tx, domain).await? != (true, true) {
        return Ok(Some("paused"));
    }
    let current = Catalog::read(tx, domain).await?;
    Ok((current.versions != catalog.versions).then_some("catalog_changed"))
}

async fn rank_signals(
    adapter: &PiAdapter,
    signals: &[source::Signal],
    index: &catalog::Index,
) -> Result<Value, ShadowError> {
    let mut results = Vec::with_capacity(signals.len());
    for chunk in signals.chunks(embedding_batch_size(adapter)) {
        let texts: Vec<_> = chunk
            .iter()
            .map(|signal| signal.statement.clone())
            .collect();
        let queries = adapter
            .embed_wemm_documents(&texts)
            .await
            .map_err(ShadowError::Encoder)?;
        for (signal, query) in chunk.iter().zip(queries) {
            let ranking = ranking::rank(signal.index, &query, &index.ranked, signal.recorded_match)
                .ok_or(ShadowError::InvalidIndex)?;
            results.push(json!({"recordedStatus": signal.recorded_status, "ranking": ranking}));
        }
    }
    Ok(json!(results))
}

/// An archived rank is available only while its original source and exact directory qualify.
pub async fn receipt(db: &Database, domain: Uuid, window: Uuid) -> Result<Value, ShadowError> {
    let mut tx = begin_read(db).await?;
    let result = source::receipt(&mut tx, domain, window).await?;
    tx.commit().await?;
    Ok(result)
}
