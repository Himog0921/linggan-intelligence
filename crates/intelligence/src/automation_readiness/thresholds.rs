//! Named thresholds. Each value comes from the 2026-11-30 unattended-readiness audit;
//! change them here only, with the reason, so evaluation and documentation stay aligned.
/// Capture supply window. A fixed-mode rule runs at least daily in the current setup.
pub const CAPTURE_WINDOW_HOURS: i32 = 24;
/// Media work claimable without a lease or completion for this long: someone should look.
pub const MEDIA_STALL_WARN_SECONDS: i64 = 2 * 3600;
/// Long enough to cover one ASR item (its lease is 6 h) and still flag a dead worker.
pub const MEDIA_STALL_ALERT_SECONDS: i64 = 6 * 3600;
/// Window for automatic AI items skipped because the input outgrew a fixed limit.
pub const AI_LIMIT_SKIP_WINDOW_HOURS: i32 = 24;
/// Any limit skip is worth seeing; topic research reached ~350 a day before anyone did.
pub const AI_LIMIT_SKIP_WARN: i64 = 1;
pub const AI_LIMIT_SKIP_ALERT: i64 = 20;
/// Failure codes that mean "input too large for the current contract", not a model error.
pub const AI_LIMIT_SKIP_CODES: [&str; 2] = [
    "ai_input_limit_before_dispatch",
    "comment_catalog_too_large",
];
/// Card rebuild debounce is minutes; a 30-minute-old queue entry is already late.
pub const OPPORTUNITY_QUEUE_WARN_SECONDS: i64 = 30 * 60;
/// 207 changes waited 12 h unnoticed on 2026-11-30.
pub const OPPORTUNITY_QUEUE_ALERT_SECONDS: i64 = 2 * 3600;
/// The executor heartbeats every 5 s and loses ownership after 30 s.
pub const EXECUTOR_HEARTBEAT_WARN_SECONDS: i64 = 60;
/// A normal drain-and-restart deploy finishes well within 5 minutes.
pub const EXECUTOR_HEARTBEAT_ALERT_SECONDS: i64 = 5 * 60;
/// New executor instances within one hour that count as a restart storm.
pub const EXECUTOR_RESTART_STORM_PER_HOUR: i64 = 4;
/// The station dispatch interval is at most 30 minutes (quota/risk cooldown answers).
pub const STATION_SILENCE_WARN_SECONDS: i64 = 3600;
pub const STATION_SILENCE_ALERT_SECONDS: i64 = 3 * 3600;
/// Window and threshold for new `ai_dispatch_unknown` outcomes. Any unresolved one warns.
pub const DISPATCH_UNKNOWN_WINDOW_HOURS: i32 = 24;
pub const DISPATCH_UNKNOWN_NEW_ALERT: i64 = 10;
