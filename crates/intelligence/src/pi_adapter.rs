//! One fixed child process, one bounded request; credentials are stdin-only and never Debug.
use crate::model_settings::ModelError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const PI_PROTOCOL: &str = "linggan.pi.v1/0.85.1";
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PiImage {
    pub mime_type: String,
    pub data: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PiRequest {
    pub version: &'static str,
    pub operation: String,
    pub api: String,
    pub base_url: String,
    pub local_endpoint: bool,
    pub api_key: String,
    pub model_id: String,
    pub timeout_ms: u64,
    pub max_output_tokens: i32,
    pub system: String,
    pub prompt: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PiImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution: Option<crate::ai_foundation::transport::PiExecution>,
}
#[derive(Debug, Default, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PiUsage {
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub cost_usd: Option<f64>,
    pub cached_input_tokens: Option<i64>,
    pub cached_write_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
}
impl PiUsage {
    pub(crate) fn ledger_usage(
        &self,
    ) -> Result<crate::ai_foundation::usage::TokenUsage, ModelError> {
        let token = |v: Option<i64>| -> Result<Option<u64>, ModelError> {
            v.map(|n| u64::try_from(n).map_err(|_| ModelError::InvalidOutput))
                .transpose()
        };
        let usage = crate::ai_foundation::usage::TokenUsage {
            input: token(self.input_tokens)?,
            output: token(self.output_tokens)?,
            cached_read: token(self.cached_input_tokens)?,
            cached_write: token(self.cached_write_tokens)?,
            reasoning: token(self.reasoning_tokens)?,
        };
        usage.validate().map_err(|_| ModelError::InvalidOutput)?;
        Ok(usage)
    }
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PiResponse {
    pub version: String,
    pub ok: bool,
    pub text: Option<String>,
    pub failure_code: Option<String>,
    pub model_ids: Option<Vec<String>>,
    pub model_list_origin: Option<String>,
    pub usage: PiUsage,
    pub elapsed_ms: Option<i64>,
    #[serde(default)]
    pub diagnostic: Option<PiDiagnostic>,
}
/// Only transport metadata crosses the child boundary; upstream error prose never does.
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PiDiagnostic {
    pub schema_version: u8,
    pub stage: String,
    #[serde(default)]
    pub request_sent: Option<bool>,
    pub http_status: Option<u16>,
    pub response_started: Option<bool>,
    pub terminal_received: Option<bool>,
    pub received_bytes: Option<u64>,
    pub limit_kind: Option<String>,
    pub finish_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_returned_model: Option<String>,
    pub elapsed_ms: u64,
    pub usage_known: bool,
    pub sdk_error_type: Option<String>,
    pub retry_class: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<PiConnectionDiagnostic>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PiConnectionDiagnostic {
    pub started_at_unix_ms: u64,
    pub fetch_started_ms: u64,
    pub socket_write_started_ms: Option<u64>,
    pub request_body_sent_ms: Option<u64>,
    pub response_headers_ms: Option<u64>,
    pub first_body_byte_ms: Option<u64>,
    pub body_completed_ms: Option<u64>,
    pub terminal_frame_ms: Option<u64>,
    pub failure_ms: Option<u64>,
    pub socket_family: Option<String>,
    pub error_code: Option<String>,
    pub elapsed_ms: u64,
}

impl PiConnectionDiagnostic {
    fn valid(&self) -> bool {
        let milestones = [
            self.socket_write_started_ms,
            self.request_body_sent_ms,
            self.response_headers_ms,
            self.first_body_byte_ms,
            self.body_completed_ms,
            self.terminal_frame_ms,
            self.failure_ms,
        ];
        self.started_at_unix_ms <= 253_402_300_799_999
            && self.elapsed_ms <= 86_400_000
            && self.fetch_started_ms <= self.elapsed_ms
            && milestones
                .into_iter()
                .flatten()
                .all(|time| (self.fetch_started_ms..=self.elapsed_ms).contains(&time))
            && self.socket_family.as_deref().is_none_or(|family| {
                self.socket_write_started_ms.is_some() && matches!(family, "IPv4" | "IPv6")
            })
            && self.error_code.as_deref().is_none_or(|code| {
                self.failure_ms.is_some()
                    && matches!(
                        code,
                        "EAI_AGAIN"
                            | "ENOTFOUND"
                            | "ECONNREFUSED"
                            | "ECONNRESET"
                            | "EHOSTUNREACH"
                            | "ENETUNREACH"
                            | "EPIPE"
                            | "EPROTO"
                            | "ETIMEDOUT"
                            | "CERT_HAS_EXPIRED"
                            | "DEPTH_ZERO_SELF_SIGNED_CERT"
                            | "ERR_TLS_CERT_ALTNAME_INVALID"
                            | "SELF_SIGNED_CERT_IN_CHAIN"
                            | "UNABLE_TO_VERIFY_LEAF_SIGNATURE"
                            | "UND_ERR_ABORTED"
                            | "UND_ERR_BODY_TIMEOUT"
                            | "UND_ERR_CONNECT_TIMEOUT"
                            | "UND_ERR_HEADERS_TIMEOUT"
                            | "UND_ERR_SOCKET"
                    )
            })
    }
}
impl PiDiagnostic {
    pub fn valid(&self) -> bool {
        self.schema_version == 1
            && self.request_sent.is_none_or(|sent| {
                if sent {
                    self.stage != "request_not_started"
                } else {
                    matches!(
                        self.stage.as_str(),
                        "request_not_started" | "rejected" | "failed" | "timed_out"
                    ) && self.http_status.is_none()
                        && self.response_started != Some(true)
                        && self.terminal_received != Some(true)
                        && self.received_bytes.is_none_or(|n| n == 0)
                        && !self.usage_known
                }
            })
            && matches!(
                self.stage.as_str(),
                "request_not_started"
                    | "request_sent"
                    | "response_started"
                    | "streaming"
                    | "terminal"
                    | "failed"
                    | "timed_out"
                    | "rejected"
            )
            && self.http_status.is_none_or(|v| (100..=599).contains(&v))
            && self.received_bytes.is_none_or(|v| v <= 100_000_000)
            && self.limit_kind.as_deref().is_none_or(|v| {
                matches!(
                    v,
                    "sse_stream_262144"
                        | "sse_stream_token_budget"
                        | "final_text_65536"
                        | "final_text_bytes"
                        | "response_bytes"
                        | "output_tokens"
                )
            })
            && self
                .provider_returned_model
                .as_deref()
                .is_none_or(|v| !v.is_empty() && v.len() <= 160 && !v.chars().any(char::is_control))
            && self.elapsed_ms <= 86_400_000
            && self.finish_reason.as_deref().is_none_or(|v| {
                matches!(
                    v,
                    "stop" | "length" | "content_filter" | "tool_calls" | "cancelled" | "unknown"
                )
            })
            && self.sdk_error_type.as_deref().is_none_or(|v| {
                matches!(
                    v,
                    "timeout"
                        | "abort"
                        | "network"
                        | "http"
                        | "stream_interrupted"
                        | "invalid_response"
                        | "sdk"
                )
            })
            && matches!(
                self.retry_class.as_str(),
                "never" | "after_cooldown" | "manual_review" | "unknown"
            )
            && self
                .connection
                .as_ref()
                .is_none_or(|connection| self.request_sent == Some(true) && connection.valid())
    }
    pub fn process_timeout(elapsed_ms: u64) -> Self {
        Self {
            schema_version: 1,
            stage: "timed_out".into(),
            request_sent: None,
            http_status: None,
            response_started: None,
            terminal_received: None,
            received_bytes: None,
            limit_kind: None,
            finish_reason: None,
            provider_returned_model: None,
            elapsed_ms,
            usage_known: false,
            sdk_error_type: Some("timeout".into()),
            retry_class: "manual_review".into(),
            connection: None,
        }
    }
}
#[derive(Clone)]
pub struct PiAdapter {
    node: PathBuf,
    script: PathBuf,
}

impl PiAdapter {
    pub(crate) fn node_path(&self) -> &std::path::Path {
        &self.node
    }
    pub fn configured() -> Self {
        Self {
            node: std::env::var_os("LINGGAN_PI_NODE")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                        .join(".nvm/versions/node/v24.13.0/bin/node")
                }),
            script: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../apps/pi-adapter/src/adapter.mjs"),
        }
    }

