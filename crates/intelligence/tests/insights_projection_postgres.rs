//! Isolation, event time, threshold history and Shanghai day rollover.
#[allow(dead_code)]
#[path = "../../evidence/tests/support/material_fixture.rs"]
mod fixture;
use linggan_intelligence::insights::{
    advance,
    discovery::{Page, Viewer},
    work_summary::SubjectBatch,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

const NOTE: &str = "000000000000000000000abc";
async fn setup(schema: &str) -> (Database, Viewer, Uuid) {
    let db = fixture::proof_database(schema).await;
    let member:Uuid=sqlx::query_scalar("INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
 VALUES(gen_random_uuid(),'fixture@example.invalid','验证','admin','active','fixture',scope_001_now()) RETURNING member_ref").fetch_one(db.pool()).await.unwrap();
    let d=sqlx::query_scalar("INSERT INTO observation_domain(domain_ref,name,status) VALUES(gen_random_uuid(),'一期演练','active') RETURNING domain_ref").fetch_one(db.pool()).await.unwrap();
    advance(&db, None).await.unwrap();
    let admin = Viewer::new(db.clone(), member, None).await.unwrap();
    (db, admin, d)
}
async fn state(db: &Database, kind: &str) -> Value {
    sqlx::query_scalar("SELECT facts||to_jsonb(p)||jsonb_build_object('rule_version',rule_version) FROM insights_note_semantic_profile p
 JOIN insights_semantic_evaluation e USING(evaluation_ref) WHERE visible AND source_kind=$1").bind(kind).fetch_one(db.pool()).await.unwrap()
}
async fn detail(db: &Database, at: &str, likes: i64) {
    detail_work(db, NOTE, "合成样本", at, likes, 5).await;
}
async fn detail_work(db: &Database, work: &str, title: &str, at: &str, likes: i64, saves: i64) {
    fixture::submit_package_at(db,"content_detail",json!({"contentExternalId":work}),
 json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":work},
 "payload":{"title":title,"bodyText":"合成正文","likes":likes,"collects":saves,"comments":22}}),at).await;
}
async fn admit(db: &Database, domain: Uuid, work: &str, at: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref,created_at)
 SELECT gen_random_uuid(),public_ref,$1,'primary','domain_research','legacy_domain_migration',first_package_ref,$3::timestamptz FROM linggan_material_content WHERE content_external_id=$2
 RETURNING content_public_ref").bind(domain).bind(work).bind(at).fetch_one(db.pool()).await.unwrap()
}
async fn register(db: &Database, d: Uuid, m: Uuid) -> Uuid {
    let p = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_ops_publication(publication_ref,source_record_id,source_system,platform,publication_url,canonical_url,content_id_state,
 platform_content_id,published_date_state,entry_source,review_status,native_record_state,native_version,native_publisher_member_ref,native_registered_by_member_ref,
 native_business_domain_ref,native_published_on,native_published_precision)
 VALUES($1,$1::uuid::text,'linggan_native','xhs','https://example.invalid','https://example.invalid','parsed_publication_url',
 $2,'as_recorded','manual','confirmed','active',1,$3,$3,$4,(scope_001_now() AT TIME ZONE 'Asia/Shanghai')::date-6,'day')")
 .bind(p).bind(NOTE).bind(m).bind(d).execute(db.pool()).await.unwrap();
    request(db, p, m, "publication_create").await;
    p
}
async fn request(db: &Database, p: Uuid, m: Uuid, kind: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO linggan_ops_native_write_request(request_ref,command_kind,actor_member_ref,payload_sha256,outcome,record_ref,resulting_version,outcome_code)
 VALUES(gen_random_uuid(),$3,$2,sha256('fixture'::bytea),'accepted',$1,1,'accepted') RETURNING request_ref")
 .bind(p).bind(m).bind(kind).fetch_one(db.pool()).await.unwrap()
}
async fn reports(db: &Database, p: Uuid, m: Uuid, clear: bool) {
    let view = request(db, p, m, "view_report_record").await;
    let ctr = request(db, p, m, "cover_click_rate_record").await;
    sqlx::query("INSERT INTO linggan_ops_view_report(publication_ref,report_ref,as_of,source_kind,reported_by_member_ref,request_ref,report_kind,view_count)
 VALUES($1,gen_random_uuid(),scope_001_now(),'linggan_ops_manual',$2,$3,CASE WHEN $4 THEN 'cleared' ELSE 'value' END,CASE WHEN NOT $4 THEN 5000 END)")
 .bind(p).bind(m).bind(view).bind(clear).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_ops_cover_click_rate_report(publication_ref,reported_by_member_ref,request_ref,rate_bps)
 VALUES($1,$2,$3,CASE WHEN NOT $4 THEN 2590 END)").bind(p).bind(m).bind(ctr).bind(clear).execute(db.pool()).await.unwrap();
    advance(db, None).await.unwrap();
}
#[tokio::test]
#[ignore = "requires disposable PostgreSQL"]
async fn cleared_rates_never_fall_back_and_dates_catch_up() {
    let (db, admin, d) = setup("insights_days").await;
    let p = register(&db, d, admin.member).await;
    reports(&db, p, admin.member, false).await;
    let own = "own_publication";
    let v = state(&db, own).await;
    assert_eq!(v["early_qualified"], true);
    assert_eq!(v["cover_ctr_tier"], "cover_excellent");
    let first = v["profile_ref"].clone();
    let cutoff = admin.now().await.unwrap();
    reports(&db, p, admin.member, true).await;
    let v = state(&db, own).await;
    assert!(
        admin
            .changed_since(&json!({"domain_ref":d}), &cutoff)
            .await
            .unwrap()
    );
    let detail = admin
        .list(linggan_intelligence::insights::discovery::Page {
            filter: &json!({}),
            cutoff: &admin.now().await.unwrap(),
            anchor: None,
            position: None,
            profile: serde_json::from_value(first.clone()).unwrap(),
            previous: serde_json::from_value(v["evaluation_ref"].clone()).unwrap(),
            limit: 1,
        })
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(detail["previous_cover_ctr_tier"], "cover_excellent");
    assert_eq!(detail["cover_ctr_tier"], "ctr_pending");
    assert!(v["cover_ctr_bps"].is_null() && v["view_count"].is_null());
    assert_eq!(v["read_due"], false);
    assert_eq!(v["maturity_state"], "immature");
    assert_eq!(v["own_perf_tier"], "immature");
    sqlx::raw_sql("CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$SELECT now()+interval '1 day'$$").execute(db.pool()).await.unwrap();
    advance(&db, None).await.unwrap();
    let v = state(&db, own).await;
    assert_eq!(v["read_due"], true);
    assert_eq!(v["ctr_due"], true);
    assert_eq!(v["maturity_state"], "mature");
    assert_eq!(v["own_perf_tier"], "data_pending");
    sqlx::query("UPDATE linggan_ops_publication SET native_published_on=native_published_on+3,native_version=2 WHERE publication_ref=$1").bind(p).execute(db.pool()).await.unwrap();
    advance(&db, None).await.unwrap();
    let v = state(&db, own).await;
    assert_eq!(v["read_due"], false);
    assert_eq!(v["ctr_due"], false);
    sqlx::query("UPDATE linggan_ops_publication SET native_business_domain_ref='00000000-0000-4000-8000-000000000001',
        native_version=native_version+1 WHERE publication_ref=$1").bind(p).execute(db.pool()).await.unwrap();
    advance(&db, None).await.unwrap();
    let moved = state(&db, own).await;
    assert_ne!(moved["domain_ref"], json!(d));
    assert_eq!(moved["profile_ref"], first);
    let publisher = Viewer::new(db.clone(), admin.member, Some(vec![admin.member]))
        .await
        .unwrap();
    assert!(!publisher.domains.contains(&d));
    assert!(
        publisher
            .domains
            .contains(&serde_json::from_value(moved["domain_ref"].clone()).unwrap())
    );
    sqlx::query("UPDATE linggan_ops_publication SET native_record_state='revoked',native_revoked_at=scope_001_now(),native_revoked_by_member_ref=$2,native_revocation_reason='验证撤销',native_version=native_version+1 WHERE publication_ref=$1")
        .bind(p).bind(admin.member).execute(db.pool()).await.unwrap();
    assert!(
        Viewer::new(db.clone(), admin.member, Some(vec![admin.member]))
            .await
            .unwrap()
            .domains
            .is_empty()
    );
}
#[tokio::test]
#[ignore = "requires disposable PostgreSQL"]
async fn late_arrival_config_restore_then_first_party() {
    let (db, admin, d) = setup("insights_changes").await;
    detail(&db, "2026-10-01T02:00:00Z", 80).await;
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref,created_at)
 SELECT gen_random_uuid(),public_ref,$1,'primary','domain_research','legacy_domain_migration',first_package_ref,'2026-10-01T02:00:00Z' FROM linggan_material_content WHERE content_external_id=$2
 ON CONFLICT DO NOTHING").bind(d).bind(NOTE).execute(db.pool()).await.unwrap();
    advance(&db, None).await.unwrap();
    let ext = "external_material";
    let before = state(&db, ext).await;
    assert_eq!(before["like_count"], 80);
    detail(&db, "2099-10-01T01:00:00Z", 900).await;
    advance(&db, None).await.unwrap();
    assert_eq!(state(&db, ext).await["like_count"], 80);
    let plans = admin.plans(Some(d), None, None, false).await.unwrap();
    assert_eq!(plans["items"][0]["title"], "合成样本");
    detail(&db, "2026-10-01T01:00:00Z", 900).await;
    advance(&db, None).await.unwrap();
    assert_eq!(state(&db, ext).await["like_count"], 80);
    detail(&db, "2026-10-01T04:00:00Z", 240).await;
    advance(&db, None).await.unwrap();
    let v = state(&db, ext).await;
    assert_eq!(v["event_kind"], "qualified");
    let base: Value = serde_json::from_str(include_str!("../src/insights/defaults.json")).unwrap();
    let mut higher = base.clone();
    higher["external_like_breakout_min_likes"] = json!(260);
    for (version, config, featured) in [("raised", higher, false), ("restored", base, true)] {
        let mut input = json!({"rule_version":version,"config":config,"reason":"验证版本恢复"});
        assert!(admin.recompute(&input, Some(d)).await.unwrap().is_none());
        input["preview"] = json!(true);
        let id = admin.recompute(&input, Some(d)).await.unwrap().unwrap();
        advance(&db, None).await.unwrap();
        assert_eq!(admin.run(id).await.unwrap().unwrap()["stage"], "completed");
        assert_ne!(state(&db, ext).await["featured"], featured);
        input["preview"] = json!(false);
        admin.recompute(&input, Some(d)).await.unwrap().unwrap();
        advance(&db, None).await.unwrap();
        let current = state(&db, ext).await;
        assert_eq!(current["featured"], featured);
        assert_eq!(current["event_at"], v["event_at"]);
    }
    detail(&db, "2026-10-01T05:00:00Z", 70).await;
    advance(&db, None).await.unwrap();
    assert_eq!(state(&db, ext).await["featured"], false);
    detail(&db, "2026-10-01T06:00:00Z", 250).await;
    advance(&db, None).await.unwrap();
    let current = state(&db, ext).await;
    assert_eq!(current["event_kind"], "requalified");
    assert_ne!(current["event_at"], v["event_at"]);
    let profile = current["profile_ref"].as_str().unwrap().parse().unwrap();
    let revision = current["evaluation_ref"].as_str().unwrap().parse().unwrap();
    let id = admin
        .nominate(profile, revision, None)
        .await
        .unwrap()
        .unwrap();
    register(&db, d, admin.member).await;
    assert!(
        admin
            .nominate(profile, revision, None)
            .await
            .unwrap()
            .is_none()
    );
    advance(&db, None).await.unwrap();
    let blocked:bool=sqlx::query_scalar("SELECT status='blocked' AND NOT EXISTS(SELECT FROM insights_research_usage WHERE domain_ref=$2)
 AND NOT EXISTS(SELECT FROM insights_comment_plan WHERE status<>'cancelled') FROM insights_research_request WHERE request_ref=$1")
 .bind(id).bind(d).fetch_one(db.pool()).await.unwrap();
    assert!(blocked);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL"]
async fn failed_batch_resumes_without_recreating_the_run() {
    let (db, admin, d) = setup("insights_checkpoint").await;
    let publication = register(&db, d, admin.member).await;
    // A real statement failure on the first item must retain its worklist.
    sqlx::raw_sql(
        "ALTER TABLE insights_semantic_evaluation ADD CONSTRAINT proof_fail CHECK(false)",
    )
    .execute(db.pool())
    .await
    .unwrap();
    assert!(advance(&db, None).await.is_err());
    let failed:Uuid=sqlx::query_scalar("SELECT run_ref FROM insights_projection_run WHERE stage='failed' AND processed=0 AND total>0")
        .fetch_one(db.pool()).await.unwrap();
    sqlx::raw_sql("ALTER TABLE insights_semantic_evaluation DROP CONSTRAINT proof_fail")
        .execute(db.pool())
        .await
        .unwrap();
    assert_eq!(
        admin
            .recompute(&json!({"resume_run_ref":failed}), None)
            .await
            .unwrap(),
        Some(failed)
    );
    advance(&db, None).await.unwrap();
    assert_eq!(
        admin.run(failed).await.unwrap().unwrap()["stage"],
        "completed"
    );
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO insights_projection_run(domain_ref,mode,stage,total,processed,failed,error_code)
         VALUES($1,'full','failed',201,200,1,'53200') RETURNING run_ref",
    ).bind(d).fetch_one(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO insights_run_item VALUES($1,$2,'own_publication')")
        .bind(id)
        .bind(publication)
        .execute(db.pool())
        .await
        .unwrap();
    let input = json!({"resume_run_ref": id});
    assert_eq!(admin.recompute(&input, Some(d)).await.unwrap(), Some(id));
    advance(&db, None).await.unwrap();
    let report = admin.run(id).await.unwrap().unwrap();
    assert_eq!(report["stage"], "completed");
    assert_eq!(report["processed"], 201);
    assert_eq!(report["failed"], 1);
    assert!(admin.recompute(&input, Some(d)).await.unwrap().is_none());
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL"]
async fn duplicate_publications_need_resolution_and_revocation_keeps_ownership() {
    let (db, admin, d) = setup("insights_ownership").await;
    detail(&db, "2026-10-01T03:00:00Z", 310).await;
    sqlx::query(
        "INSERT INTO insights_ownership_history(platform,native_id,publication_ref)
        VALUES('douyin',$1,gen_random_uuid())",
    )
    .bind(NOTE)
    .execute(db.pool())
    .await
    .unwrap();
    let owned = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(DISTINCT content_public_ref) FROM insights_owned_content",
        )
        .fetch_one(db.pool())
    };
    assert_eq!(owned().await.unwrap(), 0);
    let first = register(&db, d, admin.member).await;
    let second = register(&db, d, admin.member).await;
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM insights_publications WHERE identity_state='pending'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(pending, 2);
    advance(&db, None).await.unwrap();
    let visible = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM insights_note_semantic_profile WHERE visible",
        )
        .fetch_one(db.pool())
    };
    assert_eq!(visible().await.unwrap(), 0);
    for (id, count) in [(second, 1), (first, 0)] {
        sqlx::query(
            "UPDATE linggan_ops_publication SET native_record_state='revoked',
            native_version=native_version+1,native_revoked_at=scope_001_now(),
            native_revoked_by_member_ref=$2,native_revocation_reason='合成重复发布撤销'
            WHERE publication_ref=$1",
        )
        .bind(id)
        .bind(admin.member)
        .execute(db.pool())
        .await
        .unwrap();
        advance(&db, None).await.unwrap();
        assert_eq!(owned().await.unwrap(), 1);
        assert_eq!(visible().await.unwrap(), count);
    }
}

