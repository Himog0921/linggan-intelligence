//! Pure classification from observed counts to a signal state. No database access here.
use super::{Signal, SignalState};
use serde_json::{Value, json};

pub use super::thresholds;
use thresholds::*;

mod ai;
pub use ai::*;

fn signal(
    key: &'static str,
    stage: &'static str,
    state: SignalState,
    summary: String,
    evidence: Value,
    since: Option<String>,
) -> Signal {
    Signal {
        key,
        stage,
        state,
        summary,
        evidence,
        since,
    }
}

fn hours(seconds: i64) -> String {
    format!("{:.1}", seconds as f64 / 3600.0)
}

fn by_age(age: i64, warn: i64, alert: i64) -> SignalState {
    if age >= alert {
        SignalState::Alert
    } else if age >= warn {
        SignalState::Warn
    } else {
        SignalState::Ok
    }
}

#[derive(Debug, Clone, Default)]
pub struct Capture {
    pub accepted: i64,
    pub last_accepted_at: Option<String>,
    pub schedulable_rules: i64,
    pub accepting_stations: i64,
}

pub fn capture(o: &Capture) -> Signal {
    let evidence = json!({
        "windowHours": CAPTURE_WINDOW_HOURS, "acceptedPackages": o.accepted,
        "lastAcceptedAt": o.last_accepted_at, "schedulableRules": o.schedulable_rules,
        "acceptingStations": o.accepting_stations,
    });
    let (state, summary) = if o.accepted > 0 {
        (
            SignalState::Ok,
            format!(
                "过去 {CAPTURE_WINDOW_HOURS} 小时入库 {} 个采集包",
                o.accepted
            ),
        )
    } else if o.schedulable_rules > 0 {
        (
            SignalState::Alert,
            format!(
                "过去 {CAPTURE_WINDOW_HOURS} 小时没有入库采集包，但有 {} 条规则应在自动运行",
                o.schedulable_rules
            ),
        )
    } else {
        (
            SignalState::Warn,
            format!("过去 {CAPTURE_WINDOW_HOURS} 小时没有入库采集包；当前没有可自动调度的规则"),
        )
    };
    signal(
        "capture_supply",
        "collection",
        state,
        summary,
        evidence,
        o.last_accepted_at.clone(),
    )
}

#[derive(Debug, Clone, Default)]
pub struct Media {
    pub claimable: i64,
    pub active_leases: i64,
    pub outdated_waiting: i64,
    /// Seconds since the later of the last worker progress and the oldest claimable due time.
    pub stall_age_seconds: Option<i64>,
    pub stall_since: Option<String>,
    pub last_progress_at: Option<String>,
}

pub fn media(o: &Media) -> Signal {
    let evidence = json!({
        "claimable": o.claimable, "activeLeases": o.active_leases,
        "outdatedVersionWaiting": o.outdated_waiting, "lastProgressAt": o.last_progress_at,
        "stallSeconds": o.stall_age_seconds,
        "warnSeconds": MEDIA_STALL_WARN_SECONDS, "alertSeconds": MEDIA_STALL_ALERT_SECONDS,
    });
    let (state, summary) = match (o.claimable, o.active_leases, o.stall_age_seconds) {
        (0, _, _) => (SignalState::Ok, "没有可认领的当前版本媒体作业".to_owned()),
        (_, leases, _) if leases > 0 => (
            SignalState::Ok,
            format!("{} 条可认领，{leases} 条正在处理", o.claimable),
        ),
        (_, _, None) => return Signal::unknown("media_processing", "media", "stall_age_missing"),
        (claimable, _, Some(age)) => {
            let state = by_age(age, MEDIA_STALL_WARN_SECONDS, MEDIA_STALL_ALERT_SECONDS);
            (
                state,
                format!(
                    "{claimable} 条当前版本媒体作业可认领，{} 小时无认领或完成",
                    hours(age)
                ),
            )
        }
    };
    signal(
        "media_processing",
        "media",
        state,
        summary,
        evidence,
        o.stall_since.clone(),
    )
}

#[derive(Debug, Clone, Default)]
pub struct OpportunityQueue {
    pub queued: i64,
    pub oldest_age_seconds: Option<i64>,
    pub oldest_queued_at: Option<String>,
    /// Whether this process's environment enables the projection that consumes the queue.
    pub projection_enabled: bool,
}

