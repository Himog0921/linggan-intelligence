use super::*;
use crate::{
    comment_study_source::ADHD_DOMAIN_REF,
    opportunity::{
        v2_commands::{Command, CorrectionReason, execute_in},
        v2_read::week::decisions,
        v2_refresh::{
            refresh_at,
            tests::{FULL_MIGRATIONS, seed},
        },
        weekly_selection::{Selection, select_week_with_policy},
    },
};
use linggan_storage_postgres::testing::isolated_proof_schema;
use serde_json::json;

const WEEK_AT: &str = "2026-11-10T00:00:00Z";
const WEEK_KEY: &str = "2026-11-09";
const SECOND_DOMAIN: &str = "00000000-0000-4000-8000-000000000099";

struct OwnPubSeed<'a> {
    domain: Uuid,
    member: Uuid,
    title: &'a str,
    content_id: &'a str,
    views: Option<i64>,
    cleared: bool,
    ctr_bps: Option<i32>,
}

struct ExternalWorkSeed<'a> {
    domain: Uuid,
    package_ref: Uuid,
    record_ordinal: i32,
    content_external_id: &'a str,
    title: &'a str,
    likes: i64,
    comments: Option<i64>,
}

async fn seed_member(db: &Database, name: &str) -> Uuid {
    let member = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_member
            (member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES ($1,$2,$3,'admin','active','fixture-no-login',now())",
    )
    .bind(member)
    .bind(format!("{member}@test.invalid"))
    .bind(name)
    .execute(db.pool())
    .await
    .unwrap();
    member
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

async fn seed_own_pub(db: &Database, spec: OwnPubSeed<'_>) -> Uuid {
    let pub_ref = Uuid::new_v4();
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
    .bind(format!("https://www.xiaohongshu.com/explore/{}", spec.content_id))
    .bind(spec.content_id)
    .bind(spec.member)
    .bind(spec.domain)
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
    .bind(spec.member)
    .bind(pub_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ops_publication_field_adoption
            (adoption_ref,publication_ref,publication_version,field_name,disposition,source_kind,
             source_request_ref,value_text,value_count,observed_at)
         VALUES (gen_random_uuid(),$1,1,'title','adopted','native_registration',$2,$3,NULL,'2026-11-05T08:00:00Z'),
                (gen_random_uuid(),$1,1,'body','adopted','native_registration',$2,'合成正文',NULL,'2026-11-05T08:00:00Z'),
                (gen_random_uuid(),$1,1,'like_count','adopted','native_registration',$2,NULL,0,'2026-11-05T08:00:00Z'),
                (gen_random_uuid(),$1,1,'collect_count','conflict','native_registration',$2,NULL,9,'2026-11-05T08:00:00Z')",
    )
    .bind(pub_ref)
    .bind(title_req)
    .bind(spec.title)
    .execute(db.pool())
    .await
    .unwrap();

    if let Some(count) = spec.views {
        let req = insert_ops_request(db, "view_report_record", spec.member, pub_ref).await;
        sqlx::query(
            "INSERT INTO linggan_ops_view_report
                (report_ref,publication_ref,report_kind,view_count,source_kind,
                 reported_by_member_ref,request_ref,as_of)
             VALUES (gen_random_uuid(),$1,'value',$2,'linggan_ops_manual',$3,$4,'2026-11-09T08:00:00Z')",
        )
        .bind(pub_ref)
        .bind(count)
        .bind(spec.member)
        .bind(req)
        .execute(db.pool())
        .await
        .unwrap();
    }
    if spec.cleared {
        let req = insert_ops_request(db, "view_report_record", spec.member, pub_ref).await;
        sqlx::query(
            "INSERT INTO linggan_ops_view_report
                (report_ref,publication_ref,report_kind,view_count,source_kind,
                 reported_by_member_ref,request_ref,as_of)
             VALUES (gen_random_uuid(),$1,'cleared',NULL,'linggan_ops_manual',$2,$3,'2026-11-09T09:00:00Z')",
        )
        .bind(pub_ref)
        .bind(spec.member)
        .bind(req)
        .execute(db.pool())
        .await
        .unwrap();
    }
    if let Some(bps) = spec.ctr_bps {
        let req = insert_ops_request(db, "cover_click_rate_record", spec.member, pub_ref).await;
        sqlx::query(
            "INSERT INTO linggan_ops_cover_click_rate_report
                (publication_ref,rate_bps,reported_by_member_ref,request_ref)
             VALUES ($1,$2,$3,$4)",
        )
        .bind(pub_ref)
        .bind(bps)
        .bind(spec.member)
        .bind(req)
        .execute(db.pool())
        .await
        .unwrap();
    }
    pub_ref
}

async fn seed_external_work(db: &Database, spec: ExternalWorkSeed<'_>) -> Uuid {
    let public_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_runtime_record_disposition
            (package_ref,record_ordinal,disposition,reason)
         VALUES ($1,$2,'accepted_for_library_content','synthetic')",
    )
    .bind(spec.package_ref)
    .bind(spec.record_ordinal)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_content
            (platform,content_external_id,public_ref,first_package_ref)
         VALUES ('xhs',$1,$2,$3)",
    )
    .bind(spec.content_external_id)
    .bind(public_ref)
    .bind(spec.package_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_domain_usage
            (usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref,use_kind)
         VALUES (gen_random_uuid(),$1,$2,'primary','legacy_domain_migration',$3,'domain_research')",
    )
    .bind(public_ref)
    .bind(spec.domain)
    .bind(spec.package_ref)
    .execute(db.pool())
    .await
    .unwrap();
    let comment_state = if spec.comments.is_some() {
        "KNOWN"
    } else {
        "UNKNOWN"
    };
    sqlx::query(
        "INSERT INTO linggan_material_content_detail
            (material_ref,content_public_ref,package_ref,record_ordinal,observed_at,
             title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,
             published_at_source_text,published_at_source_text_state,searchable_text,
             like_count,like_count_state,comment_count,comment_count_state,created_at)
         VALUES (gen_random_uuid(),$1,$2,$3,'2026-11-08T10:00:00Z',
                 $4,'KNOWN','合成正文','KNOWN','合成博主','KNOWN',
                 '2026-11-08','KNOWN',$4,
                 $5,'KNOWN',$6,$7,'2026-11-08T10:00:00Z')",
    )
    .bind(public_ref)
    .bind(spec.package_ref)
    .bind(spec.record_ordinal)
    .bind(spec.title)
    .bind(spec.likes)
    .bind(spec.comments)
    .bind(comment_state)
    .execute(db.pool())
    .await
    .unwrap();
    public_ref
}

