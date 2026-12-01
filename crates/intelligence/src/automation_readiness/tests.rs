use super::alert::{
    LogThrottle, NOTIFY_MAX_PER_HOUR, NOTIFY_SIGNAL_COOLDOWN, Notifier, enabled_by, transition_log,
};
use super::classify::{self, thresholds::*};
use super::delivery::notification_args;
use super::host::{UNKNOWN_DEBOUNCE_EVALUATIONS, UnknownDebounce};
use super::{Signal, SignalState};
use serde_json::json;
use std::time::Duration;
use tokio::time::Instant;

#[test]
fn capture_supply_separates_silence_with_rules_from_silence_without_them() {
    let ok = classify::capture(&classify::Capture {
        accepted: 3,
        schedulable_rules: 1,
        ..Default::default()
    });
    assert_eq!(ok.state, SignalState::Ok);
    let alert = classify::capture(&classify::Capture {
        accepted: 0,
        schedulable_rules: 1,
        ..Default::default()
    });
    assert_eq!(alert.state, SignalState::Alert);
    assert_eq!(alert.evidence["windowHours"], CAPTURE_WINDOW_HOURS);
    let warn = classify::capture(&classify::Capture::default());
    assert_eq!(warn.state, SignalState::Warn);
}

#[test]
fn media_stall_uses_age_thresholds_and_live_leases() {
    let base = classify::Media {
        claimable: 5,
        ..Default::default()
    };
    let at = |age| {
        classify::media(&classify::Media {
            stall_age_seconds: Some(age),
            ..base.clone()
        })
        .state
    };
    assert_eq!(at(MEDIA_STALL_WARN_SECONDS - 1), SignalState::Ok);
    assert_eq!(at(MEDIA_STALL_WARN_SECONDS), SignalState::Warn);
    assert_eq!(at(MEDIA_STALL_ALERT_SECONDS), SignalState::Alert);
    let leased = classify::Media {
        active_leases: 1,
        stall_age_seconds: Some(MEDIA_STALL_ALERT_SECONDS * 4),
        ..base.clone()
    };
    assert_eq!(classify::media(&leased).state, SignalState::Ok);
    assert_eq!(
        classify::media(&classify::Media::default()).state,
        SignalState::Ok
    );
    // Claimable work without a computable age is not silently healthy.
    assert_eq!(classify::media(&base).state, SignalState::Unknown);
}

#[test]
fn limit_skips_warn_on_any_and_alert_at_threshold() {
    let at = |total| {
        classify::limit_skips(&classify::LimitSkips {
            total,
            by_task: json!([]),
            ..Default::default()
        })
        .state
    };
    assert_eq!(at(0), SignalState::Ok);
    assert_eq!(at(AI_LIMIT_SKIP_WARN), SignalState::Warn);
    assert_eq!(at(AI_LIMIT_SKIP_ALERT), SignalState::Alert);
}

#[test]
fn opportunity_queue_age_drives_the_state() {
    let at = |queued, age| {
        classify::opportunity_queue(&classify::OpportunityQueue {
            queued,
            oldest_age_seconds: age,
            oldest_queued_at: None,
            projection_enabled: true,
        })
        .state
    };
    assert_eq!(at(0, None), SignalState::Ok);
    assert_eq!(
        at(207, Some(OPPORTUNITY_QUEUE_WARN_SECONDS - 1)),
        SignalState::Ok
    );
    assert_eq!(
        at(207, Some(OPPORTUNITY_QUEUE_WARN_SECONDS)),
        SignalState::Warn
    );
    assert_eq!(at(207, Some(12 * 3600)), SignalState::Alert);
    assert_eq!(at(1, None), SignalState::Unknown);
}

#[test]
fn a_disabled_projection_is_a_warning_never_an_alert() {
    let signal = classify::opportunity_queue(&classify::OpportunityQueue {
        queued: 207,
        oldest_age_seconds: Some(12 * 3600),
        oldest_queued_at: None,
        projection_enabled: false,
    });
    assert_eq!(signal.state, SignalState::Warn);
    assert_eq!(signal.evidence["projection"], "not_enabled");
    assert_eq!(signal.evidence["queued"], 207);
}

