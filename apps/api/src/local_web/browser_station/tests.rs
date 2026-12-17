use super::super::{
    LocalDatabaseState, full_schema_fixture, public_access::PublicAccess, router_with_public_access,
};
use super::*;
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use linggan_evidence::{
    AccountEligibilityObservation, bind_observation_account,
    collection_run::{CommentMode, CreateRun, RunSource, create_run},
    register_station, report_account_eligibility,
};
use linggan_storage_postgres::{Database, testing::isolated_proof_schema};
use std::{collections::BTreeSet, sync::Arc};
use tower::ServiceExt;

const DOMAIN: &str = "intelligence.lingganboom.fun";
const ACCOUNT_DIGEST: &[u8] = b"browser-station-proof-account-digest-only";

struct Device {
    key: Uuid,
    credential: String,
}

impl Device {
    fn new() -> Self {
        Self {
            key: Uuid::new_v4(),
            credential: format!(
                "lgi_ic_{}{}",
                Uuid::new_v4().simple(),
                Uuid::new_v4().simple()
            ),
        }
    }
}

fn facts() -> Value {
    json!({"pluginVersion":"0.8.67", "capabilities":[
        "xhs.pageAccess", "collection.single_run.v1", "discovery_search"
    ]})
}

fn request(path: &str, device: Option<&Device>, body: Value, host: &str) -> Request<Body> {
    let mut builder = Request::post(path)
        .header(header::HOST, host)
        .header("x-forwarded-proto", "https")
        .header(
            header::ORIGIN,
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop",
        )
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(device) = device {
        builder = builder
            .header("x-linggan-install-key", device.key.to_string())
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", device.credential),
            );
    }
    builder.body(Body::from(body.to_string())).unwrap()
}

async fn send(
    app: &Router,
    path: &str,
    device: Option<&Device>,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(request(path, device, body, DOMAIN))
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn pair(app: &Router, code: &str, device: &Device) -> (StatusCode, Value) {
    let mut body = facts();
    body["code"] = json!(code);
    send(app, "/api/browser/v1/pair", Some(device), body).await
}

async fn proof_database() -> Database {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("browser_station_{}", Uuid::new_v4().simple());
    let migrations = format!(
        "{}\n{}",
        full_schema_fixture::FULL_MIGRATIONS,
        include_str!("../../../../../database/migrations/0254_public_browser_pairing.sql")
    );
    isolated_proof_schema(&url, &schema, &migrations)
        .await
        .unwrap()
}

fn application(database: &Database) -> Router {
    router_with_public_access(
        LocalWebState {
            database: LocalDatabaseState::Ready(Arc::new(database.clone())),
            active_media_sessions: Arc::new(tokio::sync::Mutex::new(BTreeSet::new())),
            account_digest_key: Some(Arc::new(ACCOUNT_DIGEST.to_vec())),
        },
        PublicAccess::parse(&format!("https://{DOMAIN}"))
            .unwrap()
            .enable_browser_for_test(),
    )
}

async fn bind(database: &Database, device: &Device, station: &Value, account: &str) {
    let installation_ref = serde_json::from_value(station["installationRef"].clone()).unwrap();
    let observation = report_account_eligibility(
        database,
        installation_ref,
        &device.credential,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: account,
        },
        Some(ACCOUNT_DIGEST),
    )
    .await
    .unwrap();
    bind_observation_account(
        database,
        observation.account_ref.unwrap(),
        installation_ref,
        "person",
    )
    .await
    .unwrap();
}

