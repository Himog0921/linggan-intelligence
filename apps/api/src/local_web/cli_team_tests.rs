use super::*;
use serde_json::json;

async fn call(app: &Router, path: &str, cookie: &str, body: Option<Value>) -> Response {
    let req = Request::builder()
        .method(if body.is_some() { "POST" } else { "GET" })
        .uri(path)
        .header(header::HOST, "intelligence.example.com")
        .header("x-forwarded-proto", "https")
        .header(header::ORIGIN, "https://intelligence.example.com")
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
        .unwrap();
    app.clone().oneshot(req).await.unwrap()
}
#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic credentials"]
async fn cli_browser_research_grants() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &format!("cli_team_{}", Uuid::new_v4().simple()),
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let admin = active_member(db.pool(), "admin-team@example.test", "admin").await;
    let member = active_member(db.pool(), "team@example.test", "operator").await;
    let a = fresh_session(db.pool(), admin).await;
    let b = stored_session(db.pool(), member, "browser-session", "-1 minute", "1 hour").await;
    let app = router_with_public_access(
        LocalWebState {
            database: LocalDatabaseState::Ready(Arc::new(db.clone())),
            active_media_sessions: Arc::new(tokio::sync::Mutex::new(BTreeSet::new())),
            account_digest_key: None,
        },
        public_access::PublicAccess::parse("https://intelligence.example.com").unwrap(),
    );
    let verifier = Uuid::new_v4();
    let digest = hex::encode(Sha256::digest(verifier.to_string()));
    let approve = "/api/local/auth/cli/approve";
    let exchange = "/api/local/auth/cli/exchange";
    let grants = "/api/local/auth/cli/grants";
    let body = Some(json!({"challenge":digest}));
    let request = Some(json!({"verifier":verifier}));
    assert_eq!(call(&app, approve, "", body.clone()).await.status(), 401);
    assert_eq!(call(&app, approve, &b, body).await.status(), 200);
    let wrong = call(&app, exchange, "", Some(json!({"verifier":Uuid::new_v4()}))).await;
    assert!(!wrong.headers().contains_key(header::SET_COOKIE));
    let first = call(&app, exchange, "", request.clone()).await;
    let cookie = first.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    assert_ne!(cookie, b);
    let replay = call(&app, exchange, "", request).await;
    assert!(!replay.headers().contains_key(header::SET_COOKIE));
    let domain: Uuid = sqlx::query_scalar(
        "SELECT domain_ref FROM observation_domain WHERE status='active' LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let change =
        |enabled: bool| Some(json!({"memberRef":member,"domainRef":domain,"enabled":enabled}));
    let preview = "/api/collection/targets/preview";
    let target =
        |d: Uuid| Some(json!({"domainRef":d,"requestId":Uuid::new_v4(),"keyword":"合成研究目标"}));
    assert_eq!(
        call(&app, preview, cookie, target(domain)).await.status(),
        403
    );
    assert_eq!(call(&app, grants, cookie, change(true)).await.status(), 403);
    assert_eq!(call(&app, grants, &a, change(true)).await.status(), 200);
    assert_eq!(
        call(&app, preview, cookie, target(domain)).await.status(),
        200
    );
    assert_eq!(
        call(&app, preview, cookie, target(Uuid::new_v4()))
            .await
            .status(),
        403
    );
    assert_eq!(
        call(&app, "/api/local/auth/members", cookie, None)
            .await
            .status(),
        403
    );
    assert_eq!(call(&app, grants, &a, change(false)).await.status(), 200);
    assert_eq!(
        call(&app, preview, cookie, target(domain)).await.status(),
        403
    );
    assert_eq!(
        call(&app, "/api/local/auth/logout", cookie, Some(json!({})))
            .await
            .status(),
        204
    );
    assert_eq!(
        call(&app, "/api/local/auth/cli", cookie, None)
            .await
            .status(),
        401
    );
    assert_eq!(
        call(&app, "/api/local/auth/cli", &b, None).await.status(),
        200
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL with synthetic keyword sample"]
async fn keyword_samples_follow_domain_grants_and_ownership() {
    use crate::local_web::research_dossier_tests::dossier_fixture;
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap(),
        &format!("cli_sample_{}", Uuid::new_v4().simple()),
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let domain = dossier_fixture::DOMAIN;
    let admin = active_member(db.pool(), "admin@example.test", "admin").await;
    let author = active_member(db.pool(), "author@example.test", "operator").await;
    let peer = active_member(db.pool(), "peer@example.test", "operator").await;
    let a = fresh_session(db.pool(), admin).await;
    let b = stored_session(db.pool(), author, "author-session", "-1 minute", "1 hour").await;
    let c = stored_session(db.pool(), peer, "peer-session", "-1 minute", "1 hour").await;
    let app = router_with_public_access(
        LocalWebState {
            database: LocalDatabaseState::Ready(Arc::new(db.clone())),
            active_media_sessions: Arc::new(tokio::sync::Mutex::new(BTreeSet::new())),
            account_digest_key: None,
        },
        public_access::PublicAccess::parse("https://intelligence.example.com").unwrap(),
    );
    let grants = "/api/local/auth/cli/grants";
    let change =
        |member, enabled| Some(json!({"memberRef":member,"domainRef":domain,"enabled":enabled}));
    let base = "/api/local/keyword-runs";
    let key = Uuid::new_v4();
    let body = json!({"domainRef":domain,"source":{"kind":"temporary_keyword","query":"合成调研"},
        "workLimit":20,"ranking":"most_collected","commentMode":"none","idempotencyKey":key});
    assert_eq!(call(&app, base, &b, Some(body.clone())).await.status(), 403);
    for id in [author, peer] {
        assert_eq!(call(&app, grants, &a, change(id, true)).await.status(), 200);
    }
    let (_, profile) = json_response(call(&app, "/api/local/auth/cli", &b, None).await).await;
    assert_eq!(profile["researchDomains"][0]["keywordBatch"], true);
    let mut invalid = body.clone();
    invalid["domainRef"] = json!(Uuid::new_v4());
    assert_eq!(call(&app, base, &b, Some(invalid)).await.status(), 403);
    let mut invalid = body.clone();
    invalid["source"] = json!({"kind":"observation_target","targetRef":Uuid::new_v4()});
    assert_eq!(call(&app, base, &b, Some(invalid)).await.status(), 422);
    let mut invalid = body.clone();
    invalid["workLimit"] = json!(201);
    assert_eq!(call(&app, base, &b, Some(invalid)).await.status(), 422);
    assert_eq!(
        call(&app, "/api/collection/runs", &b, Some(body.clone()))
            .await
            .status(),
        403
    );
    let (status, v) = json_response(call(&app, base, &b, Some(body.clone())).await).await;
    assert_eq!(status, 200, "{v}");
    let run = Uuid::parse_str(v["runRef"].as_str().unwrap()).unwrap();
    let (_, again) = json_response(call(&app, base, &b, Some(body.clone())).await).await;
    assert_eq!(again["replayed"], true);
    assert_eq!(again["runRef"], v["runRef"]);
    assert_eq!(call(&app, base, &c, Some(body.clone())).await.status(), 409);
    let work = dossier_fixture::work(&db).await;
    let meta = format!(
        "/api/local/work-resources/{work}/research-dossier/metadata?domain={domain}&sections=author,interaction,publication"
    );
    assert_eq!(call(&app, &meta, &b, None).await.status(), 403);
    sqlx::query(
        "INSERT INTO collection_run_work(run_ref,content_public_ref,ordinal) VALUES($1,$2,1)",
    )
    .bind(run)
    .bind(work)
    .execute(db.pool())
    .await
    .unwrap();
    let status = format!("{base}/{run}?domainRef={domain}");
    let items = format!("{base}/{run}/works?domainRef={domain}");
    let receipt = format!("{base}/requests/{key}?domainRef={domain}");
    for path in [&receipt, &status, &items] {
        assert_eq!(call(&app, path, &c, None).await.status(), 404, "{path}");
        let (code, data) = json_response(call(&app, path, &b, None).await).await;
        assert_eq!(code, 200, "{path} {data}");
        if path == &status {
            assert_eq!(data["source_kind"], "temporary_keyword");
            assert_eq!(data["name"], "合成调研");
            assert!(data.get("authorization_ref").is_none());
        } else if path == &items {
            assert_eq!(data["items"][0]["publicRef"], json!(work));
        } else {
            assert_eq!(data["runRef"], json!(run));
        }
    }
    assert_eq!(call(&app, &meta, &b, None).await.status(), 200);
    assert_eq!(call(&app, &meta, &c, None).await.status(), 403);
    assert_eq!(
        call(&app, grants, &a, change(author, false)).await.status(),
        200
    );
    assert_eq!(call(&app, base, &b, Some(body)).await.status(), 403);
    for path in [&receipt, &status, &items, &meta] {
        assert_eq!(call(&app, path, &b, None).await.status(), 403, "{path}");
    }
}
