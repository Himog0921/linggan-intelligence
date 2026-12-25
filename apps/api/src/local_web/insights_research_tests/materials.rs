//! Run with the same ephemeral database/session harness as the brief contract.
use super::*;

async fn api(t: &Proof, user: &str, method: &str, suffix: &str, expected: u16) -> Value {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/insights/materials{suffix}"))
        .header(header::HOST, "127.0.0.1:3000")
        .header(header::ORIGIN, "http://127.0.0.1:3000")
        .header(header::COOKIE, user)
        .body(Body::empty())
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
    let body = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(
        status.as_u16(),
        expected,
        "{method} {suffix} {}",
        String::from_utf8_lossy(&body)
    );
    serde_json::from_slice(&body).unwrap()
}

async fn seed(t: &Proof, key: &str, quote: &str, statement: &str, counter: bool) -> (Uuid, Uuid) {
    seed_with(
        t,
        key,
        quote,
        statement,
        counter,
        t.evidence(key, quote).await,
    )
    .await
}

pub(super) async fn seed_with(
    t: &Proof,
    key: &str,
    quote: &str,
    statement: &str,
    counter: bool,
    evidence: Uuid,
) -> (Uuid, Uuid) {
    let object = Uuid::new_v4();
    let mut command = t.task(1, object, None, &[evidence]);
    command.kind = "material".into();
    command.projection = None;
    command.schema_version = "insights-reader-material.v1".into();
    command.event_key = format!("reader:{key}");
    command.business_key = command.event_key.clone();
    command.origin = "fixture".into();
    command.payload = json!({"target_key":key,"material_kind":"experience","source_refs":[evidence],"segments":[{"fragment_key":"statement","sequence":1,"evidence_ref":evidence}],
 "statement":statement,"action":"写答案","scene":"作业","outcome":null,"relation_state":"separate",
 "fragments":[{"fragment_key":"statement","text":statement,"claim_kind":"reader_report"},
 {"fragment_key":"quote","text":quote,"claim_kind":"source_claim"}]});
    command.dependencies = ["statement", "quote"]
        .into_iter()
        .map(|key| Dependency {
            fragment_key: key.into(),
            group_key: "required".into(),
            evidence_ref: Some(evidence),
            upstream_revision_ref: None,
            role: "support".into(),
            use_kind: "quote".into(),
        })
        .collect();
    if counter {
        command.dependencies.push(Dependency {
            fragment_key: "statement".into(),
            group_key: "required".into(),
            evidence_ref: Some(evidence),
            upstream_revision_ref: None,
            role: "counter".into(),
            use_kind: "quote".into(),
        });
    }
    let version = accepted(write::accept_revision(&t.db, &command).await.unwrap());
    let mut task = t.task(
        if counter { 1 } else { 2 },
        Uuid::new_v4(),
        None,
        &[evidence],
    );
    task.event_key = format!("reader-decision:{key}");
    task.projection = None;
    task.business_key = format!("reader:decision:{key}");
    task.schema_version = "insights-reader-task.v1".into();
    task.origin = "fixture".into();
    task.payload["target_key"] = json!(key);
    task.payload["material_ref"] = json!(object);
    task.payload["comparison"] = json!({"state":"distinct"});
    task.payload["next_action"] = json!("补齐原件");
    task.payload["editorial_use"] = json!("保留记录并列观察");
    task.payload["limits"] = json!(["不代表长期趋势"]);
    accepted(write::accept_revision(&t.db, &task).await.unwrap());
    (object, version)
}

