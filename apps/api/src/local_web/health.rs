use super::*;

async fn health_advertised_routes(
    state: &LocalWebState,
    data_state: &str,
    database_state: &str,
    schema_state: &str,
) -> (Value, Value, Value) {
    // The plugin learns where to check in from /health rather than hardcoding a path, the
    // same way it already learns the producer routes. A route is advertised only once its
    // schema is applied: advertising it earlier would invite a call that cannot succeed.
    let station_routes = match state.database.database() {
        Some(database) if station_schema_is_ready(database).await.unwrap_or(false) => {
            let account_observation_ready =
                linggan_evidence::collection_control_schema_is_ready(database)
                    .await
                    .unwrap_or(false);
            let (eligibility_report, account_observation) = if !account_observation_ready {
                (Value::Null, "schema_unavailable")
            } else if state.account_digest_key.is_none() {
                // Explicit login/cooling/restriction facts do not need an identity digest and
                // must remain reportable. The endpoint rejects only authenticated identity
                // observations while the key is unavailable.
                (
                    Value::String(collection_dispatch::ACCOUNT_ELIGIBILITY_PATH.to_owned()),
                    "identity_key_missing",
                )
            } else {
                (
                    Value::String(collection_dispatch::ACCOUNT_ELIGIBILITY_PATH.to_owned()),
                    "ready",
                )
            };
            json!({
                "checkIn": STATION_CHECK_IN_PATH,
                "eligibilityReport": eligibility_report,
                "accountObservation": account_observation,
                "credentialActivation": collection_dispatch::CREDENTIAL_ACTIVATION_PATH
            })
        }
        _ => Value::Null,
    };
    // 派发路由同样只在其 schema 就绪后通告。通告它不等于闸门开着——闸门是另一回事，
    // 由 claim 的回答给出。
    let dispatch_routes = match state.database.database() {
        Some(database) if dispatch_schema_is_ready(database).await.unwrap_or(false) => json!({
            "claim": collection_dispatch::CLAIM_PATH,
            "failure": collection_dispatch::FAILURE_PATH,
            "detailPageSessionGrant": collection_dispatch::DETAIL_PAGE_SESSION_GRANT_PATH,
            "detailPageSessionNavigation": collection_dispatch::DETAIL_PAGE_SESSION_NAVIGATION_PATH,
            "detailPageRiskSignal": collection_dispatch::DETAIL_PAGE_RISK_SIGNAL_PATH,
            // 通道交付身份的握手版本。插件只在本字段出现时才在授权请求里带上它；
            // 没通告就不请求，请求了但服务端认不出则该次授权被拒。
            "detailPageSessionLanePreparationContract":
                collection_dispatch::DETAIL_PAGE_SESSION_LANE_PREPARATION_CONTRACT
        }),
        _ => Value::Null,
    };
    let media_acquisition_ready = match state.database.database() {
        Some(database) => media_acquisition_schema_is_ready(database)
            .await
            .unwrap_or(false),
        None => false,
    };
    let local_producer_routes = if data_state == FULL_PRODUCER_RUNTIME_DATA_STATE
        && database_state == "READY"
        && schema_state == FULL_PRODUCER_RUNTIME_SCHEMA
        && media_acquisition_ready
    {
        json!({
            "taskCreation": LOCAL_PRODUCER_TASK_CREATION_PATH,
            "attemptStart": LOCAL_PRODUCER_ATTEMPT_START_PATH,
            "submission": LOCAL_PRODUCER_SUBMISSION_PATH,
            "mediaAcquisitionClaim": MEDIA_ACQUISITION_CLAIM_PATH
        })
    } else {
        Value::Null
    };
    (station_routes, dispatch_routes, local_producer_routes)
}

pub(super) async fn health(State(state): State<LocalWebState>) -> Json<Value> {
    let (data_state, evidence_read_model, database_state, schema_state) =
        state.database.health_state().await;
    let (station_routes, dispatch_routes, local_producer_routes) =
        health_advertised_routes(&state, data_state, database_state, schema_state).await;
    // 「这台机器现在能不能接活」用与 worker 同一套判据（`runtime_readiness`），不在页面这层
    // 另解释一遍 `database.state`——同一件事两处各判一次，迟早会出现 worker 说未就绪、
    // 页面说没问题。`database.state` 与 `scheduler` 的含义都不变，这里是新增的第三个回答。
    let readiness = match &state.database {
        LocalDatabaseState::Ready(database) | LocalDatabaseState::SchemaUnavailable(database) => {
            probe_runtime_readiness(database, &COLLECTION_RUNTIME_REQUIREMENTS).await
        }
        // 地址没给是配置错误，等多久都不会好；连不上是环境问题，等它回来。
        LocalDatabaseState::NotConfigured => RuntimeReadiness::not_configured(),
        LocalDatabaseState::DatabaseUnavailable => RuntimeReadiness::unreachable("connect_failed"),
    };
    let scheduler = match state.database.database() {
        Some(database) => match read_scheduler_heartbeat(database).await {
            Ok(Some(heartbeat)) => json!({
                "state": heartbeat.state,
                "lastTickCompletedAt": heartbeat.last_tick_completed_at,
                "lastOutcome": heartbeat.last_outcome,
                "dispatchedCount": heartbeat.dispatched_count,
                "skippedCount": heartbeat.skipped_count,
                "lastError": heartbeat.last_error,
            }),
            Ok(None) | Err(_) => json!({
                "state": "unknown",
                "lastTickCompletedAt": Value::Null,
                "lastOutcome": "unknown"
            }),
        },
        None => json!({
            "state": "unknown",
            "lastTickCompletedAt": Value::Null,
            "lastOutcome": "unknown"
        }),
    };
    use linggan_evidence::selected_collection_run::{self, ExecutionScope};
    let selected_collection_run = if selected_collection_run::configured() {
        match state.database.database() {
            Some(database) => match selected_collection_run::load(database).await {
                Ok(ExecutionScope::Selected(scope)) => {
                    json!({"state":"active","runRef":scope.run_ref})
                }
                _ => json!({"state":"blocked"}),
            },
            None => json!({"state":"blocked"}),
        }
    } else {
        Value::Null
    };
    Json(json!({
        "service": "linggan-local-web",
        "collectionUpgradePhase": linggan_evidence::collection_upgrade_phase(),
        "selectedCollectionRun": selected_collection_run,
        "listener": "loopback-only",
        "dataState": data_state,
        "evidenceReadModel": evidence_read_model,
        "database": {
            "state": database_state,
            "schema": schema_state
        },
        "readiness": {
            "state": readiness.state.code(),
            "detail": readiness.detail,
            "checkedAt": readiness.checked_at
        },
        "scheduler": scheduler,
        "webApp": web_app::health(),
        "routes": {
            "evidenceLibrary": "/corpus/evidence",
            "workResources": "/api/local/work-resources",
            "discoveryIngress": "/api/local/discovery-packages",
            "localProducer": local_producer_routes,
            "station": station_routes,
            "dispatch": dispatch_routes
        }
    }))
}
