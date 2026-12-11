//! Standalone one-shot readiness probe independent of `linggan-ai-worker` and `linggan-api`.
//!
//! Intended to be triggered periodically (e.g. launchd StartInterval=300). Even if
//! `linggan-ai-worker` crashes or `linggan-api` hangs at 100% CPU, this probe detects the
//! outage, records state transitions when PostgreSQL is reachable, and delivers alerts via
//! Feishu webhook (when `LINGGAN_ALERT_WEBHOOK_URL` is configured) and macOS notifications.
use linggan_intelligence::automation_readiness::{
    AlertSender, CHANNEL, Delivery, EvaluationContext, FeishuWebhookSender, Notifier,
    OsascriptSender, Signal, SignalState, TITLE, WEBHOOK_CHANNEL, deliver_pending,
    deliver_pending_for_channel, evaluate, record_transitions,
};
use linggan_storage_postgres::Database;
use serde_json::json;
use std::process::ExitCode;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const EVALUATOR: &str = "readiness_probe";
const DEFAULT_LOCAL_PORT: u16 = 3000;
const HEALTH_TIMEOUT: Duration = Duration::from_secs(5);
const DB_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() -> ExitCode {
    let webhook = FeishuWebhookSender::from_environment();
    let api_signal = probe_local_api().await;
    let Ok(url) = std::env::var("LINGGAN_LOCAL_DATABASE_URL") else {
        eprintln!("readiness_probe: LINGGAN_LOCAL_DATABASE_URL is not set");
        return ExitCode::FAILURE;
    };
    let db = match tokio::time::timeout(DB_CONNECT_TIMEOUT, Database::connect(&url)).await {
        Ok(Ok(db)) => db,
        Ok(Err(error)) => {
            notify_db_unreachable(webhook.as_ref(), &error.to_string()).await;
            return ExitCode::FAILURE;
        }
        Err(_) => {
            notify_db_unreachable(webhook.as_ref(), "connect_timeout").await;
            return ExitCode::FAILURE;
        }
    };
    let context = EvaluationContext::from_environment();
    let mut signals = Vec::new();
    for signal in evaluate(&db, &context).await {
        // One-shot probe has no cross-run debounce state; avoid flapping `ok -> unknown -> ok`
        // on a single transient query timeout (`ai_executor` handles debounced Unknown).
        if signal.state == SignalState::Unknown {
            eprintln!(
                "{}",
                json!({
                    "event": "readiness_probe_unknown_skipped",
                    "signal": signal.key,
                    "summary": signal.summary,
                    "evidence": signal.evidence,
                })
            );
        } else {
            signals.push(signal);
        }
    }
    signals.push(api_signal);
    match record_transitions(&db, &signals, EVALUATOR).await {
        Ok(transitions) => {
            for transition in &transitions {
                eprintln!(
                    "{}",
                    json!({
                        "event": "automation_readiness_transition",
                        "evaluator": EVALUATOR,
                        "signal": transition.signal_key,
                        "revision": transition.signal_revision,
                        "from": transition.from_state,
                        "to": transition.to_state,
                        "summary": transition.summary,
                    })
                );
            }
        }
        Err(error) => {
            eprintln!("readiness_probe: failed to record transitions: {error}");
            return ExitCode::FAILURE;
        }
    }
    let mut mac_notifier = Notifier::from_environment();
    match deliver_pending(&db, &mut mac_notifier, &OsascriptSender, EVALUATOR).await {
        Ok(deliveries) => log_deliveries(CHANNEL, &deliveries),
        Err(error) => eprintln!("readiness_probe: macos notification delivery failed: {error}"),
    }
    if let Some(sender) = &webhook {
        let mut webhook_notifier = Notifier::new(true);
        match deliver_pending_for_channel(
            &db,
            WEBHOOK_CHANNEL,
            &mut webhook_notifier,
            sender,
            EVALUATOR,
        )
        .await
        {
            Ok(deliveries) => log_deliveries(WEBHOOK_CHANNEL, &deliveries),
            Err(error) => {
                eprintln!("readiness_probe: webhook notification delivery failed: {error}");
            }
        }
    }
    ExitCode::SUCCESS
}

fn log_deliveries(channel: &str, deliveries: &[Delivery]) {
    for delivery in deliveries {
        eprintln!(
            "{}",
            json!({
                "event": "automation_readiness_notification",
                "evaluator": EVALUATOR,
                "channel": channel,
                "signal": delivery.signal_key,
                "outcome": delivery.outcome,
                "failureReason": delivery.failure_reason,
            })
        );
    }
}

