//! Direction proposals are committed with their receipt and stay outside the published catalog.
use super::{
    super::{
        ExecutorError,
        queue::ClaimedItem,
        receipt::{self, ItemResult},
    },
    research_call, returned,
};
use crate::{
    ai_foundation::operating_direction::{self as direction, Packet},
    ai_foundation::{
        admission, batch_store::InputRef, store::FoundationError, transport::ResponseSchema,
    },
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    pi_adapter::{PiAdapter, PiResponse, safe_result},
    research_text::content_hash,
    topic_map::read_model::{SourceRevision, source_revision_in},
};
use linggan_storage_postgres::Database;
use serde_json::json;
use sqlx::{Connection, Postgres, Transaction};
use uuid::Uuid;

async fn permitted(
    tx: &mut Transaction<'_, Postgres>,
    item: &ClaimedItem,
) -> Result<(), FoundationError> {
    admission::check_queue_configuration(tx, item.task_key, item.task_config_ref, false).await?;
    admission::check_queue_input_scope(tx, item.task_key, item.task_config_ref, &item.input).await
}

async fn frozen_packet(
    tx: &mut Transaction<'_, Postgres>,
    item: &ClaimedItem,
    run_ref: Uuid,
) -> Result<Packet, ExecutorError> {
    let sqlx::types::Json(packet)=sqlx::query_scalar::<_,sqlx::types::Json<Packet>>(
        "SELECT r.frozen_input FROM linggan_operating_direction_run r JOIN linggan_ai_batch b USING(batch_ref) WHERE r.run_ref=$1 AND r.batch_ref=$2 AND b.task_config_ref=$3"
    ).bind(run_ref).bind(item.batch_ref).bind(item.task_config_ref).fetch_one(&mut **tx).await?;
    Ok(packet)
}

struct Qualified {
    packet: Packet,
    source: SourceRevision,
    catalog: Option<i64>,
    as_of: String,
    comment_rows: i64,
}

async fn catalog_revision(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT max(revision)::bigint FROM linggan_operating_direction_revision WHERE domain_ref=$1")
        .bind(domain).fetch_one(&mut **tx).await
}

// A request or result committed later with an older timestamp can replace the
// semantic head at a frozen topic cutoff. Ordinary new signals can only affect
// current coverage. Both ledgers are immutable, so a count detects a backdated append.
async fn comment_rows_at(
    tx: &mut Transaction<'_, Postgres>,
    as_of: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT (SELECT count(*) FROM linggan_comment_research_request WHERE created_at <= $1::timestamptz) +
                              (SELECT count(*) FROM linggan_comment_research_result WHERE created_at <= $1::timestamptz)")
        .bind(as_of).fetch_one(&mut **tx).await
}

impl Qualified {
    async fn current(&self, tx: &mut Transaction<'_, Postgres>) -> Result<bool, ExecutorError> {
        let source = source_revision_in(tx).await?;
        Ok(self.source.same_direction_sources(&source)
            && self.comment_rows == comment_rows_at(tx, &self.as_of).await?
            && self.catalog == catalog_revision(tx, self.packet.domain_ref).await?)
    }
}