#[tokio::test]
#[ignore = "isolated PostgreSQL, two synthetic comments and real member sessions"]
async fn research_contract_materials() {
    let t = Proof::new().await;
    let policy = t.policy(None).await;
    let (id, rev) = seed(&t, "first", FIRST, MATH, true).await;
    let (other, other_rev) = seed(&t, "second", SECOND, ORAL, false).await;
    let profile = format!("?profile_ref={}&domain_ref={}", t.profile, t.domain);
    let data = api(&t, &t.reader, "GET", &profile, 200).await;
    assert_eq!(data["items"].as_array().unwrap().len(), 2, "{data}");
    assert_eq!(data["coverage"]["usable"], 2);
    assert_eq!(data["coverage"]["recognizable_readers"], 2);
    assert_eq!(data["coverage"]["reviewed"], Value::Null);
    let one = api(&t, &t.reader, "GET", "?limit=1", 200).await;
    let cursor = one["next_cursor"].as_str().unwrap();
    let encoded = cursor
        .bytes()
        .map(|b| format!("%{b:02X}"))
        .collect::<String>();
    let page = format!("?limit=1&cursor={encoded}");
    let two = api(&t, &t.reader, "GET", &page, 200).await;
    assert_ne!(
        one["items"][0]["material_ref"],
        two["items"][0]["material_ref"]
    );
    assert!(two["next_cursor"].is_null());
    api(&t, &t.reader, "GET", &format!("{page}&counter=true"), 409).await;
    api(&t, &t.owner, "GET", &page, 409).await;
    for (field, query, n) in [
        ("quote", "理科", 1),
        ("action", "写答案", 2),
        ("scene", "作业", 2),
        ("topic", "沟通", 1),
        ("work", "长大", 2),
        ("quote", "沟通", 0),
    ] {
        let q = query
            .bytes()
            .map(|b| format!("%{b:02X}"))
            .collect::<String>();
        let hits = api(&t, &t.reader, "GET", &format!("?field={field}&q={q}"), 200).await;
        assert_eq!(hits["items"].as_array().unwrap().len(), n, "{field}");
    }
    let detail = format!("/{id}?revision_ref={rev}");
    let star = format!("/{id}/bookmark?revision_ref={rev}");
    let old = format!("/{id}?revision_ref={other_rev}");
    let row = api(&t, &t.reader, "GET", &detail, 200).await;
    assert_eq!(row["quotes"][0]["quote"], FIRST);
    assert_eq!(row["uses"][0]["decision"], MATH);
    assert_eq!(row["uses"][0]["editorial_use"], "保留记录并列观察");
    assert!(!row.to_string().contains(ORAL));
    assert!(row["outcome"].is_null());
    assert!(row.get("speaker_key").is_none());
    api(&t, &t.reader, "GET", &old, 409).await;
    api(&t, &t.outsider, "GET", &old, 404).await;
    api(&t, &t.restricted, "GET", &detail, 404).await;
    api(&t, &t.outsider, "PUT", &star, 404).await;
    for verb in ["PUT", "PUT", "DELETE", "PUT"] {
        assert_eq!(
            api(&t, &t.reader, verb, &star, 200).await["bookmarked"],
            verb == "PUT"
        );
    }
    assert_eq!(
        api(&t, &t.owner, "GET", "?bookmarked=true", 200).await["items"],
        json!([])
    );
    assert_eq!(
        api(&t, &t.reader, "GET", "?counter=true&bookmarked=true", 200).await["items"][0]["material_ref"],
        json!(id)
    );
    t.restrict().await;
    for url in [&detail, &old] {
        api(&t, &t.reader, "GET", url, 404).await;
    }
    api(&t, &t.reader, "PUT", &star, 404).await;
    assert_eq!(
        api(&t, &t.reader, "GET", "?bookmarked=true", 200).await["items"],
        json!([])
    );
    let surviving = api(&t, &t.reader, "GET", &profile, 200).await;
    assert_eq!(surviving["coverage"]["usable"], 1);
    assert_eq!(surviving["items"][0]["material_ref"], json!(other));
    assert!(!surviving.to_string().contains(FIRST));
    assert_eq!(surviving["items"][0]["uses"][0]["decision"], ORAL);
    t.policy(Some(policy)).await;
    api(
        &t,
        &t.reader,
        "GET",
        &format!("/{other}?revision_ref={other_rev}"),
        404,
    )
    .await;
}
