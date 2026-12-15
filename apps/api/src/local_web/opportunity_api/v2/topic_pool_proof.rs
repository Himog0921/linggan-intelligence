use super::*;
use linggan_intelligence::opportunity::{refresh_topic_pool_candidates, select_week_for_domain};

async fn create_member_session(db: &Database, name: &str, role: &str) -> (Uuid, String) {
    let member = Uuid::new_v4();
    let cookie = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES($1,$2,$3,$4,'active','fixture-no-login',now())",
    )
    .bind(member)
    .bind(format!("{member}@test.invalid"))
    .bind(name)
    .bind(role)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ops_session(session_ref,member_ref,token_sha256,expires_at)
         VALUES(gen_random_uuid(),$1,sha256(convert_to($2,'UTF8')),now()+interval '1 day')",
    )
    .bind(member)
    .bind(&cookie)
    .execute(db.pool())
    .await
    .unwrap();
    (member, cookie)
}

async fn send_json(
    app: &Router,
    method: &str,
    uri: &str,
    cookie: Option<&str>,
    body: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("Host", "127.0.0.1:3001");
    if let Some(cookie) = cookie {
        builder = builder.header("Cookie", format!("linggan_ops_session={cookie}"));
    }
    if body.is_some() {
        builder = builder.header("Content-Type", "application/json");
    }
    let request = builder
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_owned())))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn insert_ops_request(db: &Database, kind: &str, member: Uuid, pub_ref: Uuid) -> Uuid {
    let req = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_native_write_request
            (request_ref,command_kind,actor_member_ref,payload_sha256,outcome,record_ref,outcome_code)
         VALUES ($1,$2,$3,decode(repeat('22',32),'hex'),'accepted',$4,'saved')",
    )
    .bind(req)
    .bind(kind)
    .bind(member)
    .bind(pub_ref)
    .execute(db.pool())
    .await
    .unwrap();
    req
}

async fn seed_own_hit_publication(
    db: &Database,
    domain: Uuid,
    member: Uuid,
    views: i64,
    ctr_bps: i32,
) -> Uuid {
    let pub_ref = Uuid::new_v4();
    let content_id = "eeeeeeeeeeeeeeeeeeee0001";
    sqlx::query(
        "INSERT INTO linggan_ops_publication
            (publication_ref,source_system,source_record_id,platform,publication_url,canonical_url,
             content_id_state,platform_content_id,published_date_state,entry_source,review_status,
             native_record_state,native_version,native_publisher_member_ref,
             native_registered_by_member_ref,native_business_domain_ref,native_published_on,
             native_published_precision)
         VALUES ($1,'linggan_native',$1::text,'xhs',$2,$2,'parsed_publication_url',$3,
                 'as_recorded','linggan_ops_manual','confirmed','active',1,$4,$4,$5,'2026-11-05','day')",
    )
    .bind(pub_ref)
    .bind(format!("https://www.xiaohongshu.com/explore/{content_id}"))
    .bind(content_id)
    .bind(member)
    .bind(domain)
    .execute(db.pool())
    .await
    .unwrap();

    let title_req = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_native_write_request
            (request_ref,command_kind,actor_member_ref,payload_sha256,outcome,record_ref,resulting_version,outcome_code)
         VALUES ($1,'publication_create',$2,decode(repeat('11',32),'hex'),'accepted',$3,1,'saved')",
    )
    .bind(title_req)
    .bind(member)
    .bind(pub_ref)
    .execute(db.pool())
    .await
    .unwrap();

    for (field, text) in [
        ("title", "凌晨三点醒来睡不着：3步神经放松法"),
        ("body", "深度拆解睡眠焦虑的生理机制与实操步骤。"),
    ] {
        sqlx::query(
            "INSERT INTO linggan_ops_publication_field_adoption
                (adoption_ref,publication_ref,publication_version,field_name,disposition,source_kind,
                 source_request_ref,value_text,observed_at)
             VALUES (gen_random_uuid(),$1,1,$2,'adopted','native_registration',$3,$4,'2026-11-05T08:00:00Z')",
        )
        .bind(pub_ref)
        .bind(field)
        .bind(title_req)
        .bind(text)
        .execute(db.pool())
        .await
        .unwrap();
    }

    let view_req = insert_ops_request(db, "view_report_record", member, pub_ref).await;
    sqlx::query(
        "INSERT INTO linggan_ops_view_report
            (report_ref,publication_ref,report_kind,view_count,source_kind,
             reported_by_member_ref,request_ref,as_of)
         VALUES (gen_random_uuid(),$1,'value',$2,'linggan_ops_manual',$3,$4,now())",
    )
    .bind(pub_ref)
    .bind(views)
    .bind(member)
    .bind(view_req)
    .execute(db.pool())
    .await
    .unwrap();

    let ctr_req = insert_ops_request(db, "cover_click_rate_record", member, pub_ref).await;
    sqlx::query(
        "INSERT INTO linggan_ops_cover_click_rate_report
            (publication_ref,rate_bps,reported_by_member_ref,request_ref)
         VALUES ($1,$2,$3,$4)",
    )
    .bind(pub_ref)
    .bind(ctr_bps)
    .bind(member)
    .bind(ctr_req)
    .execute(db.pool())
    .await
    .unwrap();

    pub_ref
}

