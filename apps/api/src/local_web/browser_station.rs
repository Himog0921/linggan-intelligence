use super::{LocalWebState, collection_dispatch, local_producer_error, ops_auth};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use linggan_evidence::{
    BrowserPairingError, CollectionControlError, DispatchDecision, DispatchError,
    InstallationCheckIn, PublicBrowserStation,
    authenticate_public_browser, decide_dispatch_after_receipt, issue_browser_pairing_code,
    pair_public_browser, record_dispatch_answer, touch_public_browser,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

mod media;
#[cfg(test)]
mod tests;

pub(super) const PREFIX: &str = "/api/browser/v1/";

pub(super) fn routes() -> Router<LocalWebState> {
    Router::new()
        .route(
            "/api/local/collection/runtime/{station_ref}/browser-pairing-code",
            post(issue_code),
        )
        .nest(
            "/api/browser/v1",
            Router::new()
                .route("/pair", post(pair))
                .route("/poll", post(poll))
                .route("/account-observation", post(account_observation))
                .route("/dispatch-failure", post(dispatch_failure))
                .route("/run-control", post(run_control))
                .route("/detail-grant", post(detail_grant))
                .route("/detail-navigation", post(detail_navigation))
                .route("/detail-risk", post(detail_risk))
                .route("/attempts", post(start_attempt))
                .route("/submissions", post(submit))
                .merge(media::routes())
                .layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
}

fn fail(status: StatusCode, code: &'static str) -> Response {
    local_producer_error(status, code)
}

fn unavailable() -> Response {
    fail(
        StatusCode::SERVICE_UNAVAILABLE,
        "browser_station_unavailable",
    )
}

async fn issue_code(
    State(state): State<LocalWebState>,
    Path(station_ref): Path<Uuid>,
    headers: HeaderMap,
    Json(_): Json<serde_json::Map<String, Value>>,
) -> Response {
    let actor = match ops_auth::current_member(&state, &headers).await {
        Ok(actor) if actor.role == "admin" => actor,
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
        Err(response) => return response,
    };
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    match issue_browser_pairing_code(database, station_ref, actor.member_ref).await {
        Ok(code) => (
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(json!({ "code": code, "expiresInSeconds": 900 })),
        )
            .into_response(),
        Err(BrowserPairingError::Station(_)) => fail(StatusCode::NOT_FOUND, "station_unavailable"),
        Err(_) => unavailable(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BrowserFacts {
    plugin_version: String,
    capabilities: Vec<String>,
}

impl BrowserFacts {
    fn is_valid(&self) -> bool {
        self.plugin_version.len() <= 32
            && self.capabilities.len() <= 32
            && self
                .capabilities
                .iter()
                .all(|name| !name.is_empty() && name.len() <= 64)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairRequest {
    code: String,
    browser_label: Option<String>,
    #[serde(flatten)]
    facts: BrowserFacts,
}

fn lowercase_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch))
}

struct InstallationIdentity {
    key: String,
    credential: String,
}

impl InstallationIdentity {
    fn read(headers: &HeaderMap) -> Option<Self> {
        let key = headers.get("x-linggan-install-key")?.to_str().ok()?;
        let credential = headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .strip_prefix("Bearer ")?;
        let uuid = Uuid::parse_str(key).ok()?;
        if uuid.get_version_num() != 4
            || uuid.to_string() != key
            || !lowercase_hex(credential.strip_prefix("lgi_ic_")?, 64)
        {
            return None;
        }
        Some(Self {
            key: key.to_owned(),
            credential: credential.to_owned(),
        })
    }
}

async fn pair(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(input): Json<PairRequest>,
) -> Response {
    let Some(identity) = InstallationIdentity::read(&headers) else {
        return fail(StatusCode::UNAUTHORIZED, "installation_credential_required");
    };
    if !lowercase_hex(&input.code, 64)
        || !input.facts.is_valid()
        || input
            .browser_label
            .as_ref()
            .is_some_and(|value| value.len() > 120)
    {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "browser_pairing_invalid");
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    let facts = InstallationCheckIn {
        install_key: &identity.key,
        plugin_version: &input.facts.plugin_version,
        browser_label: input.browser_label.as_deref(),
        capabilities: json!(input.facts.capabilities),
        selector_health: None,
        installation_credential: None,
    };
    match pair_public_browser(database, &input.code, &facts, &identity.credential).await {
        Ok(station) => Json(station).into_response(),
        Err(BrowserPairingError::InvalidCode) | Err(BrowserPairingError::Station(_)) => {
            fail(StatusCode::FORBIDDEN, "browser_pairing_code_rejected")
        }
        Err(BrowserPairingError::UnsupportedVersion) => {
            fail(StatusCode::UPGRADE_REQUIRED, "browser_version_unsupported")
        }
        Err(BrowserPairingError::InstallationConflict) => {
            fail(StatusCode::CONFLICT, "browser_installation_conflict")
        }
        Err(_) => unavailable(),
    }
}

async fn authenticate(
    state: &LocalWebState,
    headers: &HeaderMap,
) -> Result<(InstallationIdentity, PublicBrowserStation), Response> {
    let identity = InstallationIdentity::read(headers)
        .ok_or_else(|| fail(StatusCode::UNAUTHORIZED, "installation_credential_required"))?;
    let database = state.database.database().ok_or_else(unavailable)?;
    match authenticate_public_browser(database, &identity.key, &identity.credential).await {
        Ok(station) => Ok((identity, station)),
        Err(CollectionControlError::InvalidCredential) => Err(fail(
            StatusCode::UNAUTHORIZED,
            "installation_credential_invalid",
        )),
        Err(_) => Err(unavailable()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PollRequest {
    #[serde(flatten)]
    facts: BrowserFacts,
    continue_after_receipt: Option<Uuid>,
    selector_health: Option<Value>,
}

async fn poll(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    Json(input): Json<PollRequest>,
) -> Response {
    let (identity, station) = match authenticate(&state, &headers).await {
        Ok(result) => result,
        Err(response) => return response,
    };
    if !input.facts.is_valid() {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "browser_poll_invalid");
    }
    let Some(database) = state.database.database() else {
        return unavailable();
    };
    if touch_public_browser(
        database,
        &station,
        &input.facts.plugin_version,
        &json!(input.facts.capabilities),
        input.selector_health.as_ref(),
    )
    .await
    .is_err()
    {
        return unavailable();
    }
    let dispatch = decide_dispatch_after_receipt(
        database,
        &identity.key,
        &identity.credential,
        input.continue_after_receipt,
    )
    .await;
    let (decision, media_pending) = match dispatch {
        Ok(decision) => (
            decision,
            media::has_pending(database, station.installation_ref)
                .await
                .unwrap_or(false),
        ),
        Err(DispatchError::InvalidCredential | DispatchError::UnknownInstallation) => {
            return fail(StatusCode::UNAUTHORIZED, "installation_credential_invalid");
        }
        Err(_) => {
            // Pending media has its own claim and upload authorization. A failed
            // page dispatch must not hide already-admitted media from the station.
            if !station.station_accepting
                || !media::has_pending(database, station.installation_ref)
                    .await
                    .unwrap_or(false)
            {
                return unavailable();
            }
            (
                DispatchDecision::ControlBlocked {
                    reason_code: "page_dispatch_unavailable".to_owned(),
                },
                true,
            )
        }
    };
    if input.continue_after_receipt.is_none()
        || matches!(decision, DispatchDecision::Dispatch { .. })
    {
        let _ = record_dispatch_answer(database, &identity.key, &decision).await;
    }
    Json(json!({
        "station": station,
        "dispatch": collection_dispatch::payload(&decision),
        "mediaPending": media_pending,
        "acceptsSelectorHealth": true,
    }))
    .into_response()
}

async fn authenticated_body(
    state: &LocalWebState,
    headers: &HeaderMap,
    body: Bytes,
) -> Result<Bytes, Response> {
    let (identity, _) = authenticate(state, headers).await?;
    let mut fields: serde_json::Map<String, Value> = serde_json::from_slice(&body)
        .map_err(|_| fail(StatusCode::UNPROCESSABLE_ENTITY, "browser_request_invalid"))?;
    // The existing typed handlers validate the full operation and the installation's current authority.
    fields.insert("installKey".to_owned(), Value::String(identity.key));
    fields.insert(
        "installationCredential".to_owned(),
        Value::String(identity.credential),
    );
    serde_json::to_vec(&fields)
        .map(Bytes::from)
        .map_err(|_| unavailable())
}

macro_rules! dispatch_operation {
    ($handler:ident, $owner:ident) => {
        async fn $handler(
            State(state): State<LocalWebState>,
            headers: HeaderMap,
            body: Bytes,
        ) -> Response {
            match authenticated_body(&state, &headers, body).await {
                Ok(body) => collection_dispatch::$owner(State(state), body).await,
                Err(response) => response,
            }
        }
    };
}

async fn account_observation(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (identity, station) = match authenticate(&state, &headers).await {
        Ok(authenticated) => authenticated,
        Err(response) => return response,
    };
    let Ok(mut fields) = serde_json::from_slice::<serde_json::Map<String, Value>>(&body) else {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "browser_request_invalid");
    };
    if fields.get("installationRef") != Some(&json!(station.installation_ref)) {
        return fail(StatusCode::FORBIDDEN, "browser_producer_mismatch");
    }
    // Preserve the account handler's closed request keyed by the installation reference.
    fields.insert(
        "installationCredential".to_owned(),
        Value::String(identity.credential),
    );
    match serde_json::to_vec(&fields) {
        Ok(body) => collection_dispatch::report_account(State(state), Bytes::from(body)).await,
        Err(_) => unavailable(),
    }
}

dispatch_operation!(dispatch_failure, failure);
dispatch_operation!(detail_grant, grant_detail_page_session_route);
dispatch_operation!(
    detail_navigation,
    record_detail_page_session_navigation_route
);
dispatch_operation!(detail_risk, report_detail_page_risk_signal_route);

async fn run_control(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let body = match authenticated_body(&state, &headers, body).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let Ok(probe) = serde_json::from_slice(&body) else {
        return fail(
            StatusCode::UNPROCESSABLE_ENTITY,
            "browser_run_control_invalid",
        );
    };
    super::collection_run_api::probe(State(state), Json(probe)).await
}

async fn scheduled_body(
    state: &LocalWebState,
    headers: &HeaderMap,
    task_id: Uuid,
    producer_id: Uuid,
) -> Result<(), Response> {
    let (identity, _) = authenticate(state, headers).await?;
    if identity.key != producer_id.to_string() {
        return Err(fail(StatusCode::FORBIDDEN, "browser_producer_mismatch"));
    }
    let Some(database) = state.database.database() else {
        return Err(unavailable());
    };
    let authorized: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_runtime_task WHERE task_id=$1 AND source='scheduled')",
    ).bind(task_id).fetch_one(database.pool()).await.map_err(|_| unavailable())?;
    if !authorized {
        return Err(fail(
            StatusCode::FORBIDDEN,
            "browser_scheduled_task_required",
        ));
    }
    Ok(())
}

async fn start_attempt(
    State(state): State<LocalWebState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok(attempt) = std::str::from_utf8(&body)
        .ok()
        .and_then(|body| super::parse_producer_attempt(body).ok())
        .ok_or(())
    else {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "attempt_invalid");
    };
    match scheduled_body(
        &state,
        &headers,
        attempt.task_id(),
        attempt.producer_instance_id(),
    )
    .await
    {
        Ok(()) => super::start_producer_attempt_route(State(state), body).await,
        Err(response) => response,
    }
}

async fn submit(State(state): State<LocalWebState>, headers: HeaderMap, body: Bytes) -> Response {
    let Ok(submission) = std::str::from_utf8(&body)
        .ok()
        .and_then(|body| super::parse_producer_submission(body).ok())
        .ok_or(())
    else {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "submission_invalid");
    };
    match scheduled_body(
        &state,
        &headers,
        submission.task_id(),
        submission.producer_instance_id(),
    )
    .await
    {
        Ok(()) => super::submit_producer_package_route(State(state), body).await,
        Err(response) => response,
    }
}
