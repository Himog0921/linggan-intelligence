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