async fn seed_external_hit_work(db: &Database, domain: Uuid, package_ref: Uuid) -> Uuid {
    let public_ref = Uuid::new_v4();
    let record_ordinal = 950;
    sqlx::query(
        "INSERT INTO linggan_runtime_record_disposition
            (package_ref,record_ordinal,disposition,reason)
         VALUES ($1,$2,'accepted_for_library_content','synthetic')",
    )
    .bind(package_ref)
    .bind(record_ordinal)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_content
            (platform,content_external_id,public_ref,first_package_ref)
         VALUES ('xhs','ffffffffffffffffffff0001',$1,$2)",
    )
    .bind(public_ref)
    .bind(package_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_domain_usage
            (usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref,use_kind)
         VALUES (gen_random_uuid(),$1,$2,'primary','legacy_domain_migration',$3,'domain_research')",
    )
    .bind(public_ref)
    .bind(domain)
    .bind(package_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_content_detail
            (material_ref,content_public_ref,package_ref,record_ordinal,observed_at,
             title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,
             published_at_source_text,published_at_source_text_state,searchable_text,
             like_count,like_count_state,comment_count,comment_count_state,created_at)
         VALUES (gen_random_uuid(),$1,$2,$3,'2026-11-08T10:00:00Z',
                 '褪黑素吃多久会失效？神经科医生实话实说','KNOWN',
                 '很多人把褪黑素当安眠药吃，其实它只调节节律。','KNOWN',
                 '睡眠科普林医生','KNOWN','2026-11-08','KNOWN',
                 '褪黑素吃多久会失效？神经科医生实话实说',
                 1400,'KNOWN',260,'KNOWN','2026-11-08T10:00:00Z')",
    )
    .bind(public_ref)
    .bind(package_ref)
    .bind(record_ordinal)
    .execute(db.pool())
    .await
    .unwrap();
    public_ref
}