pub fn opportunity_queue(o: &OpportunityQueue) -> Signal {
    let evidence = json!({
        "queued": o.queued, "oldestQueuedAt": o.oldest_queued_at, "oldestAgeSeconds": o.oldest_age_seconds,
        "projection": if o.projection_enabled { "enabled" } else { "not_enabled" },
        "warnSeconds": OPPORTUNITY_QUEUE_WARN_SECONDS, "alertSeconds": OPPORTUNITY_QUEUE_ALERT_SECONDS,
    });
    let (state, summary) = match o.oldest_age_seconds {
        // The queue fills by trigger either way; without the projection nobody consumes it,
        // which is a configuration fact, not a stall.
        _ if !o.projection_enabled => (
            SignalState::Warn,
            format!(
                "机会卡投影未开启（LINGGAN_OPPORTUNITY_CARD），{} 个待投影领域不会被刷新",
                o.queued
            ),
        ),
        _ if o.queued == 0 => (SignalState::Ok, "机会卡快照无待投影领域".to_owned()),
        None => {
            return Signal::unknown("opportunity_card_queue", "opportunity", "queue_age_missing");
        }
        Some(age) => (
            by_age(
                age,
                OPPORTUNITY_QUEUE_WARN_SECONDS,
                OPPORTUNITY_QUEUE_ALERT_SECONDS,
            ),
            format!(
                "{} 个领域的机会卡快照待投影，最早已等 {} 小时",
                o.queued,
                hours(age)
            ),
        ),
    };
    signal(
        "opportunity_card_queue",
        "opportunity",
        state,
        summary,
        evidence,
        o.oldest_queued_at.clone(),
    )
}

#[derive(Debug, Clone, Default)]
pub struct Executor {
    pub instance_state: Option<String>,
    pub heartbeat_age_seconds: Option<i64>,
    pub heartbeat_at: Option<String>,
    pub started_last_hour: i64,
    pub lost_last_day: i64,
    pub global_enabled: Option<bool>,
    pub executor_enabled: Option<bool>,
}

pub fn executor(o: &Executor) -> Signal {
    let evidence = json!({
        "instanceState": o.instance_state, "heartbeatAt": o.heartbeat_at,
        "heartbeatAgeSeconds": o.heartbeat_age_seconds, "startedLastHour": o.started_last_hour,
        "lostLastDay": o.lost_last_day, "globalEnabled": o.global_enabled,
        "executorEnabled": o.executor_enabled,
    });
    let live = o.instance_state.as_deref() == Some("running")
        && o.heartbeat_age_seconds
            .is_some_and(|age| age <= EXECUTOR_HEARTBEAT_WARN_SECONDS);
    let (state, summary) = if o.instance_state.is_none() {
        (SignalState::Alert, "没有登记过 AI 执行器实例".to_owned())
    } else if !live {
        let age = o.heartbeat_age_seconds.unwrap_or(i64::MAX);
        let state = if age >= EXECUTOR_HEARTBEAT_ALERT_SECONDS {
            SignalState::Alert
        } else {
            SignalState::Warn
        };
        (
            state,
            format!(
                "AI 执行器不在运行（{}），最后心跳 {}",
                o.instance_state.as_deref().unwrap_or("?"),
                o.heartbeat_at.as_deref().unwrap_or("未知")
            ),
        )
    } else if o.started_last_hour >= EXECUTOR_RESTART_STORM_PER_HOUR {
        (
            SignalState::Alert,
            format!("AI 执行器 1 小时内启动 {} 次", o.started_last_hour),
        )
    } else if o.lost_last_day > 0 {
        (
            SignalState::Warn,
            format!(
                "AI 执行器 24 小时内有 {} 个实例未排空就被接管",
                o.lost_last_day
            ),
        )
    } else if o.global_enabled != Some(true) || o.executor_enabled != Some(true) {
        (
            SignalState::Warn,
            "AI 执行器在运行，但全局或执行器开关未开启".to_owned(),
        )
    } else {
        (SignalState::Ok, "AI 执行器在运行并按时心跳".to_owned())
    };
    signal(
        "ai_executor",
        "executor",
        state,
        summary,
        evidence,
        o.heartbeat_at.clone(),
    )
}

#[derive(Debug, Clone, Default)]
pub struct Stations {
    pub active: i64,
    pub accepting: i64,
    pub last_answer_age_seconds: Option<i64>,
    pub last_answer_at: Option<String>,
    pub last_answer_code: Option<String>,
    pub schedulable_rules: i64,
}

pub fn stations(o: &Stations) -> Signal {
    let evidence = json!({
        "activeStations": o.active, "acceptingStations": o.accepting,
        "lastDispatchAnswerAt": o.last_answer_at, "lastDispatchAnswerCode": o.last_answer_code,
        "schedulableRules": o.schedulable_rules,
        "warnSeconds": STATION_SILENCE_WARN_SECONDS, "alertSeconds": STATION_SILENCE_ALERT_SECONDS,
    });
    let (state, summary) = if o.accepting == 0 {
        let state = if o.schedulable_rules > 0 {
            SignalState::Alert
        } else {
            SignalState::Warn
        };
        (state, format!("{} 个在用工位中没有开启接单的", o.active))
    } else {
        match o.last_answer_age_seconds {
            None => (
                SignalState::Alert,
                "开启接单的工位从未收到派发回答".to_owned(),
            ),
            Some(age) => (
                by_age(
                    age,
                    STATION_SILENCE_WARN_SECONDS,
                    STATION_SILENCE_ALERT_SECONDS,
                ),
                format!(
                    "{} 个工位接单，最近一次派发回答在 {} 小时前",
                    o.accepting,
                    hours(age)
                ),
            ),
        }
    };
    signal(
        "execution_stations",
        "collection",
        state,
        summary,
        evidence,
        o.last_answer_at.clone(),
    )
}