struct PrimaryFixtures {
    admin: Uuid,
    operator_b: Uuid,
    pkg: Uuid,
    own_top: Uuid,
    own_second: Uuid,
    ext_1: Uuid,
    ext_2: Uuid,
    active_seed: Uuid,
}

async fn seed_primary_own_pubs(db: &Database, domain: Uuid, admin: Uuid) -> (Uuid, Uuid) {
    let own_top = seed_own_pub(
        db,
        OwnPubSeed {
            domain,
            member: admin,
            title: "我方爆款一：八千阅读拆解",
            content_id: "aaaaaaaaaaaaaaaaaaaa0001",
            views: Some(8_000),
            cleared: false,
            ctr_bps: Some(1250),
        },
    )
    .await;
    let own_second = seed_own_pub(
        db,
        OwnPubSeed {
            domain,
            member: admin,
            title: "我方爆款二：五千五阅读无点击率",
            content_id: "aaaaaaaaaaaaaaaaaaaa0002",
            views: Some(5_500),
            cleared: false,
            ctr_bps: None,
        },
    )
    .await;
    seed_own_pub(
        db,
        OwnPubSeed {
            domain,
            member: admin,
            title: "我方低阅读三千",
            content_id: "aaaaaaaaaaaaaaaaaaaa0003",
            views: Some(3_000),
            cleared: false,
            ctr_bps: None,
        },
    )
    .await;
    seed_own_pub(
        db,
        OwnPubSeed {
            domain,
            member: admin,
            title: "我方已清空阅读",
            content_id: "aaaaaaaaaaaaaaaaaaaa0004",
            views: Some(9_000),
            cleared: true,
            ctr_bps: None,
        },
    )
    .await;
    (own_top, own_second)
}

