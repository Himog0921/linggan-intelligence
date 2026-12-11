use super::*;

struct Case {
    db: Database,
    router: Router,
    first: Uuid,
    queued: Uuid,
    domain_path: String,
}

impl Case {
    async fn new() -> Self {
        let db = isolated_proof_schema(
            &std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").unwrap(),
            "opportunity_v2_commands_http",
            FULL_MIGRATIONS,
        )
        .await
        .unwrap();
        fixture::build(&db).await.unwrap();
        let mut tx = db.pool().begin().await.unwrap();
        sqlx::raw_sql(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/intelligence/src/opportunity/v2_refresh/seed.sql"
        )))
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let problem: Uuid = sqlx::query_scalar("SELECT md5('v2-problem:1')::uuid")
            .fetch_one(db.pool())
            .await
            .unwrap();
        publish_snapshot(&db, problem).await;
        let router = app(true, Some(&db));
        let domain_path = format!("{BASE}/domains/{DOMAIN}");
        assert_current_picked(&router, &db, &format!("{domain_path}/weeks/current")).await;
        let (first,queued):(Uuid,Uuid)=sqlx::query_as(
            "INSERT INTO linggan_opportunity_v2_decision
              (decision_ref,request_ref,domain_ref,problem_ref,week,result,matched_rule,
               policy_version,actor_type,rank_position,works,why_facts)
             SELECT gen_random_uuid(),gen_random_uuid(),domain_ref,md5('v2-problem:2')::uuid,
                    week,'queued','fixture',policy_version,'system',2,works,
                    jsonb_set(jsonb_set(why_facts,'{rank,position}','2'),'{rank,inQueue}','true')
             FROM linggan_opportunity_v2_decision WHERE week=date_trunc('week',now() AT TIME ZONE 'Asia/Shanghai')::date
               AND result='picked'
             RETURNING (SELECT decision_ref FROM linggan_opportunity_v2_decision
                         WHERE result='picked' AND week=date_trunc('week',now() AT TIME ZONE 'Asia/Shanghai')::date),
                       problem_ref",
        ).fetch_one(db.pool()).await.unwrap();
        Self {
            db,
            router,
            first,
            queued,
            domain_path,
        }
    }

    async fn week(&self) -> Value {
        ok(&self.router, &format!("{}/weeks/current", self.domain_path)).await
    }

    async fn get_as(&self, uri: &str, cookie: &str) -> (StatusCode, Value) {
        let request = Request::builder()
            .method("GET")
            .uri(uri)
            .header("Host", "127.0.0.1:3001")
            .header("Cookie", format!("linggan_ops_session={cookie}"))
            .body(Body::empty())
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn post(&self, path: &str, cookie: Option<&str>, payload: Value) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method("POST")
            .uri(format!("{BASE}{path}"))
            .header("Host", "127.0.0.1:3001")
            .header("Content-Type", "application/json");
        if let Some(cookie) = cookie {
            request = request.header("Cookie", format!("linggan_ops_session={cookie}"));
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::from(payload.to_string())).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn member(&self, name: &str) -> (Uuid, String) {
        let member = Uuid::new_v4();
        let cookie = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
             VALUES($1,$2,$3,'operator','active','fixture-no-login',now())",
        ).bind(member).bind(format!("{member}@test.invalid")).bind(name).execute(self.db.pool()).await.unwrap();
        sqlx::query(
            "INSERT INTO linggan_ops_session(session_ref,member_ref,token_sha256,expires_at)
             VALUES(gen_random_uuid(),$1,sha256(convert_to($2,'UTF8')),now()+interval '1 day')",
        )
        .bind(member)
        .bind(&cookie)
        .execute(self.db.pool())
        .await
        .unwrap();
        (member, cookie)
    }
}

