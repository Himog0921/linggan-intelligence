//! State-based alert delivery. An alert episode is a signal whose latest transition is into
//! `alert`; it is pending until a `sent` delivery row exists for that transition. Every
//! evaluation retries pending episodes the rate limit admits, so an alert held back by the
//! limit, or one whose send failed, is delivered later, and a restart does not resend.
//!
//! Delivery is **at-least-once**. Each notification is sent and then recorded in its own
//! autocommit statement, so a later failure never rolls back an earlier `sent` row. A crash,
//! abort or failed write between showing a notification and recording it leaves the episode
//! pending, and it is shown again on a later evaluation. It is never silently dropped.
//!
//! One deliverer at a time: a session-level advisory try-lock on a connection that is closed
//! (not returned to the pool) when delivery ends, so the lock is released even on abort.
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
    pub channel: &'static str,
    pub outcome: &'static str,
    pub failure_reason: Option<&'static str>,
    pub evaluator: String,
}

const PENDING_FOR_CHANNEL: &str = "SELECT latest.transition_ref,latest.signal_key,latest.summary FROM ( \
       SELECT DISTINCT ON(signal_key) transition_ref,signal_key,signal_revision,to_state,summary,observed_at \
       FROM linggan_automation_readiness_transition ORDER BY signal_key,signal_revision DESC) latest \
     WHERE latest.to_state='alert' AND NOT EXISTS(SELECT 1 FROM linggan_automation_readiness_notification sent \
       WHERE sent.transition_ref=latest.transition_ref AND sent.channel=$1 AND sent.outcome='sent') \
     ORDER BY latest.observed_at,latest.transition_ref";
const LOCK_KEY: &str = "hashtextextended('linggan_automation_readiness_delivery',0)";

/// Attempt every pending alert episode on the local macOS channel.
pub async fn deliver_pending<S: AlertSender>(
    database: &Database,
    notifier: &mut Notifier,
    sender: &S,
    evaluator: &str,
) -> Result<Vec<Delivery>, sqlx::Error> {
    deliver_pending_for_channel(database, CHANNEL, notifier, sender, evaluator).await
}

/// Attempt every pending alert episode for one delivery channel, recording each outcome as
/// soon as it is known. If another evaluator is delivering now, this call does nothing and the
/// next evaluation looks again.
pub async fn deliver_pending_for_channel<S: AlertSender>(
    database: &Database,
    channel: &'static str,
    notifier: &mut Notifier,
    sender: &S,
    evaluator: &str,
) -> Result<Vec<Delivery>, sqlx::Error> {
    if !notifier.enabled() {
        return Ok(Vec::new());
    }
    // Cheap check first; the delivery connection is only opened when something is pending.
    let pending: Vec<(i64, String, String)> = sqlx::query_as(PENDING_FOR_CHANNEL)
        .bind(channel)
        .fetch_all(database.pool())
        .await?;
    if pending.is_empty() {
        return Ok(Vec::new());
    }
    let mut connection = database.pool().acquire().await?;
    // Closing the session releases the advisory lock on every exit path, including abort.
    connection.close_on_drop();
    sqlx::query("SET statement_timeout='5s'")
        .execute(&mut *connection)
        .await?;
    let locked: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT pg_try_advisory_lock({LOCK_KEY})"
    )))
    .fetch_one(&mut *connection)
    .await?;
    if !locked {
        return Ok(Vec::new());
    }
    // Re-read under the lock: another deliverer may have just recorded some of them.
    let pending: Vec<(i64, String, String)> = sqlx::query_as(PENDING_FOR_CHANNEL)
        .bind(channel)
        .fetch_all(&mut *connection)
        .await?;
    let mut delivered = Vec::new();
    for (transition_ref, signal_key, summary) in pending {
        if !notifier.admit(&signal_key, Instant::now()) {
            continue;
        }
        let body = format!("{signal_key}：{summary}");
        let (outcome, failure_reason) = match sender.send(TITLE, &body).await {
            Ok(()) => ("sent", None),
            Err(reason) => ("failed", Some(reason)),
        };
        // Autocommit: this row is durable before the next notification is attempted.
        sqlx::query(
            "INSERT INTO linggan_automation_readiness_notification \
             (transition_ref,channel,outcome,failure_reason,evaluator) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(transition_ref)
        .bind(channel)
        .bind(outcome)
        .bind(failure_reason)
        .bind(evaluator)
        .execute(&mut *connection)
        .await?;
        delivered.push(Delivery {
            transition_ref,
            signal_key,
            channel,
            outcome,
            failure_reason,
            evaluator: evaluator.to_owned(),
        });
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT pg_advisory_unlock({LOCK_KEY})"
    )))
    .execute(&mut *connection)
    .await?;
    Ok(delivered)
}