#[test]
fn a_single_unknown_reading_is_held_back() {
    let unknown = || Signal::unknown("media_processing", "media", "pool_timeout");
    let ok = || classify::media(&classify::Media::default());
    let mut debounce = UnknownDebounce::default();
    assert_eq!(debounce.filter(vec![ok()]).len(), 1);
    for _ in 1..UNKNOWN_DEBOUNCE_EVALUATIONS {
        assert!(debounce.filter(vec![unknown()]).is_empty());
    }
    assert_eq!(
        debounce.filter(vec![unknown()])[0].state,
        SignalState::Unknown
    );
    // A known reading resets the count.
    assert_eq!(debounce.filter(vec![ok()]).len(), 1);
    assert!(debounce.filter(vec![unknown()]).is_empty());
}

fn live_executor() -> classify::Executor {
    classify::Executor {
        instance_state: Some("running".into()),
        heartbeat_age_seconds: Some(3),
        global_enabled: Some(true),
        executor_enabled: Some(true),
        ..Default::default()
    }
}

#[test]
fn executor_signal_covers_absence_staleness_storms_and_switches() {
    assert_eq!(classify::executor(&live_executor()).state, SignalState::Ok);
    assert_eq!(
        classify::executor(&classify::Executor::default()).state,
        SignalState::Alert
    );
    let stale = |age| {
        classify::executor(&classify::Executor {
            heartbeat_age_seconds: Some(age),
            ..live_executor()
        })
        .state
    };
    assert_eq!(
        stale(EXECUTOR_HEARTBEAT_WARN_SECONDS + 1),
        SignalState::Warn
    );
    assert_eq!(stale(EXECUTOR_HEARTBEAT_ALERT_SECONDS), SignalState::Alert);
    let drained = classify::Executor {
        instance_state: Some("drained".into()),
        heartbeat_age_seconds: Some(10),
        ..live_executor()
    };
    assert_eq!(classify::executor(&drained).state, SignalState::Warn);
    let storm = classify::Executor {
        started_last_hour: EXECUTOR_RESTART_STORM_PER_HOUR,
        ..live_executor()
    };
    assert_eq!(classify::executor(&storm).state, SignalState::Alert);
    let lost = classify::Executor {
        lost_last_day: 1,
        ..live_executor()
    };
    assert_eq!(classify::executor(&lost).state, SignalState::Warn);
    let off = classify::Executor {
        executor_enabled: Some(false),
        ..live_executor()
    };
    assert_eq!(classify::executor(&off).state, SignalState::Warn);
    // An unread switch is not "on".
    let unread = classify::Executor {
        global_enabled: None,
        ..live_executor()
    };
    assert_eq!(classify::executor(&unread).state, SignalState::Warn);
}

#[test]
fn stations_alert_when_nobody_accepts_or_answers() {
    let base = classify::Stations {
        active: 2,
        accepting: 2,
        schedulable_rules: 1,
        last_answer_age_seconds: Some(60),
        ..Default::default()
    };
    assert_eq!(classify::stations(&base).state, SignalState::Ok);
    let silent = |age| {
        classify::stations(&classify::Stations {
            last_answer_age_seconds: Some(age),
            ..base.clone()
        })
        .state
    };
    assert_eq!(silent(STATION_SILENCE_WARN_SECONDS), SignalState::Warn);
    assert_eq!(silent(STATION_SILENCE_ALERT_SECONDS), SignalState::Alert);
    let never = classify::Stations {
        last_answer_age_seconds: None,
        ..base.clone()
    };
    assert_eq!(classify::stations(&never).state, SignalState::Alert);
    let closed = classify::Stations {
        accepting: 0,
        ..base.clone()
    };
    assert_eq!(classify::stations(&closed).state, SignalState::Alert);
    let closed_idle = classify::Stations {
        accepting: 0,
        schedulable_rules: 0,
        ..base
    };
    assert_eq!(classify::stations(&closed_idle).state, SignalState::Warn);
}