async fn notify_db_unreachable(webhook: Option<&FeishuWebhookSender>, reason: &str) {
    let summary = format!("database_unreachable：独立探针无法连接 PostgreSQL（{reason}）");
    eprintln!("readiness_probe: {summary}");
    if let Some(sender) = webhook
        && let Err(err) = sender.send(TITLE, &summary).await
    {
        eprintln!("readiness_probe: direct webhook alert failed: {err}");
    }
}

async fn probe_local_api() -> Signal {
    let port = std::env::var("LINGGAN_LOCAL_PORT")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(DEFAULT_LOCAL_PORT);
    match tokio::time::timeout(HEALTH_TIMEOUT, check_http_health(port)).await {
        Ok(Ok(())) => Signal {
            key: "api_health",
            stage: "api",
            state: SignalState::Ok,
            summary: format!("本机 API (127.0.0.1:{port}) /health 正常就绪"),
            evidence: json!({ "port": port, "healthy": true }),
            since: None,
        },
        Ok(Err(reason)) => Signal {
            key: "api_health",
            stage: "api",
            state: SignalState::Alert,
            summary: format!("本机 API (127.0.0.1:{port}) /health 异常（{reason}）"),
            evidence: json!({ "port": port, "healthy": false, "reason": reason }),
            since: None,
        },
        Err(_) => Signal {
            key: "api_health",
            stage: "api",
            state: SignalState::Alert,
            summary: format!("本机 API (127.0.0.1:{port}) /health 超过 5 秒无响应"),
            evidence: json!({ "port": port, "healthy": false, "reason": "timeout" }),
            since: None,
        },
    }
}

async fn check_http_health(port: u16) -> Result<(), &'static str> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|_| "connect_failed")?;
    let request =
        format!("GET /health HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|_| "write_failed")?;
    let mut response = Vec::with_capacity(4096);
    stream
        .take(65536)
        .read_to_end(&mut response)
        .await
        .map_err(|_| "read_failed")?;
    parse_health_response(&response)
}

fn parse_health_response(raw: &[u8]) -> Result<(), &'static str> {
    let text = std::str::from_utf8(raw).map_err(|_| "non_utf8_response")?;
    let (head, body) = text.split_once("\r\n\r\n").ok_or("malformed_http")?;
    let status_line = head.lines().next().unwrap_or_default();
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or_default();
    let code = parts.next().unwrap_or_default();
    if !version.starts_with("HTTP/1.") || code != "200" {
        return Err("non_200_status");
    }
    let chunked = head.lines().skip(1).any(|line| {
        let Some((name, value)) = line.split_once(':') else {
            return false;
        };
        name.trim().eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
    });
    let decoded = if chunked {
        decode_chunked(body)?
    } else {
        body.to_owned()
    };
    let parsed: serde_json::Value =
        serde_json::from_str(decoded.trim()).map_err(|_| "invalid_health_json")?;
    let ready = parsed
        .get("readiness")
        .and_then(|r| r.get("state"))
        .and_then(|s| s.as_str())
        == Some("ready");
    if ready { Ok(()) } else { Err("not_ready") }
}

fn decode_chunked(mut rest: &str) -> Result<String, &'static str> {
    let mut out = String::new();
    loop {
        let (size_line, after_size) = rest.split_once("\r\n").ok_or("invalid_chunked_body")?;
        let hex = size_line.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(hex, 16).map_err(|_| "invalid_chunked_body")?;
        if size == 0 {
            return Ok(out);
        }
        let end = size.checked_add(2).ok_or("invalid_chunked_body")?;
        if after_size.len() < end || !after_size.is_char_boundary(size) {
            return Err("invalid_chunked_body");
        }
        out.push_str(&after_size[..size]);
        if !after_size[size..].starts_with("\r\n") {
            return Err("invalid_chunked_body");
        }
        rest = &after_size[end..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_response_parser_requires_200_and_ready_state() {
        let ok = b"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{\"readiness\":{\"state\":\"ready\"}}";
        assert_eq!(parse_health_response(ok), Ok(()));
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1f\r\n{\"readiness\":{\"state\":\"ready\"}}\r\n0\r\n\r\n";
        assert_eq!(parse_health_response(chunked), Ok(()));
        let degraded = b"HTTP/1.1 200 OK\r\n\r\n{\"readiness\":{\"state\":\"degraded\"}}";
        assert_eq!(parse_health_response(degraded), Err("not_ready"));
        let err = b"HTTP/1.1 503 Service Unavailable\r\n\r\n{}";
        assert_eq!(parse_health_response(err), Err("non_200_status"));
        let tricky = b"HTTP/1.1 500 Upstream 200\r\n\r\n{\"readiness\":{\"state\":\"ready\"}}";
        assert_eq!(parse_health_response(tricky), Err("non_200_status"));
    }
}