async fn qualify(
    db: &Database,
    item: &ClaimedItem,
    run_ref: Uuid,
    renew_lease: bool,
) -> Result<Qualified, ExecutorError> {
    let qualify = async {
        // Keep the shared pool available for heartbeats and lease renewal during long reads.
        let mut connection = db.pool().acquire().await?.detach();
        let mut tx = connection.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let as_of: String = sqlx::query_scalar("SELECT scope_001_now()::text")
            .fetch_one(&mut *tx)
            .await?;
        let comment_rows = comment_rows_at(&mut tx, &as_of).await?;
        let packet = frozen_packet(&mut tx, item, run_ref).await?;
        let source = source_revision_in(&mut tx).await?;
        let catalog = catalog_revision(&mut tx, packet.domain_ref).await?;
        direction::check_source(&mut tx, &packet, item.task_config_ref).await?;
        tx.commit().await?;
        Ok(Qualified {
            packet,
            source,
            catalog,
            as_of,
            comment_rows,
        })
    };
    let renew = async {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            if let Err(e) = item.renew(db).await {
                return e;
            }
        }
    };
    tokio::select! {
        q=qualify=>q,
        error=renew, if renew_lease=>Err(error),
    }
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
) -> Result<Option<research_call::Call>, ExecutorError> {
    let InputRef::OperatingDirection { run_ref } = item.input else {
        return Err(ExecutorError::Invalid);
    };
    let qualified = qualify(db, item, run_ref, true).await?;
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_in(&mut tx).await? {
        return Ok(None);
    }
    permitted(&mut tx, item).await?;
    if !qualified.current(&mut tx).await? {
        // Release the locks and let the ordinary queue requalify the actual frozen packet.
        return Err(FoundationError::AdmissionDenied(vec!["source_recheck_pending".into()]).into());
    }
    let packet = qualified.packet;
    let payload = packet.prompt_input();
    let fingerprint = content_hash(&payload.to_string());
    let call = research_call::prepare_in(
        &mut tx,
        item,
        secrets,
        research_call::Input {
            contract: direction::CONTRACT,
            reference: run_ref,
            fingerprint: &fingerprint,
            payload,
            response_schema: ResponseSchema {
                name: "operating_direction".into(),
                schema: direction::schema(),
            },
            material_class: "note_material",
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Some(call))
}

pub(super) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    let prepared = match prepare(db, item, secrets).await {
        Ok(Some(p)) => p,
        Ok(None) => return item.skip_unattempted(db, "batch_cancelled").await,
        Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(reasons))) => {
            if reasons.iter().any(|r| r.starts_with("direction_source_")) {
                return item.skip_unattempted(db, "ai_source_unavailable").await;
            }
            return item
                .defer(
                    db,
                    reasons.first().map_or("admission_denied", String::as_str),
                )
                .await;
        }
        Err(e) => return super::super::preparation::handle(db, item, e).await,
    };
    let response = super::super::dispatch::call(db, item, adapter, &prepared.request).await;
    let invocation = prepared.invocation;
    if let Some(reply) = response.as_ref() {
        // The immutable run owns the frozen packet. The original invocation suffices to resume.
        returned::capture(db, item, invocation, &invocation, reply).await?;
        return returned::publication_result(
            settle(db, item, invocation, Some(reply), false).await,
        );
    }
    receipt::finalize(db, item, invocation, None, || {
        settle(db, item, invocation, None, false)
    })
    .await
}

pub(super) async fn settle(
    db: &Database,
    item: &ClaimedItem,
    invocation: Uuid,
    response: Option<&PiResponse>,
    terminal_unknown: bool,
) -> Result<(), ExecutorError> {
    let InputRef::OperatingDirection { run_ref } = item.input else {
        return Err(ExecutorError::Invalid);
    };
    // No executor, batch or item row lock is held during the full-domain source read.
    let (mut tx, cancelled, packet) = loop {
        let qualified = if response.is_some_and(|r| r.ok) {
            match qualify(db, item, run_ref, !terminal_unknown).await {
                Ok(q) => Some(q),
                Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(_))) => None,
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        let (mut tx, cancelled) =
            returned::lock_publication(db, item, invocation, response, terminal_unknown).await?;
        if let Some(q) = qualified
            && !cancelled
        {
            if !q.current(&mut tx).await? {
                tx.rollback().await?;
                continue;
            }
            break (tx, cancelled, Some(q.packet));
        }
        break (tx, cancelled, None);
    };
    let allowed = if cancelled || (response.is_some_and(|r| r.ok) && packet.is_none()) {
        false
    } else {
        match permitted(&mut tx, item).await {
            Ok(()) => true,
            Err(FoundationError::AdmissionDenied(_)) => false,
            Err(e) => return Err(e.into()),
        }
    };
    let accepted = response
        .filter(|r| r.ok && allowed)
        .and_then(|r| r.text.as_deref())
        .and_then(|text| direction::accepted(text, packet.as_ref()?));
    sqlx::query("UPDATE linggan_operating_direction_run SET invocation_ref=$2,candidates=$3 WHERE run_ref=$1")
        .bind(run_ref).bind(invocation).bind(accepted.as_ref().map(sqlx::types::Json)).execute(&mut *tx).await?;
    let success = accepted.is_some();
    let failure = research_call::failure(response, allowed, success, "ai_source_unavailable");
    if terminal_unknown {
        returned::reconcile_in(
            &mut tx,
            invocation,
            response.ok_or(ExecutorError::Invalid)?,
            success,
            cancelled,
            failure,
        )
        .await?;
        tx.commit().await?;
        return Ok(());
    }
    let mut result = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    result["executorReceipt"] = json!(item.lease_token);
    receipt::observe_in(&mut tx, invocation, response).await?;
    finish_invocation_in(&mut tx, invocation, response, success, failure, &result).await?;
    let output = json!({"runRef":run_ref,"candidateCount":accepted.as_ref().map(Vec::len)});
    receipt::write_item_in(
        &mut tx,
        item,
        ItemResult {
            success,
            cancelled,
            output: success.then_some(&output),
            failure,
            counts_as_failure: !success && allowed && !receipt::not_dispatched(response),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
