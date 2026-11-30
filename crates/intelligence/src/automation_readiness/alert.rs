//! Local alert channel: one structured JSON log line per transition, and a macOS user
//! notification for a transition into `alert`. The notification is rate-limited, spawned
//! without awaiting the host loop, and a no-op off macOS or when disabled by environment.
use super::ledger::Transition;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::time::Instant;

/// `off`, `0`, `false` or `disabled` turns the notification off; the JSON log stays.
pub const NOTIFY_ENV: &str = "LINGGAN_READINESS_NOTIFY";
/// One signal notifies at most once per this interval, even if it flaps.
pub const NOTIFY_SIGNAL_COOLDOWN: Duration = Duration::from_secs(30 * 60);
/// No more than this many notifications in any rolling hour across all signals.
pub const NOTIFY_MAX_PER_HOUR: usize = 6;
/// The helper is killed if it has not finished by then; the loop never waits for it.
const NOTIFY_PROCESS_TIMEOUT: Duration = Duration::from_secs(10);
const OSASCRIPT: &str = "/usr/bin/osascript";
const TITLE: &str = "灵感情报：自动链路告警";

pub(super) fn enabled_by(value: Option<&str>, macos: bool) -> bool {
    macos
        && !value.is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "off" | "0" | "false" | "disabled"
            )
        })
}

#[derive(Debug)]
pub(super) struct Notifier {
    enabled: bool,
    last_by_signal: HashMap<String, Instant>,
    recent: VecDeque<Instant>,
}

impl Notifier {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            last_by_signal: HashMap::new(),
            recent: VecDeque::new(),
        }
    }

    pub(super) fn from_environment() -> Self {
        let value = std::env::var(NOTIFY_ENV).ok();
        Self::new(enabled_by(value.as_deref(), cfg!(target_os = "macos")))
    }

    pub(super) fn mode(&self) -> &'static str {
        if self.enabled { "macos" } else { "off" }
    }

    /// Rate limit only; records the notification as sent when admitted.
    pub(super) fn admit(&mut self, signal_key: &str, now: Instant) -> bool {
        if !self.enabled {
            return false;
        }
        while self
            .recent
            .front()
            .is_some_and(|sent| now.duration_since(*sent) >= Duration::from_secs(3600))
        {
            self.recent.pop_front();
        }
        if self.recent.len() >= NOTIFY_MAX_PER_HOUR {
            return false;
        }
        if self
            .last_by_signal
            .get(signal_key)
            .is_some_and(|sent| now.duration_since(*sent) < NOTIFY_SIGNAL_COOLDOWN)
        {
            return false;
        }
        self.last_by_signal.insert(signal_key.to_owned(), now);
        self.recent.push_back(now);
        true
    }

    /// Returns whether a notification process was started.
    pub(super) fn notify(&mut self, transition: &Transition) -> bool {
        if !self.admit(&transition.signal_key, Instant::now()) {
            return false;
        }
        let body = format!("{}：{}", transition.signal_key, transition.summary);
        spawn_notification(TITLE, &body)
    }
}

/// Arguments go through `argv`, never into AppleScript source, so no text can be injected.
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

fn spawn_notification(title: &str, body: &str) -> bool {
    let spawned = tokio::process::Command::new(OSASCRIPT)
        .args(notification_args(title, body))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn();
    match spawned {
        Ok(mut child) => {
            tokio::spawn(async move {
                let _ = tokio::time::timeout(NOTIFY_PROCESS_TIMEOUT, child.wait()).await;
            });
            true
        }
        Err(error) => {
            eprintln!(
                "{}",
                serde_json::json!({"event": "automation_readiness_notify_failed", "error": error.kind().to_string()})
            );
            false
        }
    }
}

pub(super) fn transition_log(transition: &Transition, notified: bool) -> serde_json::Value {
    serde_json::json!({
        "event": "automation_readiness_transition",
        "signal": transition.signal_key,
        "revision": transition.signal_revision,
        "from": transition.from_state,
        "to": transition.to_state,
        "summary": transition.summary,
        "evidence": transition.evidence,
        "evaluator": transition.evaluator,
        "observedAt": transition.observed_at,
        "notified": notified,
    })
}

pub(super) fn log_transition(transition: &Transition, notified: bool) {
    eprintln!("{}", transition_log(transition, notified));
}

/// Logs the first failure of a streak, then at most once per interval.
#[derive(Debug, Default)]
pub(super) struct LogThrottle {
    count: u64,
    last: Option<Instant>,
}

const LOG_INTERVAL: Duration = Duration::from_secs(15 * 60);

impl LogThrottle {
    pub(super) fn due(&mut self) -> bool {
        self.due_at(Instant::now())
    }

    pub(super) fn due_at(&mut self, now: Instant) -> bool {
        self.count += 1;
        if self
            .last
            .is_none_or(|last| now.duration_since(last) >= LOG_INTERVAL)
        {
            self.last = Some(now);
            return true;
        }
        false
    }

    pub(super) fn count(&self) -> u64 {
        self.count
    }

    pub(super) fn reset(&mut self) {
        self.count = 0;
        self.last = None;
    }
}
