//! S04 internal reconciliation. No HTTP exposure. A trace describes the source
//! ledger, never a charge to the member who happens to consume the work.
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Default)]
struct Coverage {
    attempts: u64,
    cached_pairs: u64,
    paired_input: i128,
    cached: i128,
    quoted: u64,
    quote_pico_usd: i128,
}

impl Coverage {
    fn observe(&mut self, input: Option<i64>, cached: Option<i64>, quote: Option<i128>) {
        self.attempts += 1;
        if let (Some(total), Some(hit)) = (input, cached) {
            self.paired_input += i128::from(total);
            self.cached += i128::from(hit);
            self.cached_pairs += 1;
        }
        if let Some(estimate) = quote {
            self.quoted += 1;
            self.quote_pico_usd += estimate;
        }
    }
    fn totals(&self) -> Value {
        json!({
            "attempts":self.attempts,
            "cacheKnown":self.cached_pairs,
            "cacheUnknown":self.attempts-self.cached_pairs,
            "pairedInput":(self.cached_pairs>0).then(|| self.paired_input.to_string()),
            "cachedInput":(self.cached_pairs>0).then(|| self.cached.to_string()),
            "cacheReadFraction":(self.paired_input>0).then(|| self.cached as f64/self.paired_input as f64),
            "quoteKnown":self.quoted,
            "quoteUnknown":self.attempts-self.quoted,
            "knownQuotePicoUsdSubtotal":(self.quoted>0).then(||self.quote_pico_usd.to_string()),
            "quotePicoUsdTotal":(self.quoted>0 && self.quoted==self.attempts).then(||self.quote_pico_usd.to_string()),
            "settledAmount":Value::Null,
        })
    }
}

/// Read one explicitly delimited producer-domain window. Isolated transports
/// use their own database. No mode flag can relabel a simulation as a payment.
pub async fn receipts(db: &Database, domain: Uuid, from: &str, until: &str) -> sqlx::Result<Value> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    if !sqlx::query_scalar::<_, bool>("SELECT $1::timestamptz<$2::timestamptz")
        .bind(from)
        .bind(until)
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(sqlx::Error::InvalidArgument(
            "invalid receipt interval".into(),
        ));
    }
    let rows = sqlx::query(include_str!("accounting.sql"))
        .bind(from)
        .bind(until)
        .bind(domain)
        .fetch_all(&mut *tx)
        .await?;
    let mut totals = Coverage::default();
    let mut tasks = BTreeMap::<String, Coverage>::new();
    let mut calls = Vec::with_capacity(rows.len());
    for r in rows {
        let task: String = r.try_get("task_key")?;
        let input: Option<i64> = r.try_get("input_tokens")?;
        let cached: Option<i64> = r.try_get("cached_input_tokens")?;
        let quote: Option<String> = r.try_get("quote_pico_usd")?;
        let pico = quote
            .as_deref()
            .map(str::parse::<i128>)
            .transpose()
            .map_err(|_| sqlx::Error::Protocol("invalid quote".into()))?;
        totals.observe(input, cached, pico);
        tasks
            .entry(task.clone())
            .or_default()
            .observe(input, cached, pico);
        calls.push(json!({
            "invocation":r.try_get::<Uuid,_>("invocation_ref")?,
            "task":task,
            "batch":r.try_get::<Uuid,_>("batch_ref")?,
            "item":r.try_get::<Uuid,_>("item_ref")?,
            "supplier":r.try_get::<Uuid,_>("producer")?,
            "work":r.try_get::<Uuid,_>("work_ref")?,
            "budgetDomain":r.try_get::<Option<Uuid>,_>("budget_domain_ref")?,
            "taskConfig":r.try_get::<Option<Uuid>,_>("task_config_ref")?,
            "modelConfig":r.try_get::<Option<Uuid>,_>("config_ref")?,
            "model":r.try_get::<Option<Uuid>,_>("model_ref")?,
            "connectionVersion":r.try_get::<Option<Uuid>,_>("connection_version_ref")?,
            "requestHash":r.try_get::<String,_>("request_hash")?,
            "packetDigest":r.try_get::<Option<String>,_>("packet_digest")?,
            "method":r.try_get::<Option<String>,_>("method")?,
            "skill":r.try_get::<Option<String>,_>("skill")?,
            "sourceConfigSkill":r.try_get::<Option<String>,_>("source_config_skill")?,
            "approval":r.try_get::<Option<Uuid>,_>("approval_ref")?,
            "price":r.try_get::<Option<Uuid>,_>("price_ref")?,
            "priceVersion":r.try_get::<Option<String>,_>("price_version")?,
            "priceSource":r.try_get::<Option<String>,_>("price_source")?,
            "heldPicoUsd":r.try_get::<Option<String>,_>("reserved_pico_usd")?,
            "startedAt":r.try_get::<String,_>("created_text")?,
            "finishedAt":r.try_get::<Option<String>,_>("finished_text")?,
            "state":r.try_get::<String,_>("state")?,
            "failure":r.try_get::<Option<String>,_>("failure_code")?,
            "dispatch":r.try_get::<String,_>("dispatch_state")?,
            "usage":r.try_get::<Option<String>,_>("usage_state")?,
            "reconciled":r.try_get::<bool,_>("reconciled")?,
            "input":input, "cachedRead":cached,
            "cacheWrite":r.try_get::<Option<i64>,_>("cached_write_tokens")?,
            "output":r.try_get::<Option<i64>,_>("output_tokens")?,
            "reasoningSubset":r.try_get::<Option<i64>,_>("reasoning_tokens")?,
            "reservedOrCharged":r.try_get::<Option<i64>,_>("charged_tokens")?,
            "localRecovery":r.try_get::<Option<bool>,_>("offline_recovery")?,
            "attemptRound":r.try_get::<i32,_>("round_no")?,
            "published":r.try_get::<Option<bool>,_>("published")?,
            "usedByRevisions":r.try_get::<i64,_>("consuming_revisions")?,
            "quotePicoUsd":quote
        }));
    }
    tx.commit().await?;
    Ok(
        json!({"domain":domain,"from":from,"until":until,"totals":totals.totals(),
        "byTask":tasks.into_iter().map(|(task,c)| (task,c.totals())).collect::<BTreeMap<_,_>>(),
        "calls":calls}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_cache_late_receipts_and_quotes() {
        let mut c = Coverage::default();
        assert!(c.totals()["cacheReadFraction"].is_null());
        c.observe(Some(1000), Some(0), Some(2));
        c.observe(Some(3000), Some(2400), Some(5));
        c.observe(Some(2000), None, None);
        let before = c.totals();
        assert_eq!(before["cacheReadFraction"], 0.6);
        assert_eq!(before["cacheUnknown"], 1);
        assert_eq!(before["knownQuotePicoUsdSubtotal"], "7");
        assert!(before["quotePicoUsdTotal"].is_null());
        let mut late = Coverage::default();
        late.observe(Some(1000), Some(0), Some(2));
        late.observe(Some(3000), Some(2400), Some(5));
        late.observe(Some(2000), Some(600), Some(3));
        assert_eq!(late.totals()["cacheReadFraction"], 0.5);
        assert_eq!(late.totals()["attempts"], 3);
        assert_eq!(late.totals()["quotePicoUsdTotal"], "10");
        assert!(late.totals()["settledAmount"].is_null());
    }
}
