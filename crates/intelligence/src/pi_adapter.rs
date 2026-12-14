//! One fixed child process, one bounded request; credentials are stdin-only and never Debug.
use crate::model_settings::ModelError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout},
    sync::Mutex,
};

pub const PI_PROTOCOL: &str = "linggan.pi.v1/0.85.1";
pub const WEMM_PROTOCOL: &str = "linggan.wemm.v1";
/// The local runtime's per-request text ceiling (`MAX_TEXTS_PER_REQUEST` in `wemm_runtime.py`).
pub const WEMM_MAX_TEXTS: usize = 32;
pub const WEMM_DIMENSION: usize = 512;
/// The one pinned WeMM-Embedding-2B snapshot the local runtime must report.
pub const WEMM_REVISION: &str = "bbd6cd4bf52cfc6716f752a2df80b2706720bd95";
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
    wemm_python: PathBuf,
    wemm_script: PathBuf,
    wemm_model: PathBuf,
    wemm_revision: String,
    bounded_g4_wemm: bool,
    shared_g4_idle: Option<tokio::sync::watch::Receiver<bool>>,
    wemm_process: Arc<Mutex<Option<WeMMProcess>>>,
}

struct WeMMProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// The handshake, kept rather than discarded: dtype, dependency versions and cold-start cost
    /// are only ever stated once per process, and they are exactly what a qualification record
    /// has to carry.
    ready: WeMMResponse,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WeMMResponse {
    pub version: String,
    #[serde(default)]
    pub id: Option<String>,
    pub ok: bool,
    #[serde(default)]
    pub values: Option<Vec<Vec<f64>>>,
    #[serde(default)]
    pub failure_code: Option<String>,
    #[serde(default)]
    pub elapsed_ms: Option<i64>,
    #[serde(default)]
    pub backend: Option<String>,
    #[serde(default)]
    pub dimension: Option<usize>,
    #[serde(default, rename = "type")]
    pub response_type: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub model_revision: Option<String>,
    #[serde(default)]
    pub encoding_mode: Option<String>,
    /// What the run actually cost on this machine. Recorded for the qualification record rather
    /// than acted on: peak RSS is this process only and is not a GPU-side capacity statement.
    #[serde(default)]
    pub dtype: Option<String>,
    #[serde(default)]
    pub torch_version: Option<String>,
    #[serde(default)]
    pub sentence_transformers_version: Option<String>,
    #[serde(default)]
    pub cold_start_ms: Option<i64>,
    #[serde(default)]
    pub peak_rss_bytes: Option<i64>,
    #[serde(default)]
    pub mps_allocated_bytes: Option<i64>,
    #[serde(default)]
    pub mps_driver_bytes: Option<i64>,
}

impl WeMMResponse {
    fn valid_ready(&self, revision: &str) -> bool {
        self.version == WEMM_PROTOCOL
            && self.ok
            && self.response_type.as_deref() == Some("ready")
            && self.model_id.as_deref() == Some("Tencent/WeMM-Embedding-2B")
            && self.model_revision.as_deref() == Some(revision)
            && self.encoding_mode.as_deref() == Some("document")
            && self.dimension == Some(512)
            && matches!(self.backend.as_deref(), Some("mps") | Some("cpu"))
    }

    pub fn single_document_values(&self, request_id: &str) -> Option<Vec<f64>> {
        if self.version != WEMM_PROTOCOL
            || !self.ok
            || self.id.as_deref() != Some(request_id)
            || self.dimension != Some(512)
            || !matches!(self.backend.as_deref(), Some("mps") | Some("cpu"))
        {
            return None;
        }
        let vectors = self.values.as_ref()?;
        (vectors.len() == 1).then(|| vectors[0].clone())
    }

