use super::*;

pub(super) async fn call(
    t: &Proof,
    user: &str,
    method: &str,
    path: &str,
    body: Value,
    expected: u16,
) -> Value {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/insights/{path}"))
        .header(header::HOST, "127.0.0.1:3000")
        .header(header::ORIGIN, "http://127.0.0.1:3000")
        .header(header::COOKIE, user)
        .header(header::CONTENT_TYPE, "application/json")
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let res = t.app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    if status.is_success() {
        assert!(
            res.headers()[header::CACHE_CONTROL]
                .to_str()
                .unwrap()
                .contains("no-store")
        );
    }
    let bytes = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(
        status.as_u16(),
        expected,
        "{method} {path} {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}

pub(super) async fn topic(t: &Proof, decision: &str) -> (String, Value) {
    let data = call(
        t,
        &t.reader,
        "GET",
        &format!("topics?domain_ref={}&profile_ref={}", t.domain, t.profile),
        Value::Null,
        200,
    )
    .await;
    let items = data["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{data}");
    let id = items.iter().find(|i| i["decision"] == decision).unwrap()["topic_ref"]
        .as_str()
        .unwrap();
    let row = call(
        t,
        &t.reader,
        "GET",
        &format!("topics/{id}/evidence"),
        Value::Null,
        200,
    )
    .await;
    (id.to_owned(), row)
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and real sessions, no provider"]
async fn research_contract_editorial() {
    let t = Proof::new().await;
    let seed = t.seed(false).await;
    let (topic_ref, row) = topic(&t, ORAL).await;
    let (related, _) = topic(&t, MATH).await;
    let rev = &row["revision"];
    let before = t.ledger().await;
    let path = format!("topics/{topic_ref}");
    member_actions(&t, &path, rev).await;
    let mut proposal = json!({"revision":rev,"question":"谁接手辅导会影响下一次取样吗？","claim":"先核实作业时段",
        "conditions":"家校反馈不一致","sample_range":"本周两个家庭的记录","alternative":"作业本身难度不同",
        "discriminator":"同一题、同一观察者","next_check":"下一次直接见证","evidence_ref":seed.first});
    call(
        &t,
        &t.reader,
        "POST",
        &format!("{path}/questions"),
        proposal.clone(),
        422,
    )
    .await;
    proposal["evidence_ref"] = json!(seed.second);
    let q = call(
        &t,
        &t.reader,
        "POST",
        &format!("{path}/questions"),
        proposal,
        200,
    )
    .await;
    let key = format!("questions/{}", q["question_ref"].as_str().unwrap());
    let coverage = format!("{key}/coverage");
    let decision = format!("{key}/decisions");
    let data = call(&t, &t.reader, "GET", &coverage, Value::Null, 200).await;
    assert_eq!(data["can_decide"], false);
    let keep = json!({"revision":data["revision"],"action":"keep","reason":"保留原观察"});
    call(&t, &t.reader, "POST", &decision, keep.clone(), 403).await;
    let kept = call(&t, &t.owner, "POST", &decision, keep.clone(), 200).await;
    call(&t, &t.owner, "POST", &decision, keep, 409).await;
    let counter = json!({"revision":kept["revision"],"topic_ref":related,"evidence_ref":seed.first,"role":"counter"});
    let add = call(
        &t,
        &t.reader,
        "POST",
        &format!("{key}/observations"),
        counter,
        200,
    )
    .await;
    let view = call(&t, &t.owner, "GET", &coverage, Value::Null, 200).await;
    assert_eq!(view["topics"].as_array().unwrap().len(), 2);
    let linked = call(
        &t,
        &t.reader,
        "GET",
        &format!("topics/{related}"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(linked["questions"][0]["question_ref"], q["question_ref"]);
    assert_eq!(view["claim"], "先核实作业时段");
    assert!(view["suggestion"].as_str().unwrap().contains("反例"));
    let mut revision = add["revision"].clone();
    for action in ["pending", "amend", "withdraw", "amend"] {
        let mut d =
            json!({"revision":revision,"action":action,"reason":"同时更换辅导人，不能归因"});
        if action == "amend" {
            d["claim"] = json!("补充接手人和地点，保留原时段记录");
        }
        let result = call(&t, &t.owner, "POST", &decision, d, 200).await;
        revision = result["revision"].clone();
        let view = call(&t, &t.reader, "GET", &coverage, Value::Null, 200).await;
        assert_eq!(
            view["state"],
            if action == "withdraw" {
                "withdrawn"
            } else {
                "confirmed"
            }
        );
    }
    t.restrict().await;
    let now = call(&t, &t.reader, "GET", &coverage, Value::Null, 200).await;
    assert_eq!(now["state"], "needs_review");
    assert!(!now.to_string().contains(FIRST));
    assert!(!now.to_string().contains("补充接手人"));
    assert_eq!(now["history"].as_array().unwrap().len(), 5);
    assert_eq!(t.ledger().await["model"], before["model"]);
    call(&t, &t.restricted, "GET", &coverage, Value::Null, 404).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "built Web and isolated PostgreSQL, synthetic observations only"]
async fn browser_topic_walkthrough() {
    assert_eq!(std::env::var("WEB_APP_BROWSER_PROOF").as_deref(), Ok("1"));
    let t = Proof::new().await;
    let seed = t.seed(true).await;
    materials::seed_with(&t, "second", SECOND, ORAL, false, seed.second).await;
    let app = t.app.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let before = t.ledger().await;
    let output = tokio::process::Command::new(std::env::var("WEB_APP_PROOF_NODE").unwrap())
        .arg(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../web/test/e2e/insights-topics-real-chain.mjs"),
        )
        .env("INSIGHTS_TEST_URL", origin)
        .env("INSIGHTS_DOMAIN", t.domain.to_string())
        .env("INSIGHTS_PROFILE", t.profile.to_string())
        .env("INSIGHTS_READER", &t.reader)
        .env("INSIGHTS_OWNER", &t.owner)
        .kill_on_drop(true)
        .status()
        .await
        .unwrap();
    server.abort();
    assert!(output.success());
    let after = t.ledger().await;
    for key in [
        "model",
        "batches",
        "receipts",
        "plans",
        "attempts",
        "registrations",
        "fulfillment",
    ] {
        assert_eq!(before[key], after[key]);
    }
}

async fn member_actions(t: &Proof, path: &str, rev: &Value) {
    let mark = format!("{path}/bookmark?revision={}", rev.as_str().unwrap());
    call(
        t,
        &t.reader,
        "PUT",
        &format!("{path}/bookmark?revision=invalid"),
        Value::Null,
        409,
    )
    .await;
    call(t, &t.reader, "PUT", &mark, Value::Null, 200).await;
    assert_eq!(
        call(t, &t.owner, "GET", path, Value::Null, 200).await["bookmarked"],
        false
    );
    assert_eq!(
        call(t, &t.reader, "GET", path, Value::Null, 200).await["bookmarked"],
        true
    );
    call(t, &t.reader, "DELETE", &mark, Value::Null, 200).await;
    let f = json!({"revision":rev,"kind":"mixed_people","reason":"两户材料需要分开"});
    let receipt = call(
        t,
        &t.reader,
        "POST",
        &format!("{path}/feedback"),
        f.clone(),
        200,
    )
    .await;
    assert_eq!(
        receipt,
        call(t, &t.reader, "POST", &format!("{path}/feedback"), f, 200).await
    );
    assert_eq!(
        call(t, &t.owner, "GET", path, Value::Null, 200).await["feedback"][0]["kind"],
        "mixed_people"
    );
    assert!(
        call(t, &t.reader, "GET", path, Value::Null, 200)
            .await
            .get("feedback")
            .is_none()
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL, existing policy command, no dispatch"]
async fn research_contract_policy_preview() {
    let t = Proof::new().await;
    let path = format!("domains/{}/research-policy", t.domain);
    call(&t, &t.reader, "GET", &path, Value::Null, 403).await;
    let before = call(&t, &t.owner, "GET", &path, Value::Null, 200).await;
    assert!(before["purpose"].is_null() && before["read_enabled"].is_null());
    let change = json!({"previous_policy_ref":null,"preview":before["preview"],"read_enabled":true,
        "purpose":"operating","reason":"限定在当前领域只读"});
    call(&t, &t.reader, "PUT", &path, change.clone(), 403).await;
    let mut invalid = change.clone();
    invalid["dispatch_enabled"] = json!(true);
    call(&t, &t.owner, "PUT", &path, invalid, 422).await;
    let policy = call(&t, &t.owner, "PUT", &path, change.clone(), 200).await;
    assert_eq!(policy["revision"], 1);
    assert_eq!(policy["impact"]["profiles"], "1");
    assert_eq!(policy["dispatch_enabled"], false);
    assert_eq!(policy["impact"]["enabled_scope"], false);
    call(&t, &t.owner, "PUT", &path, change, 409).await;
    let close = json!({"previous_policy_ref":policy["policy_ref"],"preview":policy["preview"],
        "read_enabled":false,"purpose":"disabled","reason":"停用复核"});
    let result = call(&t, &t.owner, "PUT", &path, close, 200).await;
    assert_eq!(result["purpose"], "disabled");
    assert_eq!(result["revision"], 2);
    assert_eq!(t.ledger().await["model"], 0);
}