#[test]
fn dispatch_unknown_and_brakes() {
    let at = |unresolved, new| {
        classify::dispatch_unknown(&classify::DispatchUnknown {
            unresolved,
            new_in_window: new,
            oldest_at: None,
            by_task: json!([]),
        })
        .state
    };
    assert_eq!(at(0, 0), SignalState::Ok);
    assert_eq!(at(87, 0), SignalState::Warn);
    assert_eq!(at(87, DISPATCH_UNKNOWN_NEW_ALERT), SignalState::Alert);
    let braked = classify::brakes(&classify::Brakes {
        braked: 1,
        earliest_at: Some("t".into()),
        scopes: json!([]),
    });
    assert_eq!(
        (braked.state, braked.since.as_deref()),
        (SignalState::Alert, Some("t"))
    );
    assert_eq!(
        classify::brakes(&classify::Brakes::default()).state,
        SignalState::Ok
    );
}

#[test]
fn an_unreadable_source_is_unknown_not_zero() {
    let signal = Signal::unknown("capture_supply", "collection", "table_missing");
    assert_eq!(signal.state, SignalState::Unknown);
    assert_eq!(signal.evidence, json!({"readError": "table_missing"}));
    assert_eq!(serde_json::to_value(&signal).unwrap()["state"], "unknown");
    for state in [
        SignalState::Ok,
        SignalState::Warn,
        SignalState::Alert,
        SignalState::Unknown,
    ] {
        assert_eq!(SignalState::parse(state.code()), Some(state));
    }
    assert_eq!(SignalState::parse("zero"), None);
}

#[test]
fn notification_is_off_unless_macos_and_not_disabled() {
    assert!(enabled_by(None, true));
    assert!(enabled_by(Some("on"), true));
    for off in ["off", "0", "false", "Disabled", " OFF "] {
        assert!(!enabled_by(Some(off), true), "{off}");
    }
    assert!(!enabled_by(None, false));
}

#[test]
fn notifications_are_rate_limited_per_signal_and_per_hour() {
    let start = Instant::now();
    let mut notifier = Notifier::new(true);
    assert!(notifier.admit("a", start));
    assert!(!notifier.admit("a", start + Duration::from_secs(60)));
    assert!(notifier.admit("a", start + NOTIFY_SIGNAL_COOLDOWN));
    let mut burst = Notifier::new(true);
    let admitted = (0..20)
        .filter(|i| burst.admit(&format!("s{i}"), start))
        .count();
    assert_eq!(admitted, NOTIFY_MAX_PER_HOUR);
    assert!(burst.admit("late", start + Duration::from_secs(3600)));
    assert!(!Notifier::new(false).admit("a", start));
}

#[test]
fn notification_text_travels_as_arguments_not_script() {
    let body = "x\" & do shell script \"echo pwned";
    let args = notification_args("title", body);
    assert_eq!(args[6..], ["title", body]);
    assert!(args[..6].iter().all(|arg| !arg.contains("pwned")));
}

#[test]
fn transition_log_is_one_structured_line() {
    let transition = super::Transition {
        signal_key: "ai_executor".into(),
        signal_revision: 2,
        from_state: Some("ok".into()),
        to_state: "alert".into(),
        summary: "s".into(),
        evidence: json!({"n": 1}),
        evaluator: "ai_executor".into(),
        observed_at: "2026-11-30T00:00:00+00:00".into(),
    };
    let line = transition_log(&transition).to_string();
    assert!(!line.contains('\n'));
    let value: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        (
            value["event"].as_str(),
            value["to"].as_str(),
            value["signal"].as_str()
        ),
        (
            Some("automation_readiness_transition"),
            Some("alert"),
            Some("ai_executor")
        )
    );
}

#[test]
fn repeated_failures_are_logged_first_then_periodically() {
    let start = Instant::now();
    let mut throttle = LogThrottle::default();
    assert!(throttle.due_at(start));
    assert!(!throttle.due_at(start + Duration::from_secs(60)));
    assert!(throttle.due_at(start + Duration::from_secs(15 * 60)));
    assert_eq!(throttle.count(), 3);
    throttle.reset();
    assert!(throttle.due_at(start + Duration::from_secs(15 * 60 + 1)));
}