    /// Isolated PostgreSQL proofs use a checked-in local process instead of a provider. This
    /// keeps worker settlement tests on the production adapter boundary without loading a model
    /// or changing the configured runtime.
    #[doc(hidden)]
    pub fn configured_with_test_command(node: PathBuf, script: PathBuf) -> Self {
        let mut adapter = Self::configured();
        adapter.node = node;
        adapter.script = script;
        adapter
    }

    /// Compatibility constructor for legacy retirement proofs passing both semantic and retired
    /// embedding lane paths; only the semantic adapter lane remains active.
    #[doc(hidden)]
    pub fn configured_with_test_runtimes(
        node: PathBuf,
        script: PathBuf,
        _wemm_python: PathBuf,
        _wemm_script: PathBuf,
    ) -> Self {
        Self::configured_with_test_command(node, script)
    }

    pub async fn call(&self, request: &PiRequest) -> Result<PiResponse, ModelError> {
        self.call_with_submitted(request, None, false).await
    }

    /// Signal only when the adapter has started the provider transport, never from input handoff.
    pub(crate) async fn call_with_submitted(
        &self,
        request: &PiRequest,
        submitted: Option<tokio::sync::oneshot::Sender<()>>,
        capture_connection: bool,
    ) -> Result<PiResponse, ModelError> {
        let input = request.wire_bytes()?;
        let limits = &linggan_contracts::ai_limits::AI_LIMITS;
        let mut command = tokio::process::Command::new(&self.node);
        command
            .arg(&self.script)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        if capture_connection {
            command.env("LINGGAN_CONNECTION_DIAGNOSTICS", "1");
        }
        if submitted.is_some() {
            command
                .env("LINGGAN_DISPATCH_SIGNAL", "1")
                .stderr(Stdio::piped());
        } else {
            command.stderr(Stdio::null());
        }
        let mut child = command
            .spawn()
            .map_err(|_| ModelError::AdapterUnavailable)?;
        if let (Some(mut stderr), Some(sent)) = (child.stderr.take(), submitted) {
            tokio::spawn(async move {
                const MARKER: &[u8] = b"LGI_DISPATCH_STARTED\n";
                let mut pending = Some(sent);
                let mut tail = Vec::new();
                let mut bytes = [0u8; 256];
                while let Ok(count) = stderr.read(&mut bytes).await {
                    if count == 0 {
                        break;
                    }
                    tail.extend_from_slice(&bytes[..count]);
                    if tail.windows(MARKER.len()).any(|window| window == MARKER) {
                        if let Some(sender) = pending.take() {
                            let _ = sender.send(());
                        }
                    }
                    if tail.len() > MARKER.len() {
                        tail.drain(..tail.len() - MARKER.len());
                    }
                }
            });
        }
        let mut stdin = child.stdin.take().ok_or(ModelError::AdapterUnavailable)?;
        let stdout = child.stdout.take().ok_or(ModelError::AdapterUnavailable)?;
        let deadline = Duration::from_millis(
            request.timeout_ms + limits.adapter_deadline_allowance_seconds * 1000,
        );
        let outcome = tokio::time::timeout(deadline, async {
            stdin
                .write_all(&input)
                .await
                .map_err(|_| ModelError::AdapterUnavailable)?;
            stdin
                .shutdown()
                .await
                .map_err(|_| ModelError::AdapterUnavailable)?;
            drop(stdin);
            let mut bytes = Vec::new();
            stdout
                .take(limits.max_response_bytes + 1)
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| ModelError::AdapterUnavailable)?;
            if bytes.len() as u64 > limits.max_response_bytes {
                return Err(ModelError::InvalidOutput);
            }
            let status = child
                .wait()
                .await
                .map_err(|_| ModelError::AdapterUnavailable)?;
            if !status.success() {
                return Err(ModelError::AdapterUnavailable);
            }
            let response: PiResponse =
                serde_json::from_slice(&bytes).map_err(|_| ModelError::InvalidOutput)?;
            response.usage.ledger_usage()?;
            if response.version != PI_PROTOCOL
                || response.diagnostic.as_ref().is_some_and(|d| {
                    !d.valid()
                        || (!capture_connection && d.connection.is_some())
                        || d.usage_known
                            != (response.usage.input_tokens.is_some()
                                && response.usage.output_tokens.is_some())
                })
                || response
                    .usage
                    .input_tokens
                    .is_some_and(|v| !(0..=100_000_000).contains(&v))
                || response
                    .usage
                    .output_tokens
                    .is_some_and(|v| !(0..=100_000_000).contains(&v))
                || response.usage.cost_usd.is_some()
            {
                return Err(ModelError::InvalidOutput);
            }
            Ok(response)
        })
        .await;
        match outcome {
            Ok(result) => result,
            Err(_) => {
                let _ = child.kill().await;
                Err(ModelError::Timeout)
            }
        }
    }
}

