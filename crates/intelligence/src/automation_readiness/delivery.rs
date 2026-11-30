//! State-based alert delivery. An alert episode is a signal whose latest transition is into
//! `alert`; it is pending until a `sent` delivery row exists for that transition. Every
//! evaluation retries pending episodes the rate limit admits, so an alert held back by the
//! limit, or one whose send failed, is delivered later, and a restart does not resend.
use super::alert::Notifier;
use linggan_storage_postgres::Database;
use serde::Serialize;
use std::time::Duration;
use tokio::time::Instant;

pub const CHANNEL: &str = "macos_user_notification";
/// A send that has not finished by then is killed and recorded as failed.
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const OSASCRIPT: &str = "/usr/bin/osascript";
pub const TITLE: &str = "灵感情报：自动链路告警";

/// Sends one notification and reports whether it was delivered. The readiness loop awaits it
/// (bounded by `SEND_TIMEOUT`); the loop is its own task, so the host's work never waits.
pub trait AlertSender {
    fn send(
        &self,
        title: &str,
        body: &str,
    ) -> impl std::future::Future<Output = Result<(), &'static str>> + Send;
}

/// macOS user notification through `osascript`. Text travels as `argv`, never as script.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsascriptSender;

pub(super) fn notification_args<'a>(title: &'a str, body: &'a str) -> [&'a str; 8] {
    [
        "-e",
        "on run argv",
        "-e",
        "display notification (item 2 of argv) with title (item 1 of argv)",
        "-e",
        "end run",
        title,
        body,
    ]
}

impl AlertSender for OsascriptSender {
    async fn send(&self, title: &str, body: &str) -> Result<(), &'static str> {
        let mut child = tokio::process::Command::new(OSASCRIPT)
            .args(notification_args(title, body))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "spawn_failed")?;
        match tokio::time::timeout(SEND_TIMEOUT, child.wait()).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            Ok(Ok(_)) => Err("exit_failure"),
            Ok(Err(_)) => Err("wait_failed"),
            Err(_) => Err("timeout"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub transition_ref: i64,
    pub signal_key: String,
    pub outcome: &'static str,
    pub failure_reason: Option<&'static str>,
    pub evaluator: String,
}

/// Attempt every pending alert episode the rate limit admits, and append the outcome.
/// Serialised across evaluators with a try-lock: if another evaluator is delivering now,
/// this call does nothing and the next evaluation looks again.
pub async fn deliver_pending<S: AlertSender>(
    database: &Database,
    notifier: &mut Notifier,
    sender: &S,
    evaluator: &str,
) -> Result<Vec<Delivery>, sqlx::Error> {
    if !notifier.enabled() {
        return Ok(Vec::new());
    }
    let mut tx = database.pool().begin().await?;
    sqlx::query("SET LOCAL statement_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    let locked: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_xact_lock(hashtextextended('linggan_automation_readiness_delivery',0))",
    )
    .fetch_one(&mut *tx)
    .await?;
    if !locked {
        tx.rollback().await?;
        return Ok(Vec::new());
    }
    let pending: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT latest.transition_ref,latest.signal_key,latest.summary FROM ( \
           SELECT DISTINCT ON(signal_key) transition_ref,signal_key,signal_revision,to_state,summary,observed_at \
           FROM linggan_automation_readiness_transition ORDER BY signal_key,signal_revision DESC) latest \
         WHERE latest.to_state='alert' AND NOT EXISTS(SELECT 1 FROM linggan_automation_readiness_notification sent \
           WHERE sent.transition_ref=latest.transition_ref AND sent.outcome='sent') \
         ORDER BY latest.observed_at,latest.transition_ref",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut delivered = Vec::new();
    for (transition_ref, signal_key, summary) in pending {
        if !notifier.admit(&signal_key, Instant::now()) {
            continue;
        }
        let body = format!("{signal_key}：{summary}");
        let result = sender.send(TITLE, &body).await;
        let (outcome, failure_reason) = match result {
            Ok(()) => ("sent", None),
            Err(reason) => ("failed", Some(reason)),
        };
        sqlx::query(
            "INSERT INTO linggan_automation_readiness_notification \
             (transition_ref,channel,outcome,failure_reason,evaluator) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(transition_ref)
        .bind(CHANNEL)
        .bind(outcome)
        .bind(failure_reason)
        .bind(evaluator)
        .execute(&mut *tx)
        .await?;
        delivered.push(Delivery {
            transition_ref,
            signal_key,
            outcome,
            failure_reason,
            evaluator: evaluator.to_owned(),
        });
    }
    tx.commit().await?;
    Ok(delivered)
}