async fn list(viewer: &Viewer, filter: &Value, limit: i64, after: Option<&Value>) -> Vec<Value> {
    let cutoff = viewer.now().await.unwrap();
    viewer
        .list(Page {
            filter,
            cutoff: &cutoff,
            limit,
            anchor: after.map(|row| serde_json::from_value(row["profile_ref"].clone()).unwrap()),
            position: after.and_then(|row| row["position"].as_str().map(str::to_owned)),
            profile: None,
            previous: None,
        })
        .await
        .unwrap()
}

async fn batch(
    viewer: &Viewer,
    domain: Uuid,
    subjects: Value,
) -> std::collections::BTreeMap<String, Value> {
    let batch: SubjectBatch =
        serde_json::from_value(json!({"domain_ref":domain,"subjects":subjects})).unwrap();
    assert!(batch.valid());
    viewer.work_summaries(&batch).await.unwrap()
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL"]
async fn g1_14_one_evaluation_for_an_owned_publication_and_its_corpus_entry() {
    let (db, admin, domain) = setup("insights_g1_owned").await;
    let at = "2026-10-01T02:00:00Z";
    detail(&db, at, 1200).await;
    let work = admit(&db, domain, NOTE, at).await;
    advance(&db, None).await.unwrap();
    let filter = json!({"domain_ref":domain,"scope":"current","featured":true});
    let first = list(&admin, &filter, 2, None).await;
    assert_eq!(first[0]["source_kind"], "external_material");

    let publication = register(&db, domain, admin.member).await;
    reports(&db, publication, admin.member, false).await;
    let items = batch(
        &admin,
        domain,
        json!([
            {"key":"corpus","source_kind":"corpus","subject_ref":work},
            {"key":"ledger","source_kind":"publication","subject_ref":publication},
            {"key":"old_external","source_kind":"discovery","subject_ref":first[0]["profile_ref"]},
        ]),
    )
    .await;
    assert_eq!(items["corpus"], items["ledger"]);
    assert!(!items.contains_key("old_external"));
    assert_eq!(items["ledger"]["work_ref"]["identity_state"], "own");
    assert_eq!(items["ledger"]["work_ref"]["allowed_use"], "review_only");
    for key in [
        "channel_a_eligible",
        "channel_b_eligible",
        "comment_plan_eligible",
    ] {
        assert_eq!(items["ledger"]["evaluation"][key], false);
    }
    assert_eq!(items["ledger"]["metrics"]["view_count"]["value"], "5000");
    assert_eq!(items["ledger"]["metrics"]["cover_ctr_bps"]["value"], 2590);
    assert!(items["ledger"]["metrics"]["cover_ctr_bps"]["source_ref"].is_string());
    assert_eq!(
        admin
            .summary(&filter, &admin.now().await.unwrap())
            .await
            .unwrap()["total"],
        "1"
    );
    assert_eq!(
        list(&admin, &filter, 2, None).await[0]["work_summary"],
        items["ledger"]
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL"]
async fn g1_16_g1_18_mixed_batch_preserves_visible_unmapped_and_hides_withdrawn_sources() {
    let (db, admin, domain) = setup("insights_g1_mixed_batch").await;
    let other_domain = sqlx::query_scalar::<_,Uuid>(
        "INSERT INTO observation_domain(domain_ref,name,status) VALUES(gen_random_uuid(),'第二域','active') RETURNING domain_ref",
    ).fetch_one(db.pool()).await.unwrap();
    let member = sqlx::query_scalar::<_,Uuid>(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'other@example.invalid','他人','operator','active','fixture',scope_001_now()) RETURNING member_ref",
    ).fetch_one(db.pool()).await.unwrap();
    let grant = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by)
         VALUES(gen_random_uuid(),$1,$2,$3) RETURNING grant_ref",
    )
    .bind(member)
    .bind(domain)
    .bind(admin.member)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let at = "2026-10-01T02:00:00Z";
    detail(&db, at, 220).await;
    let original = admit(&db, domain, NOTE, at).await;
    advance(&db, None).await.unwrap();
    let second = "000000000000000000000bcd";
    detail_work(&db, second, "尚未建档", at, 220, 0).await;
    let unmapped = admit(&db, domain, second, at).await;
    let third = "000000000000000000000cde";
    detail_work(&db, third, "第二域原作", at, 220, 0).await;
    let restricted = admit(&db, other_domain, third, at).await;
    let admin = Viewer::new(db.clone(), admin.member, None).await.unwrap();
    let actor = Viewer::new(db.clone(), member, Some(vec![member]))
        .await
        .unwrap();
    let filter = json!({"domain_ref":domain,"scope":"current","featured":true});
    let before = list(&admin, &filter, 2, None).await;
    let profile = serde_json::from_value::<Uuid>(before[0]["profile_ref"].clone()).unwrap();
    admin.bookmark(profile, true).await.unwrap();
    let (pinned, plan, card) = personal_plan_fixture(&db, admin.member, domain, profile).await;
    let inputs = json!([
        {"key":"corpus","source_kind":"corpus","subject_ref":original},
        {"key":"discovery","source_kind":"discovery","subject_ref":profile},
        {"key":"topic_source","source_kind":"topic_source","subject_ref":profile},
        {"key":"plan","source_kind":"plan_material","subject_ref":card,"plan_ref":plan},
        {"key":"unmapped","source_kind":"corpus","subject_ref":unmapped},
        {"key":"hidden","source_kind":"corpus","subject_ref":restricted},
        {"key":"absent","source_kind":"corpus","subject_ref":Uuid::new_v4()},
    ]);
    let items = batch(&actor, domain, inputs.clone()).await;
    assert_eq!(items.len(), 4);
    assert_eq!(items["unmapped"]["state"], "unmapped");
    assert!(items["unmapped"]["work_ref"]["evaluation_ref"].is_null());
    assert_eq!(items["corpus"], items["discovery"]);
    assert_eq!(items["corpus"], items["topic_source"]);
    let after = list(&actor, &filter, 2, None).await;
    assert_eq!(after[0]["work_summary"], items["corpus"]);
    assert_eq!(items["corpus"]["my_state"]["bookmarked"], false);
    let owner_items = batch(&admin, domain, inputs.clone()).await;
    assert_owned_plan_summary(&owner_items, pinned);
    assert!(!items.contains_key("plan"));
    assert_eq!(
        items["corpus"]["study_preview"]["short_action"],
        Value::Null
    );
    assert!(batch(&actor, other_domain, inputs.clone()).await.is_empty());

    sqlx::query("UPDATE linggan_cli_research SET revoked_at=scope_001_now(),revoked_by=$2 WHERE grant_ref=$1")
        .bind(grant).bind(admin.member).execute(db.pool()).await.unwrap();
    let actor = Viewer::new(db.clone(), member, Some(vec![member]))
        .await
        .unwrap();
    assert!(batch(&actor, domain, inputs).await.is_empty());
    let now = actor.now().await.unwrap();
    let exact = actor
        .list(Page {
            filter: &json!({}),
            cutoff: &now,
            limit: 1,
            anchor: None,
            position: None,
            profile: Some(profile),
            previous: None,
        })
        .await
        .unwrap();
    assert!(exact.is_empty());
}

