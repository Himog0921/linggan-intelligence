//! Unattended-pipeline readiness: is each stage still producing, not merely "not erroring"?
//!
//! The evaluation only reads existing tables. A signal whose source cannot be read is
//! `unknown`, never `ok`: an unreadable count is not a zero. A change of state is appended
//! to `linggan_automation_readiness_transition`; only the evaluator that wrote a change into
//! `alert` raises the local notification, so two evaluating processes cannot double-alert.
//! Signals describe observed conditions within a stated window; they do not prove why a
//! stage stopped, and an `ok` does not certify the produced material.
mod alert;
mod classify;
mod ledger;
mod observe;
#[cfg(test)]
mod tests;
pub mod thresholds;

use crate::model_worker_drain::ModelWorkerDrain;
use linggan_storage_postgres::Database;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

pub use ledger::{Transition, record_transitions};

/// How often a long-running host re-evaluates. Each source query is separately bounded.
pub const EVALUATION_INTERVAL: Duration = Duration::from_secs(60);
/// Let the host finish its own startup before the first evaluation.
const FIRST_EVALUATION_DELAY: Duration = Duration::from_secs(30);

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
pub async fn evaluate(database: &Database) -> Vec<Signal> {
    observe::all(database).await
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
pub async fn read_report(database: &Database, transition_limit: i64) -> ReadinessReport {
    let evaluated_at = observe::now(database).await.ok();
    let signals = evaluate(database).await;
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

/// Periodic evaluation for a long-running host. Never fails the host: a ledger error is
/// logged (rate-limited) and the next tick tries again. Notifications are fire-and-forget.
pub async fn run(database: Database, drain: ModelWorkerDrain, evaluator: &'static str) {
    let mut stopping = drain.subscribe();
    let mut tick = tokio::time::interval_at(
        tokio::time::Instant::now() + FIRST_EVALUATION_DELAY,
        EVALUATION_INTERVAL,
    );
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut notifier = alert::Notifier::from_environment();
    let mut ledger_failures = alert::LogThrottle::default();
    eprintln!(
        "{}",
        serde_json::json!({
            "event": "automation_readiness_started",
            "evaluator": evaluator,
            "intervalSeconds": EVALUATION_INTERVAL.as_secs(),
            "notification": notifier.mode(),
        })
    );
    while !drain.is_requested() {
        tokio::select! {
            biased;
            _ = stopping.changed() => break,
            _ = tick.tick() => {}
        }
        let signals = evaluate(&database).await;
        match record_transitions(&database, &signals, evaluator).await {
            Ok(transitions) => {
                for transition in transitions {
                    let notified = transition.to_state == SignalState::Alert.code()
                        && notifier.notify(&transition);
                    alert::log_transition(&transition, notified);
                }
            }
            Err(error) => {
                if ledger_failures.due() {
                    eprintln!(
                        "{}",
                        serde_json::json!({
                            "event": "automation_readiness_ledger_unavailable",
                            "evaluator": evaluator,
                            "consecutiveFailures": ledger_failures.count(),
                            "error": ledger::error_code(&error),
                        })
                    );
                }
                continue;
            }
        }
        ledger_failures.reset();
    }
}