async fn seed_primary_external_works(db: &Database, domain: Uuid, pkg: Uuid) -> (Uuid, Uuid) {
    let ext_1 = seed_external_work(
        db,
        ExternalWorkSeed {
            domain,
            package_ref: pkg,
            record_ordinal: 901,
            content_external_id: "bbbbbbbbbbbbbbbbbbbb0001",
            title: "外部爆款一：六百赞四十评",
            likes: 600,
            comments: Some(40),
        },
    )
    .await;
    let ext_2 = seed_external_work(
        db,
        ExternalWorkSeed {
            domain,
            package_ref: pkg,
            record_ordinal: 902,
            content_external_id: "bbbbbbbbbbbbbbbbbbbb0002",
            title: "外部爆款二：二百五十赞评论未知",
            likes: 250,
            comments: None,
        },
    )
    .await;
    seed_external_work(
        db,
        ExternalWorkSeed {
            domain,
            package_ref: pkg,
            record_ordinal: 903,
            content_external_id: "bbbbbbbbbbbbbbbbbbbb0003",
            title: "外部高讨论：一百二十赞三十评",
            likes: 120,
            comments: Some(30),
        },
    )
    .await;
    seed_external_work(
        db,
        ExternalWorkSeed {
            domain,
            package_ref: pkg,
            record_ordinal: 904,
            content_external_id: "aaaaaaaaaaaaaaaaaaaa0001",
            title: "与我方爆款一重复的作品",
            likes: 9_999,
            comments: Some(500),
        },
    )
    .await;
    (ext_1, ext_2)
}

async fn seed_primary_domain(db: &Database, domain: Uuid) -> PrimaryFixtures {
    seed(db, domain).await;
    refresh_at(db, domain, Some(WEEK_AT)).await.unwrap();
    let admin = seed_member(db, "管理员小王").await;
    let operator_b = seed_member(db, "运营小李").await;
    let (own_top, own_second) = seed_primary_own_pubs(db, domain, admin).await;

    let pkg: Uuid = sqlx::query_scalar(
        "SELECT package_ref FROM linggan_runtime_capture_package ORDER BY accepted_at LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let (ext_1, ext_2) = seed_primary_external_works(db, domain, pkg).await;

    let mut tx = db.pool().begin().await.unwrap();
    let active_seed = create_manual_seed_in(
        &mut tx,
        domain,
        admin,
        &ManualSeedInput {
            title: "人工加塞：本周必拍热点".into(),
            angle: Some("结合家长焦虑切入".into()),
            reference_url: Some("https://example.test/ref".into()),
            note: Some("运营周会确认".into()),
            priority_week: Some(WEEK_KEY.into()),
        },
    )
    .await
    .unwrap();
    let withdrawn_seed = create_manual_seed_in(
        &mut tx,
        domain,
        admin,
        &ManualSeedInput {
            title: "人工加塞：已撤回".into(),
            angle: None,
            reference_url: None,
            note: None,
            priority_week: Some(WEEK_KEY.into()),
        },
    )
    .await
    .unwrap();
    withdraw_manual_seed_in(&mut tx, domain, withdrawn_seed.seed_ref, admin, Some("取消"))
        .await
        .unwrap();
    let saved_policy = save_policy_in(
        &mut tx,
        domain,
        Some(admin),
        &TopicPoolPolicyUpdate {
            weekly_quota: 6,
            own_hit_pct: 50,
            external_hit_pct: 30,
            comment_problem_pct: 20,
            own_hit_min_views: 5_000,
            external_hit_min_likes: 200,
            cooldown_weeks: 4,
            fallback_order: vec![
                SourceKind::ExternalHit,
                SourceKind::CommentProblem,
                SourceKind::OwnHit,
            ],
        },
    )
    .await
    .unwrap();
    assert_eq!(saved_policy.version, 1);
    tx.commit().await.unwrap();

    PrimaryFixtures {
        admin,
        operator_b,
        pkg,
        own_top,
        own_second,
        ext_1,
        ext_2,
        active_seed: active_seed.seed_ref,
    }
}

async fn assert_withdrawal_masking(db: &Database, domain: Uuid, fx: &PrimaryFixtures) {
    sqlx::query(
        "UPDATE linggan_ops_publication
            SET native_record_state='revoked', native_revoked_at=now(),
                native_revoked_by_member_ref=$2, native_revocation_reason='synthetic'
          WHERE publication_ref=$1",
    )
    .bind(fx.own_second)
    .bind(fx.admin)
    .execute(db.pool())
    .await
    .unwrap();
    let target_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_observation_target
            (target_ref,platform,target_kind,identity_key,source)
         VALUES ($1,'xhs','creator','synthetic-retirement-target','manual')",
    )
    .bind(target_ref)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO collection_material_retirement
            (retirement_ref,target_ref,content_public_ref,reason_code,decided_by,decided_at)
         VALUES (gen_random_uuid(),$1,$2,'page_gone','person','2026-11-12T00:00:00Z')",
    )
    .bind(target_ref)
    .bind(fx.ext_1)
    .execute(db.pool())
    .await
    .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    withdraw_manual_seed_in(&mut tx, domain, fx.active_seed, fx.admin, Some("过期"))
        .await
        .unwrap();
    let masked = decisions(&mut tx, domain, WEEK_KEY, None, false, None, Some(fx.admin))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let masked_picks = masked["picks"].as_array().unwrap();
    for (source_ref, expected_kind) in [
        (fx.active_seed, "manual_seed"),
        (fx.own_second, "own_hit"),
        (fx.ext_1, "external_hit"),
    ] {
        let card = masked_picks
            .iter()
            .find(|p| p["sourceRef"] == json!(source_ref) && p["sourceKind"] == json!(expected_kind))
            .expect("card remains in historical week");
        assert_eq!(card["problem"], json!("来源已撤回"));
        assert_eq!(card["sourceMeta"], Value::Null);
        assert_eq!(card["actions"], json!([]));
        let pick_ref: Uuid = serde_json::from_value(card["pickRef"].clone()).unwrap();
        let mut tx = db.pool().begin().await.unwrap();
        let blocked = execute_in(
            &mut tx,
            fx.operator_b,
            "运营小李",
            Uuid::new_v4(),
            &Command::Claim { pick: pick_ref },
        )
        .await
        .unwrap();
        assert_eq!(blocked.status, 409, "withdrawn source must block claim");
        assert_eq!(blocked.body["code"], json!("pick_not_claimable"));
        tx.rollback().await.unwrap();
    }
}