fn assert_owned_plan_summary(
    owner_items: &std::collections::BTreeMap<String, Value>,
    pinned: Uuid,
) {
    assert_eq!(owner_items["corpus"]["my_state"]["bookmarked"], true);
    assert_eq!(
        owner_items["plan"]["work_ref"],
        owner_items["corpus"]["work_ref"]
    );
    assert_eq!(
        owner_items["plan"]["my_state"]["pinned_evaluation_ref"],
        json!(pinned)
    );
    assert_ne!(
        owner_items["plan"]["work_ref"]["evaluation_ref"],
        json!(pinned)
    );
    let historical = &owner_items["plan"]["pinned_summary"];
    assert_eq!(historical["work_ref"]["evaluation_ref"], json!(pinned));
    assert_ne!(
        historical["evaluation"]["evaluated_at"],
        owner_items["plan"]["evaluation"]["evaluated_at"]
    );
    assert!(historical["study_preview"]["short_action"].is_null());
    assert!(owner_items["corpus"].get("pinned_summary").is_none());
}

async fn personal_plan_fixture(
    db: &Database,
    member: Uuid,
    domain: Uuid,
    profile: Uuid,
) -> (Uuid, Uuid, Uuid) {
    let pinned: Uuid = sqlx::query_scalar(
        "INSERT INTO insights_semantic_evaluation(profile_ref,input_fingerprint,rule_version,facts,evaluated_business_date,computed_at,change_reason)
         SELECT e.profile_ref,'fixture-previous',rule_version,facts,evaluated_business_date,computed_at-interval '1 hour','observation'
         FROM insights_note_semantic_profile p JOIN insights_semantic_evaluation e USING(evaluation_ref)
         WHERE p.profile_ref=$1 RETURNING evaluation_ref",
    ).bind(profile).fetch_one(db.pool()).await.unwrap();
    let plan = Uuid::new_v4();
    let card = Uuid::new_v4();
    sqlx::query("INSERT INTO insights_personal_writing_plan(plan_ref,owner_member_ref,domain_ref,title,document)
         VALUES($1,$2,$3,'仅本人可见',$4)")
       .bind(plan).bind(member).bind(domain).bind(json!({
           "materials":[{"id":card,"source":{"kind":"work","profile_ref":profile,"evaluation_ref":pinned},"usage":"candidate","slot":null,"note":null}],
           "paragraphs":[],"layout":{},
       })).execute(db.pool()).await.unwrap();
    (pinned, plan, card)
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL"]
async fn g1_17_levels_and_chinese_labels_apply_before_paging_and_counts() {
    let (db, admin, domain) = setup("insights_g1_pagination").await;
    for (work, title, at, saves) in [
        (
            "000000000000000000000d10",
            "早件甲",
            "2026-10-01T02:00:00Z",
            303,
        ),
        (
            "000000000000000000000d11",
            "早件乙",
            "2026-10-01T02:00:00Z",
            303,
        ),
        (
            "000000000000000000000d12",
            "新件",
            "2026-10-02T02:00:00Z",
            0,
        ),
    ] {
        detail_work(&db, work, title, at, 200, saves).await;
        admit(&db, domain, work, at).await;
    }
    advance(&db, None).await.unwrap();
    let full = json!({"domain_ref":domain,"scope":"current","featured":false});
    let initial = list(&admin, &full, 1, None).await;
    assert_eq!(initial[0]["title"], "新件");
    let filtered = json!({"domain_ref":domain,"scope":"current","featured":false,
        "external_tier":"high_save_utility,viral_allround","hook_check_state":"NOT_APPLICABLE","q":"高藏干货"});
    let stats = admin
        .summary(&filtered, &admin.now().await.unwrap())
        .await
        .unwrap();
    assert_eq!(stats["total"], "2");
    let first = list(&admin, &filtered, 1, None).await;
    let second = list(&admin, &filtered, 1, first.first()).await;
    assert_ne!(first[0]["title"], second[0]["title"]);
    assert!(first[0]["profile_ref"].as_str().unwrap() > second[0]["profile_ref"].as_str().unwrap());
    assert!(list(&admin, &filtered, 1, second.first()).await.is_empty());
    assert_eq!(list(&admin, &full, 1, None).await, initial);
}