#[tokio::test]
#[ignore = "owned PostgreSQL proof database uses synthetic operator sessions"]
async fn command_receipts_match_week_and_serialize_writes() {
    let case = Case::new().await;
    let (actor, cookie) = assert_claim(&case).await;
    let backfill = assert_correct_and_undo(&case, &cookie).await;
    assert_eq!(
        case.week().await["queue"][0]["problemRef"],
        json!(case.queued)
    );
    assert_ne!(backfill, json!(case.first));
    assert_nested_backfills_return_with_the_original_slot(&case, &cookie).await;
    assert_revoked_merge_hides_old_display_source(&case, &cookie).await;
    assert_dispute_and_q59(&case, actor, &cookie).await;
    let replacement = assert_backfill_skips_demoted_problem(&case, &cookie).await;
    assert_publication_restore_is_serialized(&case, &cookie, &replacement).await;
}

async fn assert_claim(case: &Case) -> (Uuid, String) {
    let (one, first) = case.member("Operator A").await;
    let (two, second) = case.member("Operator B").await;
    let (_three, third) = case.member("Operator C").await;
    let path = format!("/picks/{}/claim", case.first);
    let body_one = json!({"requestRef":Uuid::new_v4()});
    let body_two = json!({"requestRef":Uuid::new_v4()});
    assert_eq!(
        case.post(&path, None, body_one.clone()).await.0,
        StatusCode::UNAUTHORIZED
    );
    // Different members may claim the same opportunity card concurrently and each gets
    // their own editable creation draft linked to the shared opportunity idea box.
    let (a, b) = tokio::join!(
        case.post(&path, Some(&first), body_one.clone()),
        case.post(&path, Some(&second), body_two.clone())
    );
    assert_eq!(a.0, StatusCode::OK, "{}", a.1);
    assert_eq!(b.0, StatusCode::OK, "{}", b.1);
    let idea_a = a.1["pick"]["draft"]["creationIdeaRef"].as_str().unwrap();
    let idea_b = b.1["pick"]["draft"]["creationIdeaRef"].as_str().unwrap();
    assert_eq!(idea_a, idea_b);
    let work_a = a.1["pick"]["draft"]["creationWorkRef"].as_str().unwrap();
    let work_b = b.1["pick"]["draft"]["creationWorkRef"].as_str().unwrap();
    assert_ne!(work_a, work_b, "each claiming member gets a separate draft");

    let (status_a, week_a) = case
        .get_as(&format!("{}/weeks/current", case.domain_path), &first)
        .await;
    assert_eq!(status_a, StatusCode::OK);
    assert_eq!(week_a["picks"][0]["status"], "writing");
    assert_eq!(week_a["picks"][0]["claimedByMe"], true);
    assert_eq!(week_a["picks"][0]["actions"], json!(["open_draft", "mark_wrong"]));
    assert_eq!(week_a["picks"][0]["draft"]["creationWorkRef"], work_a);
    let owners_a: Vec<&str> = week_a["picks"][0]["owners"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["memberRef"].as_str().unwrap())
        .collect();
    assert_eq!(owners_a.len(), 2);
    assert!(owners_a.contains(&one.to_string().as_str()));
    assert!(owners_a.contains(&two.to_string().as_str()));

    let (status_b, week_b) = case
        .get_as(&format!("{}/weeks/current", case.domain_path), &second)
        .await;
    assert_eq!(status_b, StatusCode::OK);
    assert_eq!(week_b["picks"][0]["claimedByMe"], true);
    assert_eq!(week_b["picks"][0]["actions"], json!(["open_draft", "mark_wrong"]));
    assert_eq!(week_b["picks"][0]["draft"]["creationWorkRef"], work_b);

    // A third member who has not claimed yet still sees "claim" alongside existing owners.
    let (status_c, week_c) = case
        .get_as(&format!("{}/weeks/current", case.domain_path), &third)
        .await;
    assert_eq!(status_c, StatusCode::OK);
    assert_eq!(week_c["picks"][0]["status"], "writing");
    assert_eq!(week_c["picks"][0]["claimedByMe"], false);
    assert_eq!(week_c["picks"][0]["actions"], json!(["claim", "mark_wrong"]));
    assert_eq!(week_c["picks"][0]["owners"].as_array().unwrap().len(), 2);

    let (detail_status, detail_a) = case
        .get_as(
            &format!(
                "{}/problems/{}?week=current",
                case.domain_path,
                week_a["picks"][0]["problemRef"].as_str().unwrap()
            ),
            &first,
        )
        .await;
    assert_eq!(detail_status, StatusCode::OK);
    assert_eq!(detail_a["pick"], week_a["picks"][0]);

    // Member A can open and edit their claimed draft while Member B sees Member A's draft read-only.
    // The initial title must not embed the revocable problem label.
    let full_app = crate::local_web::app_with_database(case.db.clone());
    let draft_path_a = format!("/api/local/ops/creation/works/{work_a}");
    let draft_a = read_member_workbench(&full_app, &draft_path_a, &first).await;
    assert_eq!(draft_a["editable"], true, "{draft_a}");
    assert_eq!(draft_a["ownership"], "mine");
    assert!(
        !draft_a["draft"]["title"]
            .as_str()
            .unwrap()
            .contains("Synthetic problem 1"),
        "claimed draft title must not copy revocable problem label: {draft_a}"
    );
    // The shared system anchor work remains read-only for ops members.
    let anchor_work = case.week().await["picks"][0]["draft"]["creationWorkRef"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(anchor_work, work_a);
    let anchor_read = read_member_workbench(
        &full_app,
        &format!("/api/local/ops/creation/works/{anchor_work}"),
        &first,
    )
    .await;
    assert_eq!(anchor_read["editable"], false);
    // Members cannot forge ideaRef on create or save.
    let forged_create = full_app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/local/ops/creation/works")
                .header("Host", "127.0.0.1:3001")
                .header("Content-Type", "application/json")
                .header("Cookie", format!("linggan_ops_session={first}"))
                .body(Body::from(
                    json!({
                        "requestId": Uuid::new_v4(),
                        "domainRef": DOMAIN,
                        "document": linggan_intelligence::content_workbench::WorkDocument {
                            title: "伪造 idea".into(),
                            idea_ref: Some(Uuid::parse_str(idea_a).unwrap()),
                            ..Default::default()
                        },
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forged_create.status(), StatusCode::BAD_REQUEST);
    let forged_save = full_app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&draft_path_a)
                .header("Host", "127.0.0.1:3001")
                .header("Content-Type", "application/json")
                .header("Cookie", format!("linggan_ops_session={first}"))
                .body(Body::from(
                    json!({
                        "requestId": Uuid::new_v4(),
                        "expectedRevision": draft_a["revisionId"],
                        "document": linggan_intelligence::content_workbench::WorkDocument {
                            title: "篡改 idea".into(),
                            idea_ref: Some(Uuid::new_v4()),
                            ..Default::default()
                        },
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forged_save.status(), StatusCode::BAD_REQUEST);
    let member_doc = linggan_intelligence::content_workbench::WorkDocument {
        title: "成员 A 改写标题".into(),
        paragraphs: vec![linggan_intelligence::content_workbench::Paragraph {
            id: Uuid::new_v4(),
            text: "成员 A 独立草稿正文".into(),
        }],
        tags: vec!["测试".into()],
        ..Default::default()
    };
    let save_req = json!({
        "requestId": Uuid::new_v4(),
        "expectedRevision": draft_a["revisionId"],
        "document": member_doc,
    });
    let save_a_resp = full_app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&draft_path_a)
                .header("Host", "127.0.0.1:3001")
                .header("Content-Type", "application/json")
                .header("Cookie", format!("linggan_ops_session={first}"))
                .body(Body::from(save_req.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let save_a_status = save_a_resp.status();
    let save_a: Value =
        serde_json::from_slice(&to_bytes(save_a_resp.into_body(), 1 << 20).await.unwrap()).unwrap();
    assert_eq!(save_a_status, StatusCode::OK, "{save_a}");
    assert_eq!(save_a["outcome"], "accepted");
    let saved_idea: Option<String> = sqlx::query_scalar(
        "SELECT r.document->>'ideaRef' FROM linggan_creation_work w
         JOIN linggan_creation_revision r ON r.revision_ref=w.current_revision_ref
         WHERE w.work_ref=$1",
    )
    .bind(Uuid::parse_str(work_a).unwrap())
    .fetch_one(case.db.pool())
    .await
    .unwrap();
    assert_eq!(
        saved_idea.as_deref(),
        Some(idea_a),
        "member save must preserve opportunity ideaRef"
    );

    let draft_b_of_a = read_member_workbench(&full_app, &draft_path_a, &second).await;
    assert_eq!(draft_b_of_a["editable"], false);
    assert_eq!(draft_b_of_a["ownership"], "team");
    let forbid_b_resp = full_app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&draft_path_a)
                .header("Host", "127.0.0.1:3001")
                .header("Content-Type", "application/json")
                .header("Cookie", format!("linggan_ops_session={second}"))
                .body(Body::from(
                    json!({
                        "requestId": Uuid::new_v4(),
                        "expectedRevision": save_a["revision"]["id"],
                        "document": linggan_intelligence::content_workbench::WorkDocument {
                            title: "越权修改".into(),
                            ..Default::default()
                        },
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbid_b_resp.status(), StatusCode::FORBIDDEN);

    let replay = case.post(&path, Some(&first), body_one.clone()).await;
    assert_same_result(&a, &replay);
    assert_eq!(replay.1["pick"], week_a["picks"][0]);
    assert_receipt_stores_only_ledger_facts(case, &replay.1).await;

    let no_op = case
        .post(&path, Some(&first), json!({"requestRef":Uuid::new_v4()}))
        .await;
    assert_eq!(no_op.0, StatusCode::OK);
    assert_eq!(no_op.1["code"], "already_claimed_by_you");
    assert!(no_op.1["decisionRef"].is_null());
    assert_eq!(no_op.1["pick"]["draft"]["creationWorkRef"], work_a);

    let (conflict, receipt) = case
        .post(
            &format!("/picks/{}/claim", Uuid::new_v4()),
            Some(&first),
            body_one,
        )
        .await;
    assert_eq!(conflict, StatusCode::CONFLICT);
    assert_eq!(receipt["code"], "request_identity_conflict");
    (one, first)
}

async fn assert_correct_and_undo(case: &Case, cookie: &str) -> Value {
    let before = case.week().await;
    let selected = &before["picks"][0];
    let idea: Uuid = serde_json::from_value(selected["draft"]["creationIdeaRef"].clone()).unwrap();
    let detail_path = format!(
        "{}/problems/{}?week=current",
        case.domain_path,
        selected["problemRef"].as_str().unwrap()
    );
    assert!(!workbench_withdrawn(case, idea, cookie).await);
    let path = format!("/picks/{}/corrections", case.first);
    let bad = case
        .post(
            &path,
            Some(cookie),
            json!({"requestRef":Uuid::new_v4(),"reason":"other","note":null}),
        )
        .await;
    assert_eq!(bad.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad.1["code"], "correction_note_required");
    let first = json!({"requestRef":Uuid::new_v4(),"reason":"other","note":"Synthetic correction"});
    let second =
        json!({"requestRef":Uuid::new_v4(),"reason":"other","note":"Synthetic correction"});
    let (a, b) = tokio::join!(
        case.post(&path, Some(cookie), first.clone()),
        case.post(&path, Some(cookie), second.clone())
    );
    let (winner, body, loser) = if a.0 == StatusCode::OK {
        (a, first, b)
    } else {
        (b, second, a)
    };
    assert_eq!(winner.0, StatusCode::OK, "{}", winner.1);
    assert_eq!(loser.0, StatusCode::CONFLICT, "{}", loser.1);
    assert_eq!(case.post(&path, Some(cookie), body).await, winner);

    let withdrawn = ok(&case.router, &detail_path).await;
    assert_eq!(withdrawn["week"], before["week"]["week"]);
    assert_eq!(withdrawn["pick"]["status"], "withdrawn");
    assert_eq!(withdrawn["pick"]["draft"], Value::Null);
    assert_eq!(withdrawn["pick"]["actions"], json!([]));
    assert_eq!(withdrawn["history"][0]["corrections"][0]["undone"], false);
    assert!(workbench_withdrawn(case, idea, cookie).await);

    let replacement = winner.1["backfill"]["pickRef"].clone();
    let week = case.week().await;
    assert_eq!(week["picks"].as_array().unwrap().len(), 1);
    assert_eq!(week["picks"][0]["pickRef"], replacement);
    assert_eq!(week["picks"][0]["backfill"], true);
    assert_eq!(
        week["picks"][0]["why"]["backfill"]["replacedPickRef"],
        json!(case.first)
    );
    assert_eq!(week["queue"], json!([]));
    assert_eq!(week["weekStats"]["backfills"], 1);
    let handled = week["handled"].as_array().unwrap();
    let correction = handled
        .iter()
        .find(|event| event["kind"] == "marked_wrong" && event["undoable"] == true)
        .expect("the week includes the correction");
    assert_eq!(correction["backfillDecisionRef"], replacement);
    assert!(
        handled
            .iter()
            .any(|event| event["kind"] == "backfilled" && event["decisionRef"] == replacement)
    );
    let undo = format!(
        "/corrections/{}/undo",
        winner.1["decisionRef"].as_str().unwrap()
    );
    let identity = json!({"requestRef":Uuid::new_v4()});
    let (a, b) = tokio::join!(
        case.post(&undo, Some(cookie), identity.clone()),
        case.post(&undo, Some(cookie), json!({"requestRef":Uuid::new_v4()}))
    );
    assert_eq!(
        [a.0, b.0]
            .into_iter()
            .filter(|result| *result == StatusCode::OK)
            .count(),
        1
    );
    let restored = case.week().await;
    assert_eq!(restored["picks"][0]["pickRef"], json!(case.first));
    let (restored_status, restored_as_actor) = case
        .get_as(&format!("{}/weeks/current", case.domain_path), cookie)
        .await;
    assert_eq!(restored_status, StatusCode::OK);
    let retried = case.post(&undo, Some(cookie), identity).await;
    assert_eq!(retried, a);
    let applied = if a.0 == StatusCode::OK { a } else { b };
    assert_eq!(applied.1["pick"], restored_as_actor["picks"][0]);
    assert_eq!(restored["weekStats"]["backfills"], 0);
    assert!(
        restored["handled"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["kind"] == "undone" && event["undoable"] == false)
    );
    let detail = ok(&case.router, &detail_path).await;
    assert_eq!(detail["pick"], restored["picks"][0]);
    assert_eq!(detail["history"][0]["corrections"][0]["undone"], true);
    assert!(!workbench_withdrawn(case, idea, cookie).await);
    replacement
}

async fn workbench_withdrawn(case: &Case, idea: Uuid, cookie: &str) -> bool {
    let entry =
        linggan_intelligence::content_workbench::list_idea_boxes(&case.db, DOMAIN.parse().unwrap())
            .await
            .unwrap()
            .into_iter()
            .find(|entry| entry.idea_ref == idea)
            .unwrap();
    let app = crate::local_web::app_with_database(case.db.clone());
    let query = format!("/api/local/ops/creation/works?domainRef={DOMAIN}&mine=false");
    let list = read_member_workbench(&app, &query, cookie).await;
    let work_id = json!(entry.anchor_work_id);
    let work = list["works"]
        .as_array()
        .unwrap()
        .iter()
        .find(|work| work["workId"] == work_id)
        .unwrap();
    assert_eq!(work["opportunityWithdrawn"], entry.opportunity_withdrawn);
    let path = format!("/api/local/ops/creation/works/{}", entry.anchor_work_id);
    let draft = read_member_workbench(&app, &path, cookie).await;
    assert_eq!(draft["opportunityWithdrawn"], entry.opportunity_withdrawn);
    entry.opportunity_withdrawn
}

async fn read_member_workbench(app: &Router, path: &str, cookie: &str) -> Value {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .header("Host", "127.0.0.1:3001")
                .header("Cookie", format!("linggan_ops_session={cookie}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::OK, "{path}: {json}");
    json
}

async fn assert_dispute_and_q59(case: &Case, member: Uuid, cookie: &str) {
    let path = format!("/problems/{}/supply-disputes", case.queued);
    let identity = json!({"requestRef":Uuid::new_v4(),"workRef":Uuid::new_v4(),"kind":"wrong_answer_status","note":null});
    let failed = case.post(&path, Some(cookie), identity.clone()).await;
    assert_eq!(failed.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(failed.1["code"], "dispute_target_invalid");
    assert_eq!(case.post(&path, Some(cookie), identity).await, failed);
    let claim = format!("/picks/{}/claim", case.first);
    let replay_identity = json!({"requestRef":Uuid::new_v4()});
    let before_withdrawal = case
        .post(&claim, Some(cookie), replay_identity.clone())
        .await;
    assert_eq!(before_withdrawal.0, StatusCode::OK);
    assert_ne!(before_withdrawal.1["pick"]["problem"], "来源已撤回");
    restrict_problem(&case.db, "v2-problem:1").await;
    let (page_status, page) = case
        .get_as(&format!("{}/weeks/current", case.domain_path), cookie)
        .await;
    assert_eq!(page_status, StatusCode::OK);
    assert_eq!(page["picks"][0]["problem"], "来源已撤回");
    assert_eq!(page["picks"][0]["actions"], json!([]));
    assert!(
        page["picks"][0]["owners"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["memberRef"] == json!(member)),
        "expected {member} in owners: {}",
        page["picks"][0]["owners"]
    );
    // A new member cannot claim a pick whose source problem has been withdrawn.
    let (_, late_member) = case.member("Operator D").await;
    let blocked_new_claim = case
        .post(
            &format!("/picks/{}/claim", case.first),
            Some(&late_member),
            json!({"requestRef":Uuid::new_v4()}),
        )
        .await;
    assert_eq!(blocked_new_claim.0, StatusCode::CONFLICT, "{}", blocked_new_claim.1);
    assert_eq!(blocked_new_claim.1["code"], "pick_not_claimable");

    let response = case
        .post(
            &format!("/picks/{}/claim", case.first),
            Some(cookie),
            json!({"requestRef":Uuid::new_v4()}),
        )
        .await;
    assert_eq!(response.0, StatusCode::OK);
    assert_eq!(response.1["pick"], page["picks"][0]);
    let replay = case
        .post(&claim, Some(cookie), replay_identity.clone())
        .await;
    assert_same_result(&before_withdrawal, &replay);
    assert_eq!(replay.1["pick"], page["picks"][0]);

    let later = mark_wrong(case, cookie, &case.first.to_string()).await;
    assert_eq!(later["pick"]["status"], "withdrawn");
    let repeated = case.post(&claim, Some(cookie), replay_identity).await;
    assert_same_result(&replay, &repeated);
    assert_eq!(repeated.1["pick"], later["pick"]);
    let undo = format!(
        "/corrections/{}/undo",
        later["decisionRef"].as_str().unwrap()
    );
    assert_eq!(
        case.post(&undo, Some(cookie), json!({"requestRef":Uuid::new_v4()}))
            .await
            .0,
        StatusCode::OK
    );
}

async fn assert_nested_backfills_return_with_the_original_slot(case: &Case, cookie: &str) {
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
           (decision_ref,request_ref,domain_ref,problem_ref,week,result,matched_rule,
            policy_version,actor_type,rank_position,works,why_facts)
         SELECT gen_random_uuid(),gen_random_uuid(),domain_ref,md5('v2-problem:3')::uuid,
                week,result,matched_rule,policy_version,actor_type,3,works,
                jsonb_set(why_facts,'{rank,position}','3')
         FROM linggan_opportunity_v2_decision WHERE result='queued' AND problem_ref=$1",
    )
    .bind(case.queued)
    .execute(case.db.pool())
    .await
    .unwrap();
    let root = mark_wrong(case, cookie, &case.first.to_string()).await;
    let child = mark_wrong(case, cookie, root["backfill"]["pickRef"].as_str().unwrap()).await;
    assert_eq!(
        case.week().await["picks"][0]["pickRef"],
        child["backfill"]["pickRef"]
    );
    let undone = case
        .post(
            &format!(
                "/corrections/{}/undo",
                root["decisionRef"].as_str().unwrap()
            ),
            Some(cookie),
            json!({"requestRef":Uuid::new_v4()}),
        )
        .await;
    assert_eq!(undone.0, StatusCode::OK, "{}", undone.1);
    let restored = case.week().await;
    assert_eq!(restored["picks"].as_array().unwrap().len(), 1);
    assert_eq!(restored["picks"][0]["pickRef"], json!(case.first));
    assert_eq!(restored["queue"].as_array().unwrap().len(), 2);
}

async fn mark_wrong(case: &Case, cookie: &str, pick: &str) -> Value {
    let (status, body) = case
        .post(
            &format!("/picks/{pick}/corrections"),
            Some(cookie),
            json!({"requestRef":Uuid::new_v4(),"reason":"other","note":"Synthetic correction"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn restrict_problem(db: &Database, key: &str) {
    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
         SELECT m.content_public_ref,m.comment_external_id,'synthetic'
         FROM linggan_comment_problem_definition p
         JOIN linggan_comment_research_request r ON r.request_ref=p.source_request_ref
         JOIN linggan_material_comment m ON m.material_ref=r.source_ref WHERE p.problem_ref=md5($1)::uuid",
    ).bind(key).execute(db.pool()).await.unwrap();
}

async fn assert_revoked_merge_hides_old_display_source(case: &Case, cookie: &str) {
    sqlx::raw_sql(
        "INSERT INTO linggan_comment_problem_redirect(redirect_ref,from_problem_ref,to_problem_ref,decision_invocation_ref)
         VALUES(md5('a4-redirect')::uuid,md5('v2-problem:1')::uuid,md5('v2-problem:4')::uuid,md5('v2-invocation')::uuid)",
    ).execute(case.db.pool()).await.unwrap();
    let path = format!("/picks/{}/corrections", case.first);
    let request = json!({"requestRef":Uuid::new_v4(),"reason":"other","note":"Synthetic note from the former merge"});
    let (status, receipt) = case.post(&path, Some(cookie), request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    let old_title = receipt["pick"]["problem"].as_str().unwrap();
    assert_ne!(old_title, "来源已撤回");
    assert_eq!(
        case.week().await["picks"][0]["why"]["backfill"]["replacedProblem"],
        old_title
    );
    sqlx::raw_sql(
        "INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
         VALUES(md5('a4-revoke')::uuid,'synthetic_redirect_revocation','{}','{}');
         INSERT INTO linggan_comment_problem_redirect_revocation(redirect_ref,command_ref)
         VALUES(md5('a4-redirect')::uuid,md5('a4-revoke')::uuid)",
    )
    .execute(case.db.pool())
    .await
    .unwrap();
    restrict_problem(&case.db, "v2-problem:4").await;
    let replay = case.post(&path, Some(cookie), request).await;
    assert_eq!(replay.0, StatusCode::OK);
    assert_eq!(replay.1["decisionRef"], receipt["decisionRef"]);
    assert!(!replay.1.to_string().contains(old_title));
    let week = case.week().await;
    assert_eq!(
        week["picks"][0]["why"]["backfill"]["replacedProblem"],
        "来源已撤回"
    );
    assert!(week["picks"][0]["why"]["backfill"]["note"].is_null());

    let path = format!(
        "/corrections/{}/undo",
        receipt["decisionRef"].as_str().unwrap()
    );
    assert_eq!(
        case.post(&path, Some(cookie), json!({"requestRef":Uuid::new_v4()}))
            .await
            .0,
        StatusCode::OK
    );
}

async fn assert_backfill_skips_demoted_problem(case: &Case, cookie: &str) -> String {
    let queue = case.week().await["queue"].clone();
    assert_eq!(queue[0]["problemRef"], json!(case.queued));
    let second = &queue[1]["problemRef"];
    assert!(second.is_string());
    // Remove two supporting authors while keeping the definition source visible.
    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
         SELECT content_public_ref,comment_external_id,'synthetic'
         FROM linggan_material_comment
         WHERE comment_external_id IN ('c-work-0-307','c-work-0-308')",
    )
    .execute(case.db.pool())
    .await
    .unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT state FROM linggan_comment_problem_current WHERE problem_ref=$1",
    )
    .bind(case.queued)
    .fetch_one(case.db.pool())
    .await
    .unwrap();
    assert_eq!(state, "candidate");

    let replacement = mark_wrong(case, cookie, &case.first.to_string()).await;
    assert_eq!(replacement["backfill"]["problemRef"], *second);
    assert_eq!(case.week().await["picks"][0]["problemRef"], *second);
    replacement["backfill"]["pickRef"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn assert_receipt_stores_only_ledger_facts(case: &Case, reply: &Value) {
    let request = Uuid::parse_str(reply["requestRef"].as_str().unwrap()).unwrap();
    let stored: Value = sqlx::query_scalar(
        "SELECT to_jsonb(receipt) FROM linggan_opportunity_v2_command_receipt receipt
         WHERE request_ref=$1",
    )
    .bind(request)
    .fetch_one(case.db.pool())
    .await
    .unwrap();
    let mut fields: Vec<_> = stored
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "actor_member_ref",
            "backfill_pick_ref",
            "code",
            "decision_ref",
            "effective_week",
            "http_status",
            "outcome",
            "pick_ref",
            "request_fingerprint",
            "request_ref",
            "shortfall",
        ]
    );
    assert_eq!(stored["actor_member_ref"], reply["actor"]["memberRef"]);
    assert_eq!(stored["decision_ref"], reply["decisionRef"]);
    assert_eq!(stored["pick_ref"], reply["pick"]["pickRef"]);
}

fn assert_same_result(first: &(StatusCode, Value), replay: &(StatusCode, Value)) {
    assert_eq!(replay.0, first.0);
    for field in ["outcome", "code", "decisionRef", "shortfall"] {
        assert_eq!(first.1[field], replay.1[field], "{field}");
    }
}

async fn assert_publication_restore_is_serialized(case: &Case, cookie: &str, pick: &str) {
    sqlx::raw_sql(include_str!("commands_publication_fixture.sql"))
        .execute(case.db.pool())
        .await
        .unwrap();

    let mut restore = case.db.pool().begin().await.unwrap();
    sqlx::query(
        "UPDATE linggan_ops_publication SET native_record_state='active',native_version=3,
                     native_revoked_at=NULL,native_revoked_by_member_ref=NULL,native_revocation_reason=NULL
                 WHERE publication_ref=md5('a4-recoverable-publication')::uuid",
    )
    .execute(&mut *restore)
    .await
    .unwrap();
    let route = format!("/picks/{pick}/corrections");
    let request =
        json!({"requestRef":Uuid::new_v4(),"reason":"other","note":"Synthetic correction"});
    let blocked = case.post(&route, Some(cookie), request.clone()).await;
    assert_eq!(blocked.0, StatusCode::CONFLICT, "{}", blocked.1);
    assert_eq!(blocked.1["code"], "opportunity_command_busy");
    assert_eq!(blocked.1["outcome"], "rejected");
    let request_ref = Uuid::parse_str(request["requestRef"].as_str().unwrap()).unwrap();
    let persisted: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_opportunity_v2_command_receipt WHERE request_ref=$1)
             OR EXISTS (SELECT 1 FROM linggan_opportunity_v2_decision WHERE request_ref=$1)",
    )
    .bind(request_ref)
    .fetch_one(case.db.pool())
    .await
    .unwrap();
    assert!(!persisted);
    restore.commit().await.unwrap();

    let (status, receipt) = case.post(&route, Some(cookie), request).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(receipt["pick"]["status"], "published");
    assert_eq!(receipt["pick"]["correction"]["kind"], "recorded_wrong");
    assert!(receipt["backfill"].is_null());
    assert_eq!(case.week().await["picks"][0], receipt["pick"]);
}