    /// `count` vectors for request `request_id`, each 512 finite values of unit length.
    pub fn document_vectors(&self, request_id: &str, count: usize) -> Option<Vec<Vec<f32>>> {
        if self.version != WEMM_PROTOCOL
            || !self.ok
            || self.id.as_deref() != Some(request_id)
            || self.dimension != Some(WEMM_DIMENSION)
            || !matches!(self.backend.as_deref(), Some("mps") | Some("cpu"))
        {
            return None;
        }
        let vectors = self.values.as_ref()?;
        if vectors.len() != count {
            return None;
        }
        vectors
            .iter()
            .map(|values| {
                let norm = values.iter().map(|v| v * v).sum::<f64>().sqrt();
                (values.len() == WEMM_DIMENSION
                    && values.iter().all(|v| v.is_finite())
                    && (norm - 1.0).abs() <= 1e-3)
                    .then(|| values.iter().map(|v| *v as f32).collect())
            })
            .collect()
    }
}
impl PiAdapter {
    pub(crate) fn node_path(&self) -> &std::path::Path {
        &self.node
    }
    pub fn configured() -> Self {
        let support_dir = std::env::var_os("LINGGAN_SUPPORT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                    .join("Library/Application Support/Linggan Intelligence")
            });
        let wemm_runtime = std::env::var_os("LINGGAN_WEMM_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| support_dir.join("wemm-embedding-2b"));
        Self {
            node: std::env::var_os("LINGGAN_PI_NODE")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                        .join(".nvm/versions/node/v24.13.0/bin/node")
                }),
            script: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../apps/pi-adapter/src/adapter.mjs"),
            wemm_python: std::env::var_os("LINGGAN_WEMM_PYTHON")
                .map(PathBuf::from)
                .unwrap_or_else(|| wemm_runtime.join("venv/bin/python")),
            wemm_script: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../apps/pi-adapter/src/wemm_runtime.py"),
            wemm_model: std::env::var_os("LINGGAN_WEMM_MODEL_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| wemm_runtime.join("model")),
            wemm_revision: WEMM_REVISION.into(),
            bounded_g4_wemm: false,
            shared_g4_idle: None,
            wemm_process: Arc::new(Mutex::new(None)),
        }
    }

    pub fn configured_for_g4() -> Self {
        Self {
            bounded_g4_wemm: cfg!(target_os = "macos"),
            ..Self::configured()
        }
    }

    /// Optional G4 work can borrow an idle, warm encoder from this executor.
    /// It never starts an encoder or waits in front of formal embedding requests.
    pub(crate) fn shared_g4(&self, idle: tokio::sync::watch::Receiver<bool>) -> Self {
        Self {
            shared_g4_idle: Some(idle),
            ..self.clone()
        }
    }

    pub(crate) fn uses_shared_g4(&self) -> bool {
        self.shared_g4_idle.is_some()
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

    /// The local runtime's handshake, starting it if it is not yet resident. Separate from
    /// encoding because a qualification record has to state what it ran on, and that is only
    /// reported once per process.
    pub async fn wemm_runtime_handshake(&self) -> Result<WeMMResponse, ModelError> {
        let mut guard = if self.uses_shared_g4() {
            self.wemm_process
                .try_lock()
                .map_err(|_| ModelError::AdapterUnavailable)?
        } else {
            self.wemm_process.lock().await
        };
        if guard.is_none() && !self.uses_shared_g4() {
            *guard = Some(self.start_wemm().await?);
        }
        Ok(guard
            .as_ref()
            .ok_or(ModelError::AdapterUnavailable)?
            .ready
            .clone())
    }

    pub(crate) async fn probe_shared_g4(&self) -> Result<WeMMResponse, ModelError> {
        if !self.uses_shared_g4() {
            return Err(ModelError::AdapterUnavailable);
        }
        let input = ["合成验证：把复杂的课堂任务拆成几个清楚的小步骤。".to_owned()];
        let (response, id) = self.wemm_request(&input).await?;
        if response.document_vectors(&id, input.len()).is_none() {
            return Err(ModelError::InvalidOutput);
        }
        Ok(response)
    }

    /// Calls the one local WeMM document runtime.  Its process remains owned by this adapter
    /// (which in turn is owned by the existing research worker), so model weights load once and
    /// no port, independent queue or new lifecycle is introduced.
    pub async fn embed_wemm_document(&self, text: &str) -> Result<WeMMResponse, ModelError> {
        if text.is_empty() || text.len() > 16_000 {
            return Err(ModelError::InputLimit);
        }
        self.wemm_request(&[text.to_owned()])
            .await
            .map(|(response, _)| response)
    }

    /// The pinned model revision every vector this adapter returns was computed with.
    pub fn wemm_revision(&self) -> &str {
        &self.wemm_revision
    }

    /// Encodes up to [`WEMM_MAX_TEXTS`] texts in one runtime request and returns one unit-length
    /// 512-dimensional vector per text, in order. Texts are passed on stdin only and are never
    /// logged or retained.
    ///
    /// Only an input the runtime itself refuses (`invalid_request`) or that fails the local
    /// bounds is [`ModelError::InputLimit`]. Every other unusable answer (`runtime_failed`, for
    /// example memory pressure, `invalid_embedding_output`, a wrong count, dimension or value)
    /// is [`ModelError::InvalidOutput`], and the process is replaced: it says nothing about the
    /// input and must never be mistaken for a refusal.
    pub async fn embed_wemm_documents(
        &self,
        texts: &[String],
    ) -> Result<Vec<Vec<f32>>, ModelError> {
        if texts.is_empty()
            || texts.len() > WEMM_MAX_TEXTS
            || texts
                .iter()
                .any(|text| text.is_empty() || text.chars().count() > 16_000)
        {
            return Err(ModelError::InputLimit);
        }
        let (response, request_id) = self.wemm_request(texts).await?;
        if !response.ok {
            return Err(
                if response.failure_code.as_deref() == Some("invalid_request") {
                    ModelError::InputLimit
                } else {
                    if !self.uses_shared_g4() {
                        self.discard_wemm().await;
                    }
                    ModelError::InvalidOutput
                },
            );
        }
        match response.document_vectors(&request_id, texts.len()) {
            Some(vectors) => Ok(vectors),
            None => {
                if !self.uses_shared_g4() {
                    self.discard_wemm().await;
                }
                Err(ModelError::InvalidOutput)
            }
        }
    }

    /// Sends one request and reads its own answer. The process is taken out of the shared slot
    /// for the request and put back only after an answer with the request's id was read: a
    /// request that is cancelled, times out or fails drops the process, which is killed on drop,
    /// so no later request can ever read an earlier request's answer. An answer with another
    /// id is a runtime failure ([`ModelError::AdapterUnavailable`]) and its process is killed.
    async fn wemm_request(&self, texts: &[String]) -> Result<(WeMMResponse, String), ModelError> {
        let mut guard = if let Some(idle) = &self.shared_g4_idle {
            if !*idle.borrow() {
                return Err(ModelError::AdapterUnavailable);
            }
            self.wemm_process
                .try_lock()
                .map_err(|_| ModelError::AdapterUnavailable)?
        } else {
            self.wemm_process.lock().await
        };
        let mut process = match guard.take() {
            Some(process) => process,
            None if self.uses_shared_g4() => return Err(ModelError::AdapterUnavailable),
            None => self.start_wemm().await?,
        };
        let request_id = uuid::Uuid::new_v4().to_string();
        let payload = serde_json::to_vec(&serde_json::json!({
            "id": request_id,
            "encodingMode": "document",
            "texts": texts,
        }))
        .map_err(|_| ModelError::Invalid)?;
        let outcome = async {
            process
                .stdin
                .write_all(&payload)
                .await
                .map_err(|_| ModelError::AdapterUnavailable)?;
            process
                .stdin
                .write_all(b"\n")
                .await
                .map_err(|_| ModelError::AdapterUnavailable)?;
            process
                .stdin
                .flush()
                .await
                .map_err(|_| ModelError::AdapterUnavailable)?;
            read_wemm_line(&mut process.stdout).await
        };
        let response = match tokio::time::timeout(Duration::from_secs(120), outcome).await {
            Ok(Ok(response)) => response,
            Ok(Err(error)) => {
                let _ = process.child.kill().await;
                return Err(error);
            }
            Err(_) => {
                let _ = process.child.kill().await;
                return Err(ModelError::Timeout);
            }
        };
        if response.id.as_deref() != Some(request_id.as_str()) {
            let _ = process.child.kill().await;
            return Err(ModelError::AdapterUnavailable);
        }
        *guard = Some(process);
        Ok((response, request_id))
    }

    /// Kills the resident process so the next request starts a fresh one.
    async fn discard_wemm(&self) {
        if let Some(mut process) = self.wemm_process.lock().await.take() {
            let _ = process.child.kill().await;
        }
    }

    async fn start_wemm(&self) -> Result<WeMMProcess, ModelError> {
        let mut command = tokio::process::Command::new(&self.wemm_python);
        command
            .arg(&self.wemm_script)
            .arg("--model-path")
            .arg(&self.wemm_model)
            .arg("--model-revision")
            .arg(&self.wemm_revision);
        if self.bounded_g4_wemm {
            command.arg("--g4-bounded-mps");
        }
        let mut child = command
            .env_clear()
            .env("PYTHONNOUSERSITE", "1")
            .env("TOKENIZERS_PARALLELISM", "false")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| ModelError::AdapterUnavailable)?;
        let stdin = child.stdin.take().ok_or(ModelError::AdapterUnavailable)?;
        let stdout = child.stdout.take().ok_or(ModelError::AdapterUnavailable)?;
        let mut stdout = BufReader::new(stdout);
        let ready = tokio::time::timeout(Duration::from_secs(90), read_wemm_line(&mut stdout))
            .await
            .map_err(|_| ModelError::Timeout)??;
        let mut process = WeMMProcess {
            child,
            stdin,
            stdout,
            ready: ready.clone(),
        };
        if !ready.valid_ready(&self.wemm_revision) {
            let _ = process.child.kill().await;
            return Err(ModelError::AdapterUnavailable);
        }
        Ok(process)
    }
    /// The same isolation for the local document runtime. The stub is handed the real
    /// `--model-revision` on argv and must echo it back through the handshake, so the proof still
    /// crosses the whole adapter boundary instead of trusting a stubbed return value.
    #[doc(hidden)]
    pub fn configured_with_test_embedding(python: PathBuf, script: PathBuf) -> Self {
        let mut adapter = Self::configured();
        adapter.wemm_python = python;
        adapter.wemm_script = script;
        adapter
    }

    /// Lets an isolated worker proof exercise both child-process lanes with local fixtures: one
    /// semantic adapter and one embedding runtime. Neither child loads a model or reaches a
    /// provider; keeping them on the same adapter verifies the production worker ordering.
    #[doc(hidden)]
    pub fn configured_with_test_runtimes(
        node: PathBuf,
        script: PathBuf,
        wemm_python: PathBuf,
        wemm_script: PathBuf,
    ) -> Self {
        let mut adapter = Self::configured_with_test_command(node, script);
        adapter.wemm_python = wemm_python;
        adapter.wemm_script = wemm_script;
        adapter
    }

    /// Points the local runtime at another model path; isolated proofs use it to make a stub
    /// runtime fail its handshake.
    #[doc(hidden)]
    pub fn with_test_wemm_model(mut self, model: PathBuf) -> Self {
        self.wemm_model = model;
        self.wemm_process = Arc::new(Mutex::new(None));
        self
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

async fn read_wemm_line(reader: &mut BufReader<ChildStdout>) -> Result<WeMMResponse, ModelError> {
    let mut line = String::new();
    let bytes = reader
        .read_line(&mut line)
        .await
        .map_err(|_| ModelError::AdapterUnavailable)?;
    // End of output means the process is gone: a runtime failure, not a refused input.
    if bytes == 0 {
        return Err(ModelError::AdapterUnavailable);
    }
    // A full request (32 texts × 512 float32 values as JSON) is about 350 KB.
    if bytes > 1_048_576 {
        return Err(ModelError::InvalidOutput);
    }
    serde_json::from_str(&line).map_err(|_| ModelError::InvalidOutput)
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