async fn queue(database: &Database, query: &str) -> Uuid {
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain(domain_ref,name,description,status) VALUES($1,$2,'browser proof','active')")
        .bind(domain).bind(query).execute(database.pool()).await.unwrap();
    let run = create_run(
        database,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: domain,
            source: RunSource::TemporaryKeyword {
                query: query.to_owned(),
            },
            ranking: Some("comprehensive".into()),
            work_limit: 1,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    serde_json::from_value(run["runRef"].clone()).unwrap()
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL database with collection governance enabled"]
async fn public_browser_devices_pair_race_deliver_and_replace() {
    let database = proof_database().await;
    let app = application(&database);
    let station_a = register_station(&database, "浏览器试点 A", 10)
        .await
        .unwrap();
    let station_b = register_station(&database, "浏览器试点 B", 10)
        .await
        .unwrap();
    let code_a = issue_browser_pairing_code(&database, station_a, Uuid::new_v4())
        .await
        .unwrap();
    let code_b = issue_browser_pairing_code(&database, station_b, Uuid::new_v4())
        .await
        .unwrap();
    let a = Device::new();
    let b = Device::new();
    let (status, paired_a) = pair(&app, &code_a, &a).await;
    assert_eq!(status, StatusCode::OK, "{paired_a}");
    assert_eq!(pair(&app, &code_a, &a).await, (status, paired_a.clone()));
    assert_eq!(pair(&app, &code_a, &b).await.0, StatusCode::FORBIDDEN);
    let (status, paired_b) = pair(&app, &code_b, &b).await;
    assert_eq!(status, StatusCode::OK, "{paired_b}");
    assert_eq!(paired_a["stationRef"], json!(station_a));
    assert_eq!(paired_b["stationRef"], json!(station_b));
    let poll_path = "/api/browser/v1/poll";
    let mut unknown_receipt = facts();
    unknown_receipt["continueAfterReceipt"] = json!(Uuid::new_v4());
    let (unknown_status, unknown_result) = send(&app, poll_path, Some(&a), unknown_receipt).await;
    assert_eq!(unknown_status, StatusCode::OK);
    assert_eq!(unknown_result["dispatch"]["decision"], "nothing_waiting");
    assert_eq!(unknown_result["dispatch"]["mayExecute"], false);
    assert_eq!(unknown_result["acceptsSelectorHealth"], true);
    let mut observed = facts();
    observed["selectorHealth"] = json!({"xhs":{
        "platform":"xhs","pageType":"search_results","capability":"discovery_search",
        "checkedAt":"2026-09-21T10:00:00.000Z","verifiedAt":"2026-06-01T00:00:00+08:00",
        "checkedCategories":["feed_container"],"missingCategories":["feed_container"],
        "staleCategories":[],"failureCounts":{"feed_container":2},"pageText":"discard"
    }});
    assert_eq!(send(&app, poll_path, Some(&a), observed).await.0, StatusCode::OK);
    assert_eq!(send(&app, poll_path, Some(&a), facts()).await.0, StatusCode::OK);
    let report: Value = sqlx::query_scalar(
        "SELECT selector_health FROM plugin_installation WHERE installation_ref=$1",
    )
    .bind(serde_json::from_value::<Uuid>(paired_a["installationRef"].clone()).unwrap())
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(report["xhs"]["failureCounts"]["feed_container"], 2);
    assert!(report["xhs"].get("pageText").is_none());
    assert_eq!(
        send(&app, poll_path, None, facts()).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.clone()
            .oneshot(request(poll_path, Some(&a), facts(), "localhost:3001"))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&app, "/api/local/dispatch/claim", Some(&a), facts())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let observation_path = "/api/browser/v1/account-observation";
    let observation = json!({
        "installationRef": paired_a["installationRef"],
        "installationCredential": a.credential,
        "observation": {
            "signal": "authenticated_observed",
            "rawPlatformAccountId": "synthetic-browser-a"
        }
    });
    let (status, rejected) = send(&app, observation_path, Some(&b), observation.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{rejected}");
    let (status, receipt) = send(&app, observation_path, Some(&a), observation).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(receipt["outcome"], "observed");
    assert_eq!(receipt["installationRef"], paired_a["installationRef"]);
    assert_eq!(receipt["eligibilityState"], "usable");
    assert_eq!(receipt["bindingRequired"], true);
    bind_observation_account(
        &database,
        serde_json::from_value(receipt["accountRef"].clone()).unwrap(),
        serde_json::from_value(receipt["installationRef"].clone()).unwrap(),
        "person",
    )
    .await
    .unwrap();
    bind(&database, &b, &paired_b, "synthetic-browser-b").await;

    let query = "公网工位竞领测试";
    queue(&database, query).await;
    let ((status_a, reply_a), (status_b, reply_b)) = tokio::join!(
        send(&app, poll_path, Some(&a), facts()),
        send(&app, poll_path, Some(&b), facts())
    );
    assert_eq!(
        (status_a, status_b),
        (StatusCode::OK, StatusCode::OK),
        "{reply_a} / {reply_b}"
    );
    let claimed_a = reply_a["dispatch"]["mayExecute"] == true;
    assert_ne!(
        claimed_a,
        reply_b["dispatch"]["mayExecute"] == true,
        "{reply_a} / {reply_b}"
    );
    let (winner, other, reply) = if claimed_a {
        (&a, &b, reply_a)
    } else {
        (&b, &a, reply_b)
    };
    let task = reply["dispatch"]["taskSpec"]["taskId"].clone();
    assert!(task.is_string(), "{reply}");
    let attempt_id = Uuid::new_v4();
    let attempt = json!({"contractVersion":"linggan.producer.attempt.v1","taskId":task,
        "attemptId":attempt_id,"producerInstanceId":winner.key});
    assert_eq!(
        send(
            &app,
            "/api/browser/v1/attempts",
            Some(other),
            attempt.clone()
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, started) = send(&app, "/api/browser/v1/attempts", Some(winner), attempt).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let envelope = json!({
        "contractVersion":"linggan.producer.capture-package.v1", "taskId":task,
        "attemptId":attempt_id, "producerInstanceId":winner.key, "submissionId":Uuid::new_v4(),
        "capturePackage":{
            "contractVersion":"linggan.producer.capture-package.v1", "packageRef":Uuid::new_v4(),
            "packageKind":"discovery_search","platform":"xhs","observedAt":"2026-10-13T09:00:00Z",
            "capturedAt":"2026-10-13T09:00:01Z","coverage":{
              "target":{"basis":"maximum_quota","maximumQuota":1,"query":query},
              "layers":[{"capability":"discovery_search","observed":0,"attempted":0,
                "acquired":0,"verified":0,"failed":0,"notAttempted":0,"unknown":0,"stoppedReason":"surface_ended"}]
            },"records":[]
        }
    });
    let (status, acknowledged) = send(
        &app,
        "/api/browser/v1/submissions",
        Some(winner),
        envelope.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{acknowledged}");
    let (status, replay) = send(&app, "/api/browser/v1/submissions", Some(winner), envelope).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(acknowledged["delivery"], "acknowledged");
    assert_eq!(replay["delivery"], "replay");
    assert!(acknowledged["receipt_ref"].is_string());
    assert_eq!(acknowledged["receipt_ref"], replay["receipt_ref"]);
    assert_eq!(acknowledged["execution_effect"], "COMPLETED_LIVE_STEP");
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_runtime_submission_receipt")
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert_eq!(receipts, 1);

    let concurrent_a = issue_browser_pairing_code(&database, station_a, Uuid::new_v4())
        .await
        .unwrap();
    let concurrent_b = issue_browser_pairing_code(&database, station_b, Uuid::new_v4())
        .await
        .unwrap();
    let same_install = Device::new();
    let (match_a, match_b) = tokio::join!(
        pair(&app, &concurrent_a, &same_install),
        pair(&app, &concurrent_b, &same_install)
    );
    assert!(matches!(
        (match_a.0, match_b.0),
        (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
    ));

    let next_code = issue_browser_pairing_code(&database, station_a, Uuid::new_v4())
        .await
        .unwrap();
    let replacement = Device::new();
    let (status, matched) = pair(&app, &next_code, &replacement).await;
    assert_eq!(status, StatusCode::OK, "{matched}");
    assert_eq!(matched["stationRef"], paired_a["stationRef"]);
    assert_ne!(matched["installationRef"], paired_a["installationRef"]);
    assert_eq!(
        send(&app, poll_path, Some(&a), facts()).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&app, poll_path, Some(&replacement), facts()).await.0,
        StatusCode::OK
    );
}

/// Tests the shipped MV3 bundles over actual HTTPS and PostgreSQL. The driver serves a
/// deterministic platform page locally so this proof never needs a platform account.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "requires isolated PostgreSQL, two Chromium profiles and freshly built dist-public"]
async fn public_browser_two_chromium_profiles() {
    let database = proof_database().await;
    let app = application(&database);
    let root = std::path::PathBuf::from(std::env::var("PUBLIC_BROWSER_PROOF_DIR").unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream = listener.local_addr().unwrap().to_string();
    let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut codes = Vec::new();
    let mut stations = Vec::new();
    for name in ["Chrome 试点 A", "Chrome 试点 B"] {
        let station = register_station(&database, name, 10).await.unwrap();
        stations.push(station);
        codes.push(
            issue_browser_pairing_code(&database, station, Uuid::new_v4())
                .await
                .unwrap(),
        );
    }
    std::fs::write(
        root.join("chromium-fixture.json"),
        json!({ "upstream": upstream, "codes": codes, "stationRefs": stations }).to_string(),
    )
    .unwrap();
    let driver = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/test-public-browser-station.cjs");
    let mut browser = std::process::Command::new("node")
        .arg(driver)
        .arg(&root)
        .spawn()
        .unwrap();
    let result = async {
        let paired_file = root.join("chromium-pairs.json");
        let paired = tokio::time::timeout(std::time::Duration::from_secs(45), async {
            loop {
                if let Ok(value) = std::fs::read_to_string(&paired_file) {
                    break value;
                }
                if browser.try_wait().unwrap().is_some() {
                    panic!("Chrome stopped before pairing");
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap();
        let paired: Vec<Value> = serde_json::from_str(&paired).unwrap();
        assert_eq!(paired.len(), 2);
        for (index, pairing) in paired.iter().enumerate() {
            let device = Device {
                key: serde_json::from_value(pairing["key"].clone()).unwrap(),
                credential: pairing["credential"].as_str().unwrap().to_owned(),
            };
            let station =
                authenticate_public_browser(&database, &device.key.to_string(), &device.credential)
                    .await
                    .unwrap();
            assert_eq!(station.station_ref, stations[index]);
            bind(
                &database,
                &device,
                &json!({"installationRef":station.installation_ref}),
                &format!("browser-proof-{index}"),
            )
            .await;
        }

        queue(&database, "浏览器回传验证1").await;
        std::fs::write(root.join("chromium-work-ready"), "").unwrap();
        let completed = tokio::time::timeout(std::time::Duration::from_secs(180), async {
            loop {
                if let Some(status) = browser.try_wait().unwrap() {
                    break status;
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        })
        .await
        .unwrap();
        assert!(completed.success(), "Chrome proof failed");
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM linggan_runtime_submission_receipt")
                .fetch_one(database.pool())
                .await
                .unwrap();
        assert_eq!(receipts, 1);
        let accepted: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_runtime_capture_package WHERE package_kind='discovery_search'").fetch_one(database.pool()).await.unwrap();
        assert_eq!(accepted, 1);
        let reported: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM plugin_installation
             WHERE selector_health #>> '{xhs,failureCounts,feed_container}'='2'",
        )
        .fetch_one(database.pool())
        .await
        .unwrap();
        assert_eq!(reported, 2, "both paired installations report diagnostics");
    };
    result.await;
    serving.abort();
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL and a disposable LINGGAN_LOCAL_MEDIA_ROOT"]
async fn public_browser_media_is_fenced_and_replays_after_completion() {
    assert!(
        std::env::var("LINGGAN_LOCAL_MEDIA_ROOT")
            .unwrap()
            .starts_with("/private/tmp/")
    );
    let database = proof_database().await;
    let app = application(&database);
    let a = Device::new();
    let b = Device::new();
    let station = register_station(&database, "媒体试点 A", 10).await.unwrap();
    let code = issue_browser_pairing_code(&database, station, Uuid::new_v4())
        .await
        .unwrap();
    assert_eq!(pair(&app, &code, &a).await.0, StatusCode::OK);
    let station = register_station(&database, "媒体试点 B", 10).await.unwrap();
    let code = issue_browser_pairing_code(&database, station, Uuid::new_v4())
        .await
        .unwrap();
    assert_eq!(pair(&app, &code, &b).await.0, StatusCode::OK);
    // Make page dispatch unavailable in this disposable schema while keeping
    // the independently admitted media observation and normal browser authorization.
    sqlx::query("ALTER TABLE collection_dispatch_lane_fairness RENAME TO test_unavailable_dispatch_fairness")
        .execute(database.pool())
        .await
        .unwrap();
    let mut media_facts = facts();
    media_facts["capabilities"]
        .as_array_mut()
        .unwrap()
        .push(json!("media_slots"));
    let poll = "/api/browser/v1/poll";
    assert_eq!(
        send(&app, poll, Some(&a), media_facts.clone()).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    let observation = super::super::material_projection_media_fixture::seed_media(&database).await;
    let (status, result) = send(&app, poll, Some(&a), media_facts.clone()).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["dispatch"]["decision"], "page_dispatch_unavailable");
    assert_eq!(result["dispatch"]["mayExecute"], false);
    assert_eq!(result["mediaPending"], true);
    assert_eq!(
        send(&app, poll, None, media_facts).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, claim) = send(
        &app,
        "/api/browser/v1/media-acquisitions/claim",
        Some(&a),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{claim}");
    assert_eq!(claim["decision"], "acquired", "{claim}");
    assert_eq!(claim["observationRef"], json!(observation));
    assert_eq!(claim["claimGeneration"], 1);
    let work: Uuid = serde_json::from_value(claim["workRef"].clone()).unwrap();

    use sha2::{Digest, Sha256};
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[28, 92, 140]).unwrap();
    }
    let checksum = hex::encode(Sha256::digest(&bytes));
    let media = |method: &str, path: &str, device: &Device, body: Body| {
        Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, DOMAIN)
            .header("x-forwarded-proto", "https")
            .header("x-linggan-install-key", device.key.to_string())
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", device.credential),
            )
            .header("x-linggan-media-work", work.to_string())
            .header("x-linggan-media-generation", "1")
            .header("x-linggan-media-sha256", &checksum)
            .header("x-linggan-media-mime", "image/png")
            .header("x-linggan-media-size", bytes.len())
            .header("x-linggan-media-offset", "0")
            .body(body)
            .unwrap()
    };
    let begin = format!("/api/browser/v1/media-observations/{observation}/uploads");
    assert_eq!(
        app.clone()
            .oneshot(media("POST", &begin, &b, Body::empty()))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let opened = app
        .clone()
        .oneshot(media("POST", &begin, &a, Body::empty()))
        .await
        .unwrap();
    let status = opened.status();
    let session: Value =
        serde_json::from_slice(&to_bytes(opened.into_body(), 32768).await.unwrap()).unwrap();
    assert_eq!(status, StatusCode::OK, "{session}");
    let session_ref = session["sessionRef"].as_str().unwrap();
    let chunks = format!("/api/browser/v1/media-uploads/{session_ref}/chunks");
    assert_eq!(
        app.clone()
            .oneshot(media("PATCH", &chunks, &b, Body::from(bytes.clone())))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.clone()
            .oneshot(media("PATCH", &chunks, &a, Body::from(bytes.clone())))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let finalize = format!("/api/browser/v1/media-uploads/{session_ref}/finalize");
    let response = app
        .clone()
        .oneshot(media("POST", &finalize, &a, Body::empty()))
        .await
        .unwrap();
    let status = response.status();
    let result = to_bytes(response.into_body(), 32768).await.unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&result)
    );
    let replay = app
        .clone()
        .oneshot(media("POST", &begin, &a, Body::empty()))
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::OK);
    let replay: Value =
        serde_json::from_slice(&to_bytes(replay.into_body(), 32768).await.unwrap()).unwrap();
    assert_eq!(replay["sessionRef"], session["sessionRef"]);
    assert_eq!(replay["nextOffset"], json!(bytes.len()));
    assert_eq!(
        app.oneshot(media("POST", &finalize, &a, Body::empty()))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let state: String =
        sqlx::query_scalar("SELECT state FROM linggan_media_acquisition_work WHERE work_ref=$1")
            .bind(work)
            .fetch_one(database.pool())
            .await
            .unwrap();
    assert_eq!(state, "completed");
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL database with collection governance enabled"]
async fn public_browser_manual_slider_requires_pairing_and_counts_distinct_events() {
    let database = proof_database().await;
    let app = application(&database);
    let device = Device::new();
    let path = "/api/browser/v1/detail-risk";
    let mut event = json!({"detectorVersion":"xhs-slider.v1", "riskSignalId":Uuid::new_v4()});
    assert_eq!(
        send(&app, path, None, event.clone()).await.0,
        StatusCode::UNAUTHORIZED
    );
    let station = register_station(&database, "滑块冷却验证", 10)
        .await
        .unwrap();
    let code = issue_browser_pairing_code(&database, station, Uuid::new_v4())
        .await
        .unwrap();
    assert_eq!(pair(&app, &code, &device).await.0, StatusCode::OK);
    let mut generic = event.clone();
    generic["detectorVersion"] = json!("xhs-risk-interstitial.v1");
    assert_eq!(
        send(&app, path, Some(&device), generic).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for count in [1, 1, 2] {
        if count == 2 {
            event["riskSignalId"] = json!(Uuid::new_v4());
        }
        let (status, body) = send(&app, path, Some(&device), event.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["outcome"], "recorded");
        assert_eq!(body["consecutiveCount"], count);
        assert_eq!(body["cooldownActive"], count == 2);
        assert_eq!(body["cooldownUntil"].is_string(), count == 2);
        assert_eq!(body["cooldownUntilMs"].is_i64(), count == 2);
        let (status, poll) = send(&app, "/api/browser/v1/poll", Some(&device), facts()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            poll["station"]["xhsCooldownUntilMs"],
            body["cooldownUntilMs"]
        );
        assert_eq!(poll["station"]["stationAccepting"], true);
    }
}
