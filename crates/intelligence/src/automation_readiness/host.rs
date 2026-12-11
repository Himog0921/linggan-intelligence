//! Periodic evaluation inside a long-running host process.
use super::{
    EvaluationContext, FeishuWebhookSender, Signal, SignalState, WEBHOOK_CHANNEL, alert, delivery,
    evaluate, ledger, record_transitions,
};
use crate::model_worker_drain::ModelWorkerDrain;
use linggan_storage_postgres::Database;
use std::collections::HashMap;
use std::time::Duration;

/// How often a long-running host re-evaluates. Each source query is separately bounded.
pub const EVALUATION_INTERVAL: Duration = Duration::from_secs(60);
/// Let the host finish its own startup before the first evaluation.
const FIRST_EVALUATION_DELAY: Duration = Duration::from_secs(30);
/// A signal must read as unknown this many evaluations in a row before `unknown` is
/// recorded, so one slow query or busy pool does not write ok→unknown→ok noise.
pub const UNKNOWN_DEBOUNCE_EVALUATIONS: u32 = 2;

/// Holds back a signal's first unknown readings; known readings pass and reset the count.
#[derive(Debug, Default)]
pub(super) struct UnknownDebounce {
    consecutive: HashMap<&'static str, u32>,
}

impl UnknownDebounce {
    pub(super) fn filter(&mut self, signals: Vec<Signal>) -> Vec<Signal> {
        signals
            .into_iter()
            .filter(|signal| {
                let count = self.consecutive.entry(signal.key).or_default();
                if signal.state == SignalState::Unknown {
                    *count = count.saturating_add(1);
                    *count >= UNKNOWN_DEBOUNCE_EVALUATIONS
                } else {
                    *count = 0;
                    true
                }
            })
            .collect()
    }
}

/// Never fails the host. The `database` should be a dedicated pool (see
/// `Database::dedicated`), so evaluation never competes with the host's own connections.
/// A ledger error is logged (rate-limited) and the next tick tries again.
pub async fn run(database: Database, drain: ModelWorkerDrain, evaluator: &'static str) {
    let mut stopping = drain.subscribe();
    let mut tick = tokio::time::interval_at(
        tokio::time::Instant::now() + FIRST_EVALUATION_DELAY,
        EVALUATION_INTERVAL,
    );
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let context = EvaluationContext::from_environment();
    let mut notifier = alert::Notifier::from_environment();
    let sender = delivery::OsascriptSender;
    let webhook = FeishuWebhookSender::from_environment();
    let mut webhook_notifier = alert::Notifier::new(webhook.is_some());
    let mut debounce = UnknownDebounce::default();
    let mut ledger_failures = alert::LogThrottle::default();
    let mut channel = alert::ChannelHealth::default();
    let mut webhook_channel = alert::ChannelHealth::default();
    eprintln!(
        "{}",
        serde_json::json!({
            "event": "automation_readiness_started",
            "evaluator": evaluator,
            "intervalSeconds": EVALUATION_INTERVAL.as_secs(),
            "notification": notifier.mode(),
            "webhookConfigured": webhook.is_some(),
            "opportunityProjectionEnabled": context.opportunity_projection_enabled,
        })
    );
    while !drain.is_requested() {
        tokio::select! {
            biased;
            _ = stopping.changed() => break,
            _ = tick.tick() => {}
        }
        let signals = debounce.filter(evaluate(&database, &context).await);
        let outcome = async {
            for transition in record_transitions(&database, &signals, evaluator).await? {
                alert::log_transition(&transition);
            }
            for delivered in
                delivery::deliver_pending(&database, &mut notifier, &sender, evaluator).await?
            {
                record_channel_delivery(&mut channel, &delivered);
            }
            if let Some(webhook) = &webhook {
                for delivered in delivery::deliver_pending_for_channel(
                    &database,
                    WEBHOOK_CHANNEL,
                    &mut webhook_notifier,
                    webhook,
                    evaluator,
                )
                .await?
                {
                    record_channel_delivery(&mut webhook_channel, &delivered);
                }
            }
            Ok::<(), sqlx::Error>(())
        }
        .await;
        match outcome {
            Ok(()) => ledger_failures.reset(),
            Err(error) => ledger_failed(&mut ledger_failures, evaluator, &error),
        }
    }
}

fn record_channel_delivery(channel: &mut alert::ChannelHealth, delivered: &delivery::Delivery) {
    let failing = channel.observe_at(delivered.outcome, tokio::time::Instant::now());
    alert::log_delivery(delivered, channel.consecutive());
    if let Some(consecutive) = failing {
        eprintln!(
            "{}",
            serde_json::json!({
                "event": "automation_readiness_notification_channel_failing",
                "channel": delivered.channel,
                "evaluator": delivered.evaluator,
                "consecutiveFailures": consecutive,
                "lastFailureReason": delivered.failure_reason,
            })
        );
    }
}

fn ledger_failed(throttle: &mut alert::LogThrottle, evaluator: &str, error: &sqlx::Error) {
    if throttle.due() {
        eprintln!(
            "{}",
            serde_json::json!({
                "event": "automation_readiness_ledger_unavailable",
                "evaluator": evaluator,
                "consecutiveFailures": throttle.count(),
                "error": ledger::error_code(error),
            })
        );
    }
}