pub fn safe_result(response: &PiResponse) -> Value {
    serde_json::json!({"ok":response.ok,"failureCode":response.failure_code,"usage":response.usage,"elapsedMs":response.elapsed_ms,"modelIds":response.model_ids,"modelListOrigin":response.model_list_origin,"diagnostic":response.diagnostic,"textShape":safe_text_shape(response.text.as_deref())})
}

/// A model response can be diagnosed without retaining its text, prompt, or hidden reasoning.
/// The categories describe only the outer transport shape; the worker remains the authority for
/// the semantic contract and never upgrades a failed response on the basis of this receipt.
fn safe_text_shape(text: Option<&str>) -> Value {
    let Some(text) = text else {
        return serde_json::json!({"presence":"absent"});
    };
    let trimmed = text.trim().trim_start_matches('\u{feff}');
    let shape = if trimmed.is_empty() {
        "empty"
    } else if serde_json::from_str::<Value>(trimmed).is_ok() {
        "direct_json"
    } else if complete_json_fence(trimmed).is_some() {
        "json_fence"
    } else {
        "non_json"
    };
    let size_bucket = match text.len() {
        0..=256 => "0_256",
        257..=1024 => "257_1024",
        1025..=4096 => "1025_4096",
        4097..=16384 => "4097_16384",
        _ => "over_16384",
    };
    serde_json::json!({"presence":"present","shape":shape,"sizeBucket":size_bucket})
}

