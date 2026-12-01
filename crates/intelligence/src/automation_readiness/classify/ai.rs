//! AI pipeline signals: limit skips, unresolved dispatches and automatic brakes.
use super::*;

#[derive(Debug, Clone, Default)]
pub struct LimitSkips {
    pub total: i64,
    pub first_at: Option<String>,
    pub by_task: Value,
}

pub fn limit_skips(o: &LimitSkips) -> Signal {
    let evidence = json!({
        "windowHours": AI_LIMIT_SKIP_WINDOW_HOURS, "skipped": o.total, "codes": AI_LIMIT_SKIP_CODES,
        "byTask": o.by_task, "warnAt": AI_LIMIT_SKIP_WARN, "alertAt": AI_LIMIT_SKIP_ALERT,
    });
    let state = if o.total >= AI_LIMIT_SKIP_ALERT {
        SignalState::Alert
    } else if o.total >= AI_LIMIT_SKIP_WARN {
        SignalState::Warn
    } else {
        SignalState::Ok
    };
    let summary = format!(
        "过去 {AI_LIMIT_SKIP_WINDOW_HOURS} 小时因输入超限跳过 {} 条 AI 作业",
        o.total
    );
    signal(
        "ai_input_limit_skips",
        "ai",
        state,
        summary,
        evidence,
        o.first_at.clone(),
    )
}

#[derive(Debug, Clone, Default)]
pub struct DispatchUnknown {
    pub unresolved: i64,
    pub new_in_window: i64,
    pub oldest_at: Option<String>,
    pub by_task: Value,
}

pub fn dispatch_unknown(o: &DispatchUnknown) -> Signal {
    let evidence = json!({
        "unresolved": o.unresolved, "newInWindow": o.new_in_window,
        "windowHours": DISPATCH_UNKNOWN_WINDOW_HOURS, "alertAt": DISPATCH_UNKNOWN_NEW_ALERT,
        "byTask": o.by_task,
    });
    let state = if o.new_in_window >= DISPATCH_UNKNOWN_NEW_ALERT {
        SignalState::Alert
    } else if o.unresolved > 0 {
        SignalState::Warn
    } else {
        SignalState::Ok
    };
    let summary = format!(
        "{} 条 AI 外发状态未知待核对，其中 {} 条在过去 {DISPATCH_UNKNOWN_WINDOW_HOURS} 小时",
        o.unresolved, o.new_in_window
    );
    signal(
        "ai_dispatch_unknown",
        "ai",
        state,
        summary,
        evidence,
        o.oldest_at.clone(),
    )
}

#[derive(Debug, Clone, Default)]
pub struct Brakes {
    pub braked: i64,
    pub earliest_at: Option<String>,
    pub scopes: Value,
}

pub fn brakes(o: &Brakes) -> Signal {
    let evidence = json!({ "braked": o.braked, "scopes": o.scopes });
    let (state, summary) = if o.braked > 0 {
        (
            SignalState::Alert,
            format!("{} 个 AI 开关被自动刹车关闭，需人工确认后恢复", o.braked),
        )
    } else {
        (SignalState::Ok, "没有被自动刹车关闭的 AI 开关".to_owned())
    };
    signal(
        "ai_automatic_brake",
        "ai",
        state,
        summary,
        evidence,
        o.earliest_at.clone(),
    )
}
