//! Unattended-pipeline readiness: is each stage still producing, not merely "not erroring"?
//!
//! The evaluation only reads existing tables. A signal whose source cannot be read is
//! `unknown`, never `ok`: an unreadable count is not a zero. A change of state is appended
//! to `linggan_automation_readiness_transition`. Notification delivery is derived from that
//! ledger and its append-only delivery rows: an alert episode stays pending until one `sent`
//! row exists, so a rate-limited or failed alert is retried and a restart does not resend.
//! Signals describe observed conditions within a stated window; they do not prove why a
//! stage stopped, and an `ok` does not certify the produced material.
mod alert;
mod classify;
mod delivery;
mod host;
mod ledger;
mod observe;
#[cfg(test)]
mod tests;
pub mod thresholds;
mod webhook;

use linggan_storage_postgres::Database;
use serde::Serialize;
use serde_json::Value;

pub use alert::Notifier;
pub use delivery::{
    AlertSender, CHANNEL, Delivery, OsascriptSender, TITLE, deliver_pending,
    deliver_pending_for_channel,
};
pub use host::{EVALUATION_INTERVAL, run};
pub(crate) use ledger::record_transitions_in_period;
pub use ledger::{Transition, record_transitions};
pub use webhook::{FeishuWebhookSender, WEBHOOK_CHANNEL, WEBHOOK_URL_ENV};

/// Process facts the database cannot answer. Read from the evaluating process's environment;
/// the API and the executor share the same runtime `.env`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EvaluationContext {
    /// `LINGGAN_OPPORTUNITY_CARD=enabled`: only then is the card change queue consumed.
    pub opportunity_projection_enabled: bool,
}

impl EvaluationContext {
    pub fn from_environment() -> Self {
        Self {
            opportunity_projection_enabled: std::env::var("LINGGAN_OPPORTUNITY_CARD").as_deref()
                == Ok("enabled"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SignalState {
    Ok,
    Warn,
    Alert,
    /// The source could not be read. Never reported as `ok` or as a zero count.
    Unknown,
}

impl SignalState {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Alert => "alert",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        Some(match code {
            "ok" => Self::Ok,
            "warn" => Self::Warn,
            "alert" => Self::Alert,
            "unknown" => Self::Unknown,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signal {
    pub key: &'static str,
    pub stage: &'static str,
    pub state: SignalState,
    pub summary: String,
    /// Counts and timestamps the state was derived from, including the window used.
    pub evidence: Value,
    /// When the observed condition began (oldest waiting item, last progress, brake time…).
    pub since: Option<String>,
}

impl Signal {
    pub(crate) fn unknown(key: &'static str, stage: &'static str, reason: &str) -> Self {
        Self {
            key,
            stage,
            state: SignalState::Unknown,
            summary: format!("读取失败，状态未知（{reason}）"),
            evidence: serde_json::json!({ "readError": reason }),
            since: None,
        }
    }
}

/// Evaluate every signal once. Read-only; a failing source only makes its own signal unknown.
pub async fn evaluate(database: &Database, context: &EvaluationContext) -> Vec<Signal> {
    observe::all(database, context).await
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadinessReport {
    pub evaluated_at: Option<String>,
    pub signals: Vec<SignalView>,
    /// `available`, or `unavailable` when the transition ledger cannot be read.
    pub ledger: &'static str,
    pub transitions: Vec<Transition>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalView {
    #[serde(flatten)]
    pub signal: Signal,
    /// When the ledger last recorded this signal entering its current state, if it has.
    pub state_since: Option<String>,
}

/// Live evaluation plus recent persisted transitions, for the read-only local endpoint.
/// It evaluates directly so a stopped evaluator host is still visible here.
pub async fn read_report(
    database: &Database,
    context: &EvaluationContext,
    transition_limit: i64,
) -> ReadinessReport {
    let evaluated_at = observe::now(database).await.ok();
    let signals = evaluate(database, context).await;
    let (ledger_state, transitions, current) =
        match ledger::read_recent(database, transition_limit).await {
            Ok((recent, current)) => ("available", recent, current),
            Err(_) => ("unavailable", Vec::new(), Vec::new()),
        };
    let signals = signals
        .into_iter()
        .map(|signal| {
            let state_since = current
                .iter()
                .find(|row| row.signal_key == signal.key && row.to_state == signal.state.code())
                .map(|row| row.observed_at.clone());
            SignalView {
                signal,
                state_since,
            }
        })
        .collect();
    ReadinessReport {
        evaluated_at,
        signals,
        ledger: ledger_state,
        transitions,
    }
}
