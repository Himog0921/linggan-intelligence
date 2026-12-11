//! Remote alert delivery via Feishu (Lark) custom bot webhook.
//!
//! Security boundary: the webhook URL carries an authorization token. It is never logged,
//! never formatted in Debug/Display, never written to PostgreSQL, and never passed in
//! subprocess argv (it travels to `/usr/bin/curl` exclusively over stdin via `--config -`).
use super::delivery::AlertSender;
use std::fmt;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use url::Url;

pub const WEBHOOK_URL_ENV: &str = "LINGGAN_ALERT_WEBHOOK_URL";
pub const WEBHOOK_CHANNEL: &str = "feishu_webhook";

const CURL: &str = "/usr/bin/curl";
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct FeishuWebhookSender {
    endpoint: String,
}

impl fmt::Debug for FeishuWebhookSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FeishuWebhookSender(<redacted>)")
    }
}

impl FeishuWebhookSender {
    pub fn from_environment() -> Option<Self> {
        let raw = std::env::var(WEBHOOK_URL_ENV).ok()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        match Self::parse_https(trimmed) {
            Ok(sender) => Some(sender),
            Err(reason) => {
                eprintln!(
                    "{}",
                    serde_json::json!({
                        "event": "automation_readiness_webhook_invalid",
                        "channel": WEBHOOK_CHANNEL,
                        "reason": reason,
                    })
                );
                None
            }
        }
    }

    pub fn parse_https(raw: &str) -> Result<Self, &'static str> {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.len() > 2048
            || trimmed
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '\\')
        {
            return Err("invalid_characters");
        }
        let parsed = Url::parse(trimmed).map_err(|_| "invalid_url")?;
        if parsed.scheme() != "https" {
            return Err("https_required");
        }
        if parsed.host_str().is_none_or(str::is_empty) {
            return Err("host_required");
        }
        Ok(Self {
            endpoint: parsed.into(),
        })
    }

    #[cfg(test)]
    pub(crate) fn for_loopback_test(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
        }
    }

    pub fn build_payload(title: &str, body: &str) -> String {
        serde_json::json!({
            "msg_type": "text",
            "content": {
                "text": format!("【{title}】\n{body}")
            }
        })
        .to_string()
    }

    fn parse_response(stdout: &[u8]) -> Result<(), &'static str> {
        let text = std::str::from_utf8(stdout).map_err(|_| "invalid_response")?;
        let (body, status_str) = text.rsplit_once('\n').ok_or("invalid_response")?;
        let status = status_str
            .trim()
            .parse::<u16>()
            .map_err(|_| "invalid_status")?;
        if !(200..300).contains(&status) {
            return Err("http_error");
        }
        let parsed: serde_json::Value =
            serde_json::from_str(body.trim()).map_err(|_| "invalid_json")?;
        let ok = parsed.get("code").and_then(|v| v.as_i64()) == Some(0)
            || parsed.get("StatusCode").and_then(|v| v.as_i64()) == Some(0);
        if ok { Ok(()) } else { Err("webhook_rejected") }
    }
}

impl AlertSender for FeishuWebhookSender {
    async fn send(&self, title: &str, body: &str) -> Result<(), &'static str> {
        let payload = Self::build_payload(title, body);
        let mut child = tokio::process::Command::new(CURL)
            .args([
                "--silent",
                "--show-error",
                "--globoff",
                "--max-time",
                "10",
                "--request",
                "POST",
                "--header",
                "Content-Type: application/json",
                "--write-out",
                "\n%{http_code}",
                "--data-raw",
                &payload,
                "--config",
                "-",
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| "spawn_failed")?;
        if let Some(mut stdin) = child.stdin.take() {
            let config = format!("url = \"{}\"\n", self.endpoint);
            stdin
                .write_all(config.as_bytes())
                .await
                .map_err(|_| "stdin_failed")?;
            drop(stdin);
        }
        let output = match tokio::time::timeout(SEND_TIMEOUT, child.wait_with_output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(_)) => return Err("wait_failed"),
            Err(_) => return Err("timeout"),
        };
        if !output.status.success() {
            return Err("curl_failed");
        }
        Self::parse_response(&output.stdout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn mock_server(status: &'static str, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).await;
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        format!("http://{addr}/hook")
    }

    #[test]
    fn parse_https_validates_and_debug_redacts_secret() {
        let sender =
            FeishuWebhookSender::parse_https("https://open.feishu.cn/open-apis/bot/v2/hook/secret")
                .unwrap();
        assert_eq!(format!("{sender:?}"), "FeishuWebhookSender(<redacted>)");
        assert!(!format!("{sender:?}").contains("secret"));
        assert_eq!(
            FeishuWebhookSender::parse_https("http://open.feishu.cn/hook").unwrap_err(),
            "https_required"
        );
        assert_eq!(
            FeishuWebhookSender::parse_https("https://open.feishu.cn/hook\"bad").unwrap_err(),
            "invalid_characters"
        );
    }

    #[tokio::test]
    async fn webhook_sender_accepts_feishu_zero_code_and_rejects_errors() {
        let ok_url = mock_server("200 OK", r#"{"code":0,"msg":"success"}"#).await;
        assert_eq!(
            FeishuWebhookSender::for_loopback_test(ok_url)
                .send("灵感情报", "测试内容")
                .await,
            Ok(())
        );
        let rejected_url = mock_server("200 OK", r#"{"code":19021,"msg":"sign mismatch"}"#).await;
        assert_eq!(
            FeishuWebhookSender::for_loopback_test(rejected_url)
                .send("灵感情报", "测试内容")
                .await,
            Err("webhook_rejected")
        );
        let err_url = mock_server("500 Internal Server Error", r#"{"code":500}"#).await;
        assert_eq!(
            FeishuWebhookSender::for_loopback_test(err_url)
                .send("灵感情报", "测试内容")
                .await,
            Err("http_error")
        );
    }
}