fn complete_json_fence(text: &str) -> Option<&str> {
    let fenced = text.strip_prefix("```json")?;
    let body = fenced
        .strip_prefix("\r\n")
        .or_else(|| fenced.strip_prefix('\n'))?;
    let body = body.trim_end().strip_suffix("```")?.trim();
    (!body.is_empty()).then_some(body)
}

#[cfg(test)]
mod diagnostic_tests {
    use super::*;
    #[test]
    fn missing_transport_observation_stays_unknown() {
        let d = PiDiagnostic::process_timeout(31_000);
        assert!(d.valid());
        let value = serde_json::to_value(&d).unwrap();
        assert!(value["httpStatus"].is_null());
        assert!(value["responseStarted"].is_null());
        assert!(value["receivedBytes"].is_null());
        assert_eq!(value["usageKnown"], false);
    }
    #[test]
    fn diagnostic_rejects_free_form_metadata() {
        let mut d = PiDiagnostic::process_timeout(1);
        d.sdk_error_type = Some("upstream error body with private material".into());
        assert!(!d.valid());
        let mut value = serde_json::to_value(PiDiagnostic::process_timeout(1)).unwrap();
        value["headers"] = serde_json::json!({"authorization":"synthetic"});
        assert!(serde_json::from_value::<PiDiagnostic>(value).is_err());
    }

