//! Append-only state changes. Evaluators serialise on one transaction-scoped advisory lock,
//! read each signal's latest state, and append only a real change with the next revision.
use super::{Signal, SignalState};
use linggan_storage_postgres::Database;
use serde::Serialize;
use serde_json::Value;
use sqlx::{Postgres, Transaction};

/// Evidence rows stay small; the table CHECK enforces the same bound.
const EVIDENCE_LIMIT_BYTES: usize = 16 * 1024;
const SUMMARY_LIMIT_CHARS: usize = 500;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transition {
    pub signal_key: String,
    pub signal_revision: i64,
    pub from_state: Option<String>,
    pub to_state: String,
    pub summary: String,
    pub evidence: Value,
    pub evaluator: String,
    pub observed_at: String,
}

pub(super) fn error_code(error: &sqlx::Error) -> String {
    super::observe::error_reason(error)
}

fn bounded_evidence(evidence: &Value) -> Value {
    match serde_json::to_vec(evidence) {
        Ok(bytes) if bytes.len() <= EVIDENCE_LIMIT_BYTES && evidence.is_object() => {
            evidence.clone()
        }
        _ => serde_json::json!({ "truncated": true }),
    }
}

fn bounded_summary(summary: &str) -> String {
    let trimmed = summary.trim();
    let text = if trimmed.is_empty() {
        "（无摘要）"
    } else {
        trimmed
    };
    text.chars().take(SUMMARY_LIMIT_CHARS).collect()
}

/// Append a transition for every signal whose state differs from its latest recorded state.
/// Returns only the rows this call wrote, so exactly one evaluator reacts to each change.
pub async fn record_transitions(
    database: &Database,
    signals: &[Signal],
    evaluator: &str,
) -> Result<Vec<Transition>, sqlx::Error> {
    let mut tx = database.pool().begin().await?;
    let written = record_transitions_in_period(&mut tx, signals, evaluator, None).await?;
    tx.commit().await?;
    Ok(written)
}

/// An alert can start a new episode when its period changes, even if its state repeats.
/// The caller supplies the evidence field carrying the period for each signal in this call.
pub(crate) async fn record_transitions_in_period(
    tx: &mut Transaction<'_, Postgres>,
    signals: &[Signal],
    evaluator: &str,
    period_field: Option<&str>,
) -> Result<Vec<Transition>, sqlx::Error> {
    sqlx::query("SET LOCAL statement_timeout='5s'")
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('linggan_automation_readiness_ledger',0))",
    )
    .execute(&mut **tx)
    .await?;
    let latest: Vec<(String, i64, String, Option<Value>)> = sqlx::query_as(
        "SELECT DISTINCT ON(signal_key) signal_key,signal_revision,to_state,evidence->($1::text) \
         FROM linggan_automation_readiness_transition ORDER BY signal_key,signal_revision DESC",
    )
    .bind(period_field)
    .fetch_all(&mut **tx)
    .await?;
    let mut written = Vec::new();
    for signal in signals {
        let previous = latest.iter().find(|(key, _, _, _)| key == signal.key);
        let period = period_field.and_then(|field| signal.evidence.get(field));
        let mut revision = previous.map_or(1, |(_, revision, _, _)| revision + 1);
        let mut from_state = previous.map(|(_, _, state, _)| state.as_str());
        if let Some((_, _, state, old_period)) = previous
            && state == signal.state.code()
        {
            if state != SignalState::Alert.code() || old_period.as_ref() == period {
                continue;
            }
            // The ledger requires real state changes. Reset the prior period before
            // starting a new alert episode, within the same transaction.
            let reset = Signal {
                state: SignalState::Unknown,
                summary: "上一告警周期已结束，开始重新评估".into(),
                ..signal.clone()
            };
            written.push(append_transition(tx, &reset, evaluator, revision, from_state).await?);
            revision += 1;
            from_state = Some(SignalState::Unknown.code());
        }
        written.push(append_transition(tx, signal, evaluator, revision, from_state).await?);
    }
    Ok(written)
}

async fn append_transition(
    tx: &mut Transaction<'_, Postgres>,
    signal: &Signal,
    evaluator: &str,
    revision: i64,
    from_state: Option<&str>,
) -> Result<Transition, sqlx::Error> {
    let summary = bounded_summary(&signal.summary);
    let evidence = bounded_evidence(&signal.evidence);
    let observed_at: String = sqlx::query_scalar(
        "INSERT INTO linggan_automation_readiness_transition \
         (signal_key,signal_revision,from_state,to_state,summary,evidence,evaluator) \
         VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING to_jsonb(observed_at)#>>'{}'",
    )
    .bind(signal.key)
    .bind(revision)
    .bind(from_state)
    .bind(signal.state.code())
    .bind(&summary)
    .bind(&evidence)
    .bind(evaluator)
    .fetch_one(&mut **tx)
    .await?;
    Ok(Transition {
        signal_key: signal.key.to_owned(),
        signal_revision: revision,
        from_state: from_state.map(str::to_owned),
        to_state: signal.state.code().to_owned(),
        summary,
        evidence,
        evaluator: evaluator.to_owned(),
        observed_at,
    })
}

type Row = (
    String,
    i64,
    Option<String>,
    String,
    String,
    Value,
    String,
    String,
);

fn transition(row: Row) -> Result<Transition, sqlx::Error> {
    let (
        signal_key,
        signal_revision,
        from_state,
        to_state,
        summary,
        evidence,
        evaluator,
        observed_at,
    ) = row;
    // Stored JSON is runtime-checked like any other database input.
    let valid = SignalState::parse(&to_state).is_some()
        && from_state
            .as_deref()
            .is_none_or(|state| SignalState::parse(state).is_some())
        && evidence.is_object();
    if !valid {
        return Err(sqlx::Error::Decode(
            "automation readiness transition is malformed".into(),
        ));
    }
    Ok(Transition {
        signal_key,
        signal_revision,
        from_state,
        to_state,
        summary,
        evidence,
        evaluator,
        observed_at,
    })
}

const COLUMNS: &str = "signal_key,signal_revision,from_state,to_state,summary,evidence,evaluator,to_jsonb(observed_at)#>>'{}'";

/// Recent transitions (newest first) and each signal's latest transition.
pub(super) async fn read_recent(
    database: &Database,
    limit: i64,
) -> Result<(Vec<Transition>, Vec<Transition>), sqlx::Error> {
    let recent: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM linggan_automation_readiness_transition \
         ORDER BY observed_at DESC,transition_ref DESC LIMIT $1"
    )))
    .bind(limit.clamp(1, 200))
    .fetch_all(database.pool())
    .await?;
    let current: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT ON(signal_key) {COLUMNS} FROM linggan_automation_readiness_transition \
         ORDER BY signal_key,signal_revision DESC"
    )))
    .fetch_all(database.pool())
    .await?;
    Ok((
        recent
            .into_iter()
            .map(transition)
            .collect::<Result<_, _>>()?,
        current
            .into_iter()
            .map(transition)
            .collect::<Result<_, _>>()?,
    ))
}