async fn seed_secondary_domain(db: &Database, fx: &PrimaryFixtures) -> (Uuid, Uuid, Uuid, Uuid) {
    let second_domain = SECOND_DOMAIN.parse::<Uuid>().unwrap();
    sqlx::query(
        "INSERT INTO observation_domain (domain_ref, name, status)
         VALUES ($1, '考研自习证明域', 'active')",
    )
    .bind(second_domain)
    .execute(db.pool())
    .await
    .unwrap();
    let d2_own = seed_own_pub(
        db,
        OwnPubSeed {
            domain: second_domain,
            member: fx.admin,
            title: "考研我方爆款一",
            content_id: "cccccccccccccccccccc0001",
            views: Some(7_500),
            cleared: false,
            ctr_bps: Some(980),
        },
    )
    .await;
    let d2_ext1 = seed_external_work(
        db,
        ExternalWorkSeed {
            domain: second_domain,
            package_ref: fx.pkg,
            record_ordinal: 921,
            content_external_id: "dddddddddddddddddddd0001",
            title: "考研外部爆款一",
            likes: 900,
            comments: Some(80),
        },
    )
    .await;
    let d2_ext2 = seed_external_work(
        db,
        ExternalWorkSeed {
            domain: second_domain,
            package_ref: fx.pkg,
            record_ordinal: 922,
            content_external_id: "dddddddddddddddddddd0002",
            title: "考研外部爆款二（替补候选）",
            likes: 450,
            comments: Some(35),
        },
    )
    .await;
    let mut tx = db.pool().begin().await.unwrap();
    save_policy_in(
        &mut tx,
        second_domain,
        Some(fx.admin),
        &TopicPoolPolicyUpdate {
            weekly_quota: 2,
            own_hit_pct: 50,
            external_hit_pct: 50,
            comment_problem_pct: 0,
            own_hit_min_views: 5_000,
            external_hit_min_likes: 200,
            cooldown_weeks: 4,
            fallback_order: vec![
                SourceKind::ExternalHit,
                SourceKind::CommentProblem,
                SourceKind::OwnHit,
            ],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (second_domain, d2_own, d2_ext1, d2_ext2)
}

async fn assert_secondary_domain_and_backfill(
    db: &Database,
    fx: &PrimaryFixtures,
    current_monday: &str,
    current_at: &str,
) {
    let (second_domain, d2_own, d2_ext1, d2_ext2) = seed_secondary_domain(db, fx).await;

    let d2_pool = refresh_topic_pool_candidates_at(db, second_domain, Some(current_at))
        .await
        .unwrap();
    assert_eq!(d2_pool.counts["ownHit"], json!(1));
    assert_eq!(d2_pool.counts["externalHit"], json!(2));
    let Selection::Selected(d2_report) =
        select_week_with_policy(db, second_domain, Some(current_at), None)
            .await
            .unwrap()
    else {
        panic!("expected secondary domain to select without comment_problem snapshot");
    };
    assert_eq!((d2_report.picked, d2_report.queued), (2, 1));

    let mut tx = db.pool().begin().await.unwrap();
    let d2_view = decisions(
        &mut tx,
        second_domain,
        current_monday,
        None,
        true,
        None,
        Some(fx.admin),
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let d2_picks = d2_view["picks"].as_array().unwrap();
    let ext1_pick_ref: Uuid = serde_json::from_value(
        d2_picks
            .iter()
            .find(|p| p["sourceRef"] == json!(d2_ext1))
            .unwrap()["pickRef"]
            .clone(),
    )
    .unwrap();
    let own_pick_d2: Uuid = serde_json::from_value(
        d2_picks
            .iter()
            .find(|p| p["sourceRef"] == json!(d2_own))
            .unwrap()["pickRef"]
            .clone(),
    )
    .unwrap();

    let mut tx = db.pool().begin().await.unwrap();
    let d2_claim = execute_in(
        &mut tx,
        fx.admin,
        "管理员小王",
        Uuid::new_v4(),
        &Command::Claim { pick: own_pick_d2 },
    )
    .await
    .unwrap();
    assert_eq!(d2_claim.status, 200, "{}", d2_claim.body);
    let d2_correct = execute_in(
        &mut tx,
        fx.admin,
        "管理员小王",
        Uuid::new_v4(),
        &Command::Correct {
            pick: ext1_pick_ref,
            reason: CorrectionReason::AngleUnfit,
            note: Some("角度不适合本账号".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(d2_correct.status, 200, "{}", d2_correct.body);
    assert_eq!(d2_correct.body["backfill"]["sourceKind"], json!("external_hit"));
    assert_eq!(d2_correct.body["backfill"]["sourceRef"], json!(d2_ext2));
    assert_eq!(d2_correct.body["shortfall"], json!(false));
    tx.commit().await.unwrap();

    assert_cleared_own_views_preserve_meta(db, second_domain, d2_own, fx.admin, current_monday)
        .await;
}

async fn assert_cleared_own_views_preserve_meta(
    db: &Database,
    domain: Uuid,
    pub_ref: Uuid,
    admin: Uuid,
    week: &str,
) {
    // P1-NEW / P2-1: clearing views on a current-week own_hit sets views=null without erasing sourceMeta.
    let clear_req = insert_ops_request(db, "view_report_record", admin, pub_ref).await;
    sqlx::query(
        "INSERT INTO linggan_ops_view_report
            (report_ref,publication_ref,report_kind,view_count,source_kind,
             reported_by_member_ref,request_ref,as_of)
         VALUES (gen_random_uuid(),$1,'cleared',NULL,'linggan_ops_manual',$2,$3,now())",
    )
    .bind(pub_ref)
    .bind(admin)
    .bind(clear_req)
    .execute(db.pool())
    .await
    .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let after_clear = decisions(&mut tx, domain, week, None, true, None, Some(admin))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let cleared_own = after_clear["picks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["sourceRef"] == json!(pub_ref))
        .unwrap();
    assert_eq!(cleared_own["reads"], Value::Null);
    assert!(cleared_own["sourceMeta"].is_object());
    assert_eq!(cleared_own["sourceMeta"]["views"], Value::Null);
    assert_eq!(cleared_own["sourceMeta"]["coverClickRate"], json!(9.8));
}

async fn assert_primary_selection_and_claims(db: &Database, domain: Uuid, fx: &PrimaryFixtures) {
    let Selection::Selected(report) = select_week_with_policy(db, domain, Some(WEEK_AT), None)
        .await
        .unwrap()
    else {
        panic!("expected Selected for multi-source week");
    };
    assert_eq!(report.picked, 6);
    let summary = report.bucket_summary.as_ref().expect("bucket summary");
    assert_eq!(summary.policy_version_no, 1);
    assert_eq!(summary.manual_picked, 1);
    assert_eq!(
        summary.targets,
        BucketCounts {
            own_hit: 3,
            external_hit: 1,
            comment_problem: 1,
        }
    );
    assert_eq!(
        summary.direct_picked,
        BucketCounts {
            own_hit: 2,
            external_hit: 1,
            comment_problem: 1,
        }
    );
    assert_eq!(
        summary.fallback_picked,
        BucketCounts {
            own_hit: 0,
            external_hit: 1,
            comment_problem: 0,
        }
    );
    assert_eq!(summary.shortfalls, BucketCounts::default());

    let mut tx = db.pool().begin().await.unwrap();
    let payload = decisions(&mut tx, domain, WEEK_KEY, None, true, None, Some(fx.admin))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(payload["validPicks"], json!(6));
    assert_eq!(
        payload["bySource"],
        json!({"ownHit": 2, "externalHit": 2, "commentProblem": 1, "manualSeed": 1})
    );
    let picks = payload["picks"].as_array().unwrap();
    assert_eq!(picks.len(), 6);
    assert_eq!(picks[0]["sourceKind"], json!("manual_seed"));
    assert_eq!(picks[1]["sourceRef"], json!(fx.own_top));
    assert_eq!(picks[1]["reads"], json!(8_000));
    assert_eq!(picks[1]["sourceMeta"]["coverClickRate"], json!(12.5));
    assert_eq!(picks[2]["sourceMeta"]["coverClickRate"], Value::Null);
    assert_eq!(picks[3]["sourceRef"], json!(fx.ext_1));
    assert_eq!(picks[3]["fallbackFrom"], Value::Null);
    assert_eq!(picks[4]["sourceRef"], json!(fx.ext_2));
    assert_eq!(picks[4]["fallbackFrom"], json!("own_hit"));
    assert_eq!(picks[5]["sourceKind"], json!("comment_problem"));

    let own_pick_ref: Uuid = serde_json::from_value(picks[1]["pickRef"].clone()).unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let c1 = execute_in(
        &mut tx,
        fx.admin,
        "管理员小王",
        Uuid::new_v4(),
        &Command::Claim { pick: own_pick_ref },
    )
    .await
    .unwrap();
    let c2 = execute_in(
        &mut tx,
        fx.operator_b,
        "运营小李",
        Uuid::new_v4(),
        &Command::Claim { pick: own_pick_ref },
    )
    .await
    .unwrap();
    assert_eq!((c1.status, c2.status), (200, 200));
    assert_eq!(c2.body["pick"]["owners"].as_array().unwrap().len(), 2);
    assert_ne!(
        c1.body["pick"]["draft"]["creationWorkRef"],
        c2.body["pick"]["draft"]["creationWorkRef"]
    );
    tx.commit().await.unwrap();
}

async fn assert_candidate_details_and_missing_metrics(
    db: &Database,
    domain: Uuid,
    fx: &PrimaryFixtures,
) {
    let (title, metrics): (String, Value) = sqlx::query_as(
        "SELECT display_title, metrics FROM linggan_topic_pool_candidate
          WHERE domain_ref=$1 AND source_kind='own_hit' AND source_ref=$2",
    )
    .bind(domain)
    .bind(fx.own_top)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let item = crate::opportunity::v2_read::read_item_detail_for(
        db,
        domain,
        SourceKind::OwnHit,
        fx.own_top,
        "current",
        None,
    )
    .await
    .unwrap();
    assert_eq!(title, "我方爆款一：八千阅读拆解");
    assert_eq!(item["title"], title);
    assert_eq!(item["detail"]["body"], "合成正文");
    for (name, expected) in [
        ("likes", json!(0)),
        ("collects", Value::Null),
        ("comments", Value::Null),
    ] {
        assert_eq!(metrics.get(name), Some(&expected));
        assert_eq!(item["detail"].get(name), Some(&expected));
    }

    let (own2_ctr, ext2_comments): (Value, Value) = sqlx::query_as(
        "SELECT
            (SELECT metrics->'coverClickRate' FROM linggan_topic_pool_candidate
              WHERE domain_ref=$1 AND source_kind='own_hit' AND source_ref=$2),
            (SELECT metrics->'comments' FROM linggan_topic_pool_candidate
              WHERE domain_ref=$1 AND source_kind='external_hit' AND source_ref=$3)",
    )
    .bind(domain)
    .bind(fx.own_second)
    .bind(fx.ext_2)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(own2_ctr, Value::Null);
    assert_eq!(ext2_comments, Value::Null);
}

#[tokio::test]
#[ignore = "requires scripts/test-opportunity-postgres.sh and an isolated PostgreSQL proof database"]
async fn multi_source_topic_pool_selection_commands_and_withdrawals() {
    let domain = ADHD_DOMAIN_REF.parse::<Uuid>().unwrap();
    let db = isolated_proof_schema(
        &std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").expect("owned proof database"),
        "topic_pool_multi_source",
        FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let fx = seed_primary_domain(&db, domain).await;

    // P1-5: invalid calendar date must reject in Rust without poisoning the caller's transaction.
    let mut tx = db.pool().begin().await.unwrap();
    assert!(matches!(
        create_manual_seed_in(
            &mut tx,
            domain,
            fx.admin,
            &ManualSeedInput {
                title: "非法日期测试".into(),
                angle: None,
                reference_url: None,
                note: None,
                priority_week: Some("2026-02-30".into()),
            },
        )
        .await,
        Err(TopicPoolError::InvalidManualSeed(_))
    ));
    let alive: i32 = sqlx::query_scalar("SELECT 1").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(alive, 1);
    tx.rollback().await.unwrap();

    // P0-1: before pool refresh runs, fresh comment snapshot + unrefreshed non-comment supply defers.
    assert!(matches!(
        select_week_with_policy(&db, domain, Some(WEEK_AT), None)
            .await
            .unwrap(),
        Selection::Deferred(_)
    ));

    let pool_first = refresh_topic_pool_candidates_at(&db, domain, Some(WEEK_AT))
        .await
        .unwrap();
    assert!(pool_first.changed);
    assert_eq!(pool_first.counts["ownHit"], json!(2));
    assert_eq!(pool_first.counts["externalHit"], json!(3));
    assert_eq!(pool_first.counts["manualSeed"], json!(1));
    let pool_repeat = refresh_topic_pool_candidates_at(&db, domain, Some(WEEK_AT))
        .await
        .unwrap();
    assert!(!pool_repeat.changed);
    assert_eq!(pool_repeat.snapshot_ref, pool_first.snapshot_ref);

    assert_candidate_details_and_missing_metrics(&db, domain, &fx).await;
    assert_primary_selection_and_claims(&db, domain, &fx).await;

    let current_monday: String = sqlx::query_scalar(
        "SELECT to_char(date_trunc('week', statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date, 'YYYY-MM-DD')",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let current_at: String = sqlx::query_scalar(
        "SELECT (date_trunc('week', statement_timestamp() AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'Asia/Shanghai' + interval '2 hours')::text",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    refresh_at(&db, domain, Some(&current_at)).await.unwrap();
    refresh_topic_pool_candidates_at(&db, domain, Some(&current_at))
        .await
        .unwrap();
    assert!(matches!(
        select_week_with_policy(&db, domain, Some(&current_at), None)
            .await
            .unwrap(),
        Selection::Selected(_)
    ));

    assert_withdrawal_masking(&db, domain, &fx).await;
    assert_secondary_domain_and_backfill(&db, &fx, &current_monday, &current_at).await;
}