    #[test]
    fn connection_receipt_validates_optional_milestones_and_whitelisted_codes() {
        let mut encoded = serde_json::to_value(PiDiagnostic::process_timeout(10)).unwrap();
        assert!(encoded.get("connection").is_none());
        encoded["requestSent"] = true.into();
        let connection = serde_json::json!({
            "startedAtUnixMs": 1_783_000_000_000u64,
            "fetchStartedMs": 2,
            "failureMs": 9,
            "errorCode": "ECONNREFUSED",
            "elapsedMs": 10,
        });
        encoded["connection"] = connection.clone();
        let valid =
            |value: Value| serde_json::from_value::<PiDiagnostic>(value).is_ok_and(|d| d.valid());
        assert!(valid(encoded.clone()));
        for (field, value) in [
            ("errorCode", serde_json::json!("opaque message with secret")),
            ("failureMs", serde_json::json!(11)),
            ("socketFamily", serde_json::json!("127.0.0.1")),
            ("rawError", serde_json::json!("unapproved metadata")),
        ] {
            encoded["connection"][field] = value;
            assert!(!valid(encoded.clone()), "accepted invalid {field}");
            encoded["connection"] = connection.clone();
        }
        encoded["requestSent"] = false.into();
        assert!(!valid(encoded));
    }

    #[test]
    fn diagnostic_accepts_budgeted_stream_limit_and_historical_receipts() {
        let mut d = PiDiagnostic::process_timeout(1);
        for kind in ["sse_stream_262144", "sse_stream_token_budget"] {
            d.limit_kind = Some(kind.into());
            assert!(d.valid());
        }
        d.limit_kind = Some("provider said: private source content".into());
        assert!(!d.valid());
    }

    #[test]
    fn provider_model_is_optional_bounded_wire_metadata() {
        let mut d = PiDiagnostic::process_timeout(1);
        assert!(
            serde_json::to_value(&d)
                .unwrap()
                .get("providerReturnedModel")
                .is_none()
        );
        d.provider_returned_model = Some("actual-synthetic-model".into());
        assert!(d.valid());
        for invalid in [String::new(), "x".repeat(161), "model\nprivate".into()] {
            d.provider_returned_model = Some(invalid);
            assert!(!d.valid());
        }
    }

    #[test]
    fn safe_text_shape_exposes_only_outer_shape_and_bucket() {
        let raw = "```json\n{\"comment\":\"SYNTHETIC-SENSITIVE-TEXT\"}\n```";
        let receipt = safe_text_shape(Some(raw));
        assert_eq!(receipt["presence"], "present");
        assert_eq!(receipt["shape"], "json_fence");
        assert_eq!(receipt["sizeBucket"], "0_256");
        assert!(!receipt.to_string().contains("SYNTHETIC-SENSITIVE-TEXT"));
        assert_eq!(safe_text_shape(None)["presence"], "absent");
    }
    #[tokio::test]
    async fn topic_map_quote_and_review_packets_reach_the_topic_byte_gate() {
        // An unavailable executable proves the byte gate was passed without any provider call.
        let adapter = PiAdapter::configured_with_test_command(
            PathBuf::from("/nonexistent-topic-map-synthetic-executable"),
            PathBuf::from("/unused"),
        );
        let mut request = PiRequest {
            images: vec![],
            version: PI_PROTOCOL,
            operation: "analyze".into(),
            api: "openai-responses".into(),
            base_url: "http://127.0.0.1:1".into(),
            local_endpoint: true,
            api_key: "synthetic".into(),
            model_id: "synthetic".into(),
            timeout_ms: 1000,
            max_output_tokens: 2000,
            system: "x".repeat(140000),
            prompt: String::new(),
            execution: None,
        };
        for contract in [
            "topic-map.extract.compact.v1",
            "topic-map.extract.quotes.v1",
            "topic-map.verify.v1",
        ] {
            request.prompt = serde_json::json!({"contract":contract}).to_string();
            assert!(matches!(
                adapter.call(&request).await,
                Err(ModelError::AdapterUnavailable)
            ));
        }
        request.prompt =
            serde_json::json!({"contract":"other","input":{"contract":"topic-map.verify.v1"}})
                .to_string();
        assert!(matches!(
            adapter.call(&request).await,
            Err(ModelError::InputLimit)
        ));
        request.prompt = serde_json::json!({"contract":"topic-map.verify.v1"}).to_string();
        request.system = "x".repeat(1048576);
        assert!(matches!(
            adapter.call(&request).await,
            Err(ModelError::InputLimit)
        ));
    }
}