async fn assert_policy_rbac(
    router: &Router,
    domain_uri: &str,
    op_cookie: &str,
    admin_cookie: &str,
) {
    let (s, e) = send_json(router, "GET", &format!("{domain_uri}/policy"), None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "{e}");
    let (s, e) = send_json(
        router,
        "GET",
        &format!("{domain_uri}/policy"),
        Some(op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{e}");
    assert_eq!(e["code"], "ops_auth_forbidden");

    let valid_policy = json!({
        "weeklyQuota": 10,
        "ownHitPct": 50,
        "externalHitPct": 30,
        "commentProblemPct": 20,
        "ownHitMinViews": 5000,
        "externalHitMinLikes": 500,
        "cooldownWeeks": 4,
        "fallbackOrder": ["external_hit", "comment_problem", "own_hit"]
    })
    .to_string();
    let (s, e) = send_json(
        router,
        "PUT",
        &format!("{domain_uri}/policy"),
        Some(op_cookie),
        Some(&valid_policy),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{e}");

    let bad_policy = json!({
        "weeklyQuota": 10,
        "ownHitPct": 60,
        "externalHitPct": 30,
        "commentProblemPct": 20,
        "ownHitMinViews": 5000,
        "externalHitMinLikes": 500,
        "cooldownWeeks": 4,
        "fallbackOrder": ["external_hit", "comment_problem", "own_hit"]
    })
    .to_string();
    let (s, e) = send_json(
        router,
        "PUT",
        &format!("{domain_uri}/policy"),
        Some(admin_cookie),
        Some(&bad_policy),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    assert_eq!(e["code"], "policy_invalid");

    let (s, saved_policy) = send_json(
        router,
        "PUT",
        &format!("{domain_uri}/policy"),
        Some(admin_cookie),
        Some(&valid_policy),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{saved_policy}");
    assert_eq!(saved_policy["policy"]["version"], 1);
    assert!(matches!(
        saved_policy["candidateRefresh"].as_str(),
        Some("updated" | "unchanged")
    ));
    assert_eq!(saved_policy["policy"]["weeklyQuota"], 10);
}

#[tokio::test]
#[ignore = "owned isolated opportunity proof database"]
async fn multi_domain_topic_pool_item_detail_and_admin_rbac() {
    let db = isolated_proof_schema(
        &std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").unwrap(),
        "opportunity_v2_topic_pool_http",
        FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    fixture::build(&db).await.unwrap();
    let package_ref: Uuid =
        sqlx::query_scalar("SELECT package_ref FROM linggan_runtime_capture_package LIMIT 1")
            .fetch_one(db.pool())
            .await
            .unwrap();

    // Create a secondary active domain (non-ADHD) to prove multi-domain unlock.
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain(domain_ref,name,status) VALUES($1,'睡眠健康','active')")
        .bind(domain)
        .execute(db.pool())
        .await
        .unwrap();

    let (admin_ref, admin_cookie) = create_member_session(&db, "管理员甲", "admin").await;
    let (_op_ref, op_cookie) = create_member_session(&db, "运营乙", "operator").await;

    let router = app(true, Some(&db));
    let domain_uri = format!("{BASE}/domains/{domain}");

    // 1. Secondary domain weeks/current works (not restricted to ADHD).
    let (status, empty_week) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/weeks/current"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{empty_week}");
    assert_eq!(empty_week["domain"]["domainRef"], json!(domain));
    assert_eq!(empty_week["policy"]["weeklyQuota"], 20);

    // 2. Policy RBAC & validation.
    assert_policy_rbac(&router, &domain_uri, &op_cookie, &admin_cookie).await;

    // 3. Manual seeds RBAC + URL scheme validation + create.
    let seed_payload = json!({
        "title": "梅雨季入睡难应急指南",
        "angle": "从湿度与体感温度切入",
        "referenceUrl": "https://example.com/sleep-guide",
        "note": "运营周会临时加塞"
    })
    .to_string();
    let (s, e) = send_json(
        &router,
        "POST",
        &format!("{domain_uri}/manual-seeds"),
        Some(&op_cookie),
        Some(&seed_payload),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{e}");

    let xss_seed = json!({
        "title": "危险链接测试",
        "referenceUrl": "javascript:alert(1)"
    })
    .to_string();
    let (s, e) = send_json(
        &router,
        "POST",
        &format!("{domain_uri}/manual-seeds"),
        Some(&admin_cookie),
        Some(&xss_seed),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    assert_eq!(e["code"], "manual_seed_invalid");

    let (s, created_seed) = send_json(
        &router,
        "POST",
        &format!("{domain_uri}/manual-seeds"),
        Some(&admin_cookie),
        Some(&seed_payload),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{created_seed}");
    assert_eq!(created_seed["candidateRefresh"], "updated");
    assert_eq!(created_seed["placement"], "candidate");
    let seed_ref = created_seed["item"]["seedRef"].as_str().unwrap().to_owned();

    // 4. Seed own_hit + external_hit, refresh pool, select current week.
    let pub_ref = seed_own_hit_publication(&db, domain, admin_ref, 12_500, 1420).await;
    let work_ref = seed_external_hit_work(&db, domain, package_ref).await;
    refresh_topic_pool_candidates(&db, domain).await.unwrap();
    assert!(select_week_for_domain(&db, domain).await.unwrap());

    // 5. Verify weeks/current includes all 3 multi-source items & truthful bucketSummary.
    let (s, week_page) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/weeks/current"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{week_page}");
    assert_eq!(week_page["picks"].as_array().unwrap().len(), 3);
    assert_eq!(week_page["weekStats"]["bySource"]["ownHit"], 1);
    assert_eq!(week_page["weekStats"]["bySource"]["externalHit"], 1);
    assert_eq!(week_page["weekStats"]["bySource"]["manualSeed"], 1);
    assert_eq!(week_page["bucketSummary"]["directPicked"]["ownHit"], 1);

    // A current-week seed submitted after selection must be claimable without rerunning the draw.
    let late_seed = json!({"title":"周中补题", "priorityWeek":week_page["week"]["week"]});
    let (s, added) = send_json(
        &router,
        "POST",
        &format!("{domain_uri}/manual-seeds"),
        Some(&admin_cookie),
        Some(&late_seed.to_string()),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{added}");
    let (s, revised) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/weeks/current"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(revised["weekStats"]["validPicks"], 4);
    assert_eq!(added["placement"], "current_week");
    assert_eq!(revised["weekStats"]["quota"], 10);
    assert_eq!(revised["week"]["pickedAt"], week_page["week"]["pickedAt"]);
    assert_eq!(revised["picks"][3]["sourceRef"], added["item"]["seedRef"]);
    assert_eq!(revised["picks"][3]["status"], "awaiting_claim");
    assert!(revised["picks"][3]["draft"]["creationIdeaRef"].is_string());

    // 6. Verify unified /items/{source_kind}/{source_ref} for own_hit, external_hit, manual_seed.
    let (s, own_detail) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/items/own_hit/{pub_ref}"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{own_detail}");
    assert_eq!(own_detail["sourceKind"], "own_hit");
    assert_eq!(own_detail["detail"]["views"], 12_500);
    assert_eq!(own_detail["detail"]["coverClickRate"], 14.2);
    assert!(own_detail["pick"]["pickRef"].is_string());

    let (s, ext_detail) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/items/external_hit/{work_ref}"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{ext_detail}");
    assert_eq!(ext_detail["sourceKind"], "external_hit");
    assert_eq!(ext_detail["detail"]["likes"], 1400);
    assert_eq!(ext_detail["detail"]["comments"], 260);
    assert_eq!(ext_detail["detail"]["creatorName"], "睡眠科普林医生");

    let (s, seed_detail) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/items/manual_seed/{seed_ref}"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{seed_detail}");
    assert_eq!(seed_detail["sourceKind"], "manual_seed");
    assert_eq!(seed_detail["detail"]["angle"], "从湿度与体感温度切入");

    // 6b. Cross-domain isolation: domain's items cannot be read under another domain's URL.
    let other_domain_uri = format!("{BASE}/domains/{DOMAIN}");
    for (kind, id) in [
        ("own_hit", pub_ref.to_string()),
        ("external_hit", work_ref.to_string()),
        ("manual_seed", seed_ref.clone()),
    ] {
        let (s, e) = send_json(
            &router,
            "GET",
            &format!("{other_domain_uri}/items/{kind}/{id}"),
            Some(&op_cookie),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{kind}/{id}: {e}");
        assert_eq!(e["code"], "problem_not_found");
    }

    // 6c. Pool membership guard: an active domain work not in candidate pool or decisions returns 404.
    let unpooled_work = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason)
         VALUES ($1,951,'accepted_for_library_content','synthetic')",
    )
    .bind(package_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_content(platform,content_external_id,public_ref,first_package_ref)
         VALUES ('xhs','ffffffffffffffffffff0002',$1,$2)",
    )
    .bind(unpooled_work)
    .bind(package_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_domain_usage
            (usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref,use_kind)
         VALUES (gen_random_uuid(),$1,$2,'primary','legacy_domain_migration',$3,'domain_research')",
    )
    .bind(unpooled_work)
    .bind(domain)
    .bind(package_ref)
    .execute(db.pool())
    .await
    .unwrap();
    let (s, e) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/items/external_hit/{unpooled_work}"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{e}");
    assert_eq!(e["code"], "problem_not_found");

    // 6d. Claim and correct multi-source picks on secondary domain via HTTP commands.
    let own_pick_ref = own_detail["pick"]["pickRef"].as_str().unwrap();
    let (s, claim_res) = send_json(
        &router,
        "POST",
        &format!("{BASE}/picks/{own_pick_ref}/claim"),
        Some(&op_cookie),
        Some(&json!({ "requestRef": Uuid::new_v4() }).to_string()),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{claim_res}");
    assert_eq!(claim_res["pick"]["claimedByMe"], true);

    // Fill six vacancies, then append two extra seats. The original draw and claim survive replay.
    for number in 5..=12 {
        let payload =
            json!({"title":format!("临时加塞 {number}"), "priorityWeek":week_page["week"]["week"]});
        let (s, item) = send_json(
            &router,
            "POST",
            &format!("{domain_uri}/manual-seeds"),
            Some(&admin_cookie),
            Some(&payload.to_string()),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{item}");
        assert_eq!(
            item["placement"],
            if number <= 10 {
                "current_week"
            } else {
                "extra_seat"
            }
        );
    }
    for priority in [Value::Null, json!("2099-01-05"), json!("2000-01-03")] {
        let payload = json!({"title":format!("指定日期 {priority}"), "priorityWeek":priority});
        let (s, item) = send_json(
            &router,
            "POST",
            &format!("{domain_uri}/manual-seeds"),
            Some(&admin_cookie),
            Some(&payload.to_string()),
        )
        .await;
        if priority == "2000-01-03" {
            assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(item["code"], "manual_seed_week_closed");
        } else {
            assert_eq!(s, StatusCode::CREATED, "{item}");
            assert_eq!(item["placement"], "candidate");
        }
    }
    assert!(select_week_for_domain(&db, domain).await.unwrap());
    let (s, full) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/weeks/current"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(full["weekStats"]["validPicks"], 12);
    assert_eq!(full["weekStats"]["quota"], 12);
    assert_eq!(full["weekStats"]["published"], 0);
    assert_eq!(full["weekStats"]["bySource"]["manualSeed"], 10);
    assert_eq!(full["performance"]["weeks"][3]["picked"], 12);
    assert_eq!(full["week"]["pickedAt"], week_page["week"]["pickedAt"]);
    assert_eq!(full["policy"]["weeklyQuota"], 10);
    assert_eq!(full["bucketSummary"], week_page["bucketSummary"]);
    for (i, old) in revised["picks"].as_array().unwrap().iter().enumerate() {
        let pick = &full["picks"][i];
        assert_eq!(pick["pickRef"], old["pickRef"]);
        assert_eq!(
            pick["draft"]["creationIdeaRef"],
            old["draft"]["creationIdeaRef"]
        );
        if pick["pickRef"] == own_pick_ref {
            assert_eq!(pick["claimedByMe"], true);
        }
    }
    assert_eq!(full["weekStats"]["claimed"], 1);
    assert!(full["picks"][9]["sourceMeta"]["extraSeat"].is_null());
    for i in 10..12 {
        assert_eq!(full["picks"][i]["sourceMeta"]["extraSeat"], true);
    }

    // Policy editing stays live, while the draw and item detail retain the selection thresholds.
    let mut new_policy = full["policy"].clone();
    new_policy.as_object_mut().unwrap().remove("version");
    new_policy["ownHitMinViews"] = json!(20_000);
    new_policy["externalHitMinLikes"] = json!(2_000);
    new_policy["weeklyQuota"] = json!(15);
    let (s, saved) = send_json(
        &router,
        "PUT",
        &format!("{domain_uri}/policy"),
        Some(&admin_cookie),
        Some(&new_policy.to_string()),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{saved}");
    assert_eq!(saved["policy"]["version"], 2);
    assert!(select_week_for_domain(&db, domain).await.unwrap());
    for endpoint in [
        "weeks/current".to_string(),
        format!("weeks/{}", week_page["week"]["week"].as_str().unwrap()),
        format!("items/own_hit/{pub_ref}"),
        format!("items/external_hit/{work_ref}"),
    ] {
        let (s, reread) = send_json(
            &router,
            "GET",
            &format!("{domain_uri}/{endpoint}"),
            Some(&op_cookie),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{endpoint}: {reread}");
        if endpoint.starts_with("weeks/") {
            assert_eq!(reread["policy"], saved["policy"]);
            assert_eq!(reread["bucketSummary"]["policyVersionNo"], 1);
            assert_eq!(reread["weekStats"], full["weekStats"]);
        }
        assert_eq!(reread["rules"]["ownHitReads"], 5_000, "{endpoint}");
        assert_eq!(reread["rules"]["externalHitLikes"], 500, "{endpoint}");
        assert_eq!(reread["rules"]["quota"], 10, "{endpoint}");
    }

    // An injected publication failure must never encourage repeating a committed admin change.
    sqlx::raw_sql(
        "CREATE FUNCTION reject_candidate_refresh() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'simulated_candidate_failure'; END $$;
         CREATE TRIGGER fail_candidate_refresh BEFORE INSERT ON linggan_topic_pool_candidate_generation
         FOR EACH ROW EXECUTE FUNCTION reject_candidate_refresh();",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let policy_uri = format!("{domain_uri}/policy");
    let seeds_uri = format!("{domain_uri}/manual-seeds");
    let retry_uri = format!("{domain_uri}/candidates/refresh");
    let (s, policy) = send_json(
        &router,
        "PUT",
        &policy_uri,
        Some(&admin_cookie),
        Some(&new_policy.to_string()),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(policy["policy"]["version"], 3);
    assert_eq!(policy["candidateRefresh"], "failed");
    let (s, created) = send_json(
        &router,
        "POST",
        &seeds_uri,
        Some(&admin_cookie),
        Some(&late_seed.to_string()),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    assert_eq!(created["placement"], "extra_seat");
    assert_eq!(created["candidateRefresh"], "failed");
    let id = created["item"]["seedRef"].as_str().unwrap();
    let (s, deleted) = send_json(
        &router,
        "DELETE",
        &format!("{seeds_uri}/{id}"),
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(deleted["withdrawn"], true);
    assert_eq!(deleted["candidateRefresh"], "failed");
    let (s, _) = send_json(&router, "POST", &retry_uri, Some(&op_cookie), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, failed) = send_json(&router, "POST", &retry_uri, Some(&admin_cookie), None).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(failed["code"], "candidate_refresh_failed");
    assert!(
        !json!([policy, created, deleted, failed])
            .to_string()
            .contains("simulated_candidate_failure")
    );
    sqlx::query("DROP TRIGGER fail_candidate_refresh ON linggan_topic_pool_candidate_generation")
        .execute(db.pool())
        .await
        .unwrap();
    let (s, refreshed) = send_json(&router, "POST", &retry_uri, Some(&admin_cookie), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(matches!(
        refreshed["candidateRefresh"].as_str(),
        Some("updated" | "unchanged")
    ));
    let (s, reread) = send_json(&router, "GET", &policy_uri, Some(&admin_cookie), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(reread["policy"]["version"], 3);
    let (s, seeds) = send_json(&router, "GET", &seeds_uri, Some(&admin_cookie), None).await;
    assert_eq!(s, StatusCode::OK);
    let items = seeds["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .filter(|i| i["seedRef"] == id && i["withdrawn"] == true)
            .count(),
        1
    );

    let ext_pick_ref = ext_detail["pick"]["pickRef"].as_str().unwrap();
    let (s, corr_res) = send_json(
        &router,
        "POST",
        &format!("{BASE}/picks/{ext_pick_ref}/corrections"),
        Some(&op_cookie),
        Some(&json!({ "requestRef": Uuid::new_v4(), "reason": "angle_unfit", "note": "角度偏差" }).to_string()),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{corr_res}");
    assert_eq!(corr_res["outcome"], "applied");

    // 7. Malformed JSON on DELETE manual seed -> 400, valid DELETE -> 200, detail -> 404, re-delete -> 409.
    let (s, e) = send_json(
        &router,
        "DELETE",
        &format!("{domain_uri}/manual-seeds/{seed_ref}"),
        Some(&admin_cookie),
        Some("{bad-json"),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{e}");
    assert_eq!(e["code"], "query_invalid");

    let (s, del) = send_json(
        &router,
        "DELETE",
        &format!("{domain_uri}/manual-seeds/{seed_ref}"),
        Some(&admin_cookie),
        Some(r#"{"reason":"周会取消"}"#),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{del}");
    assert_eq!(del["withdrawn"], true);

    let (s, e) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/items/manual_seed/{seed_ref}"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{e}");
    assert_eq!(e["code"], "problem_not_found");

    let (s, e) = send_json(
        &router,
        "DELETE",
        &format!("{domain_uri}/manual-seeds/{seed_ref}"),
        Some(&admin_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["code"], "manual_seed_already_withdrawn");

    // 8. Revoking own_hit and retiring external_hit immediately return 404 on item detail.
    sqlx::query(
        "UPDATE linggan_ops_publication
         SET native_record_state = 'revoked', native_revoked_at = now(),
             native_revoked_by_member_ref = $2, native_revocation_reason = 'proof'
         WHERE publication_ref = $1",
    )
    .bind(pub_ref)
    .bind(admin_ref)
    .execute(db.pool())
    .await
    .unwrap();
    let (s, e) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/items/own_hit/{pub_ref}"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{e}");
    assert_eq!(e["code"], "problem_not_found");

    let target_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,source)
         VALUES($1,'xhs','creator','proof-retire-target','manual')",
    )
    .bind(target_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO collection_material_retirement(retirement_ref,target_ref,content_public_ref,reason_code,decided_by,decided_at)
         VALUES(gen_random_uuid(),$1,$2,'page_gone','person',now())",
    )
    .bind(target_ref)
    .bind(work_ref)
    .execute(db.pool())
    .await
    .unwrap();
    let (s, e) = send_json(
        &router,
        "GET",
        &format!("{domain_uri}/items/external_hit/{work_ref}"),
        Some(&op_cookie),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "{e}");
    assert_eq!(e["code"], "problem_not_found");
}
