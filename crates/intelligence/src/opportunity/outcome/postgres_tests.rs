use super::*;
use crate::opportunity::{
    topic_pool::{
        ManualSeedInput, SourceKind, TopicPoolPolicyUpdate, create_manual_seed_in,
        refresh_topic_pool_candidates_at, save_policy_in,
    },
    v2_commands::{Command, CorrectionReason, execute_in},
    v2_read::{read_item_detail_for, read_week_for},
    v2_refresh::tests::FULL_MIGRATIONS,
    weekly_selection::{
        MIN_EXPLORATION, Selection, create_idea,
        protection::{AutoProtection, NotEvaluable, ProtectionRule},
        select_week_with_policy,
    },
};
use linggan_storage_postgres::{Database, testing::isolated_proof_schema};

struct FixtureEnv {
    db: Database,
    domain: Uuid,
    member: Uuid,
    account: Uuid,
}

async fn setup_env(schema_name: &str) -> FixtureEnv {
    let db = isolated_proof_schema(
        &std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").expect("owned proof database"),
        schema_name,
        FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let domain = Uuid::new_v4();
    let member = Uuid::new_v4();
    let account = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain(domain_ref,name,status) VALUES($1,'回流证明域','active')")
        .bind(domain)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ops_member
            (member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES($1,$2,'运营测试员','admin','active','fixture-no-login',now())",
    )
    .bind(member)
    .bind(format!("{member}@test.invalid"))
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ops_account
            (account_ref,source_system,source_record_id,domain_ref,ledger_state,platform,account_name,
             status,is_retained,profile_link_state,review_status,native_record_state,native_version,
             native_created_by_member_ref,native_updated_by_member_ref)
         VALUES($1,'linggan_native',$1::text,$2,'native_active','xhs','测试官方号',
                'active',true,'missing','confirmed','active',1,$3,$3)",
    )
    .bind(account)
    .bind(domain)
    .bind(member)
    .execute(db.pool())
    .await
    .unwrap();
    FixtureEnv {
        db,
        domain,
        member,
        account,
    }
}

async fn seed_publication_days_ago(
    env: &FixtureEnv,
    days_ago: i32,
    views: Option<i64>,
    cleared: bool,
) -> Uuid {
    let (pub_ts, pub_on): (String, String) = sqlx::query_as(
        "SELECT (to_jsonb((statement_timestamp() - make_interval(days => $1)) AT TIME ZONE 'UTC') #>> '{}') || 'Z',
                to_char((statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date - $1, 'YYYY-MM-DD')",
    )
    .bind(days_ago)
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    seed_publication_at(env, &pub_ts, &pub_on, views, cleared).await
}

async fn seed_publication_at(
    env: &FixtureEnv,
    published_at: &str,
    published_on: &str,
    views: Option<i64>,
    cleared: bool,
) -> Uuid {
    let pub_ref = Uuid::new_v4();
    let url = format!("https://example.test/post/{pub_ref}");
    sqlx::query(
        "INSERT INTO linggan_ops_publication
            (publication_ref,source_system,source_record_id,account_ref,platform,publication_url,canonical_url,
             content_id_state,published_at,published_date_state,entry_source,review_status,native_record_state,
             native_version,native_publisher_member_ref,native_registered_by_member_ref,native_business_domain_ref,
             native_published_on,native_published_precision)
         VALUES($1,'linggan_native',$1::text,$2,'xhs',$3,$3,'pending_match',
                $6::timestamptz,'as_recorded','linggan_ops_manual','confirmed','active',1,$4,$4,$5,
                $7::date,'instant')",
    )
    .bind(pub_ref)
    .bind(env.account)
    .bind(&url)
    .bind(env.member)
    .bind(env.domain)
    .bind(published_at)
    .bind(published_on)
    .execute(env.db.pool())
    .await
    .unwrap();

    if let Some(count) = views {
        let req = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ops_native_write_request
                (request_ref,command_kind,actor_member_ref,payload_sha256,outcome,record_ref,outcome_code)
             VALUES($1,'view_report_record',$2,decode(repeat('33',32),'hex'),'accepted',$3,'saved')",
        )
        .bind(req)
        .bind(env.member)
        .bind(pub_ref)
        .execute(env.db.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_ops_view_report
                (report_ref,publication_ref,report_kind,view_count,source_kind,
                 reported_by_member_ref,request_ref,as_of)
             VALUES(gen_random_uuid(),$1,'value',$2,'linggan_ops_manual',$3,$4,now())",
        )
        .bind(pub_ref)
        .bind(count)
        .bind(env.member)
        .bind(req)
        .execute(env.db.pool())
        .await
        .unwrap();
    }
    if cleared {
        let req = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ops_native_write_request
                (request_ref,command_kind,actor_member_ref,payload_sha256,outcome,record_ref,outcome_code)
             VALUES($1,'view_report_record',$2,decode(repeat('44',32),'hex'),'accepted',$3,'saved')",
        )
        .bind(req)
        .bind(env.member)
        .bind(pub_ref)
        .execute(env.db.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_ops_view_report
                (report_ref,publication_ref,report_kind,view_count,source_kind,
                 reported_by_member_ref,request_ref,as_of)
             VALUES(gen_random_uuid(),$1,'cleared',NULL,'linggan_ops_manual',$2,$3,now())",
        )
        .bind(pub_ref)
        .bind(env.member)
        .bind(req)
        .execute(env.db.pool())
        .await
        .unwrap();
    }
    pub_ref
}

async fn link_pub_to_idea(env: &FixtureEnv, idea_ref: Uuid, pub_ref: Uuid) {
    let work_ref = Uuid::new_v4();
    let rev_ref = Uuid::new_v4();
    let req_ref = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_creation_work(work_ref,domain_ref,saved_by) VALUES($1,$2,'local_machine')")
        .bind(work_ref)
        .bind(env.domain)
        .execute(env.db.pool())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO linggan_creation_revision(revision_ref,work_ref,revision_number,document,document_sha256)
         VALUES($1,$2,1,jsonb_build_object('ideaRef',$3,'accountRef',$4),repeat('a',64))",
    )
    .bind(rev_ref)
    .bind(work_ref)
    .bind(idea_ref)
    .bind(env.account)
    .execute(env.db.pool())
    .await
    .unwrap();
    sqlx::query("UPDATE linggan_creation_work SET current_revision_ref=$1 WHERE work_ref=$2")
        .bind(rev_ref)
        .bind(work_ref)
        .execute(env.db.pool())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO linggan_creation_assets_request(request_ref,kind,command_sha256)
         VALUES($1,'publication_link',repeat('b',64))",
    )
    .bind(req_ref)
    .execute(env.db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_creation_publication_link
            (link_ref,request_ref,work_ref,revision_ref,publication_ref,linked_by)
         VALUES(gen_random_uuid(),$1,$2,$3,$4,'local_machine')",
    )
    .bind(req_ref)
    .bind(work_ref)
    .bind(rev_ref)
    .bind(pub_ref)
    .execute(env.db.pool())
    .await
    .unwrap();
}

async fn seed_picked_manual_seed(env: &FixtureEnv, week: &str, rank: i32, title: &str) -> (Uuid, Uuid) {
    let mut tx = env.db.pool().begin().await.unwrap();
    let seed = create_manual_seed_in(
        &mut tx,
        env.domain,
        env.member,
        &ManualSeedInput {
            title: title.into(),
            angle: None,
            reference_url: None,
            note: None,
            priority_week: None,
        },
    )
    .await
    .unwrap();
    let idea_ref = create_idea(&mut tx, env.domain, title.into())
        .await
        .unwrap();
    let pick_ref = Uuid::new_v4();
    let why = json!({
        "demand": { "recentNew": null, "total": null },
        "gap": { "kind": null, "externalCount": null, "externalTopLikes": null, "ownCount": null, "ownTopReads": null },
        "feasible": { "validAngles": null, "anglesPending": false, "draft": "not_generated" },
        "rank": { "position": rank, "quota": 20, "inQueue": false },
        "backfill": null,
        "source": { "kind": "manual_seed", "sourceRef": seed.seed_ref, "bucketRank": rank, "fallbackFrom": null, "metrics": {} }
    });
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
            (decision_ref,request_ref,domain_ref,source_kind,source_ref,problem_ref,week,result,
             matched_rule,policy_version,actor_type,rank_position,creation_idea_ref,why_facts)
         VALUES($1,gen_random_uuid(),$2,'manual_seed',$3,NULL,$4::date,'picked',
                'fixture','opportunity-v2-a3.v2','system',$5,$6,$7)",
    )
    .bind(pick_ref)
    .bind(env.domain)
    .bind(seed.seed_ref)
    .bind(week)
    .bind(rank)
    .bind(idea_ref)
    .bind(why)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (pick_ref, idea_ref)
}

async fn assert_auto_protection_triggers_and_caps_quota() {
    let env2 = setup_env("opportunity_v2_auto_protection_live").await;
    let mut tx = env2.db.pool().begin().await.unwrap();
    save_policy_in(
        &mut tx,
        env2.domain,
        Some(env2.member),
        &TopicPoolPolicyUpdate {
            weekly_quota: 20,
            own_hit_pct: 50,
            external_hit_pct: 30,
            comment_problem_pct: 20,
            own_hit_min_views: 5000,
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

    let (_p, idea_zero) = seed_picked_manual_seed(&env2, "2026-10-19", 1, "历史零命中母题").await;
    for _ in 0..20 {
        let p = seed_publication_at(&env2, "2026-10-22T04:00:00Z", "2026-10-22", Some(800), false)
            .await;
        link_pub_to_idea(&env2, idea_zero, p).await;
    }

    let mut tx = env2.db.pool().begin().await.unwrap();
    for idx in 1..=12 {
        create_manual_seed_in(
            &mut tx,
            env2.domain,
            env2.member,
            &ManualSeedInput {
                title: format!("待选人工加塞 #{idx}"),
                angle: None,
                reference_url: None,
                note: None,
                priority_week: Some("2026-11-09".into()),
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let at = "2026-11-10T00:00:00Z";
    refresh_topic_pool_candidates_at(&env2.db, env2.domain, Some(at))
        .await
        .unwrap();
    let Selection::Selected(report) =
        select_week_with_policy(&env2.db, env2.domain, Some(at), None)
            .await
            .unwrap()
    else {
        panic!("expected week 2026-11-09 to select");
    };
    assert_eq!(
        report.protection,
        AutoProtection::Triggered {
            rule: ProtectionRule::ZeroHits15
        }
    );
    assert_eq!(report.picked, usize::try_from(MIN_EXPLORATION).unwrap());
    assert_eq!(report.queued, 4);
}

async fn assert_protection_state_matrix() {
    let env = setup_env("opportunity_v2_protection_matrix").await;
    let (_p, idea) = seed_picked_manual_seed(&env, "2026-10-05", 1, "保护状态矩阵母题").await;

    // 19 mature publications -> BelowMinPublished (global 20-publication gate).
    for _ in 0..18 {
        let p = seed_publication_at(&env, "2026-10-18T04:00:00Z", "2026-10-18", Some(800), false)
            .await;
        link_pub_to_idea(&env, idea, p).await;
    }
    let hit1 = seed_publication_at(&env, "2026-10-18T04:00:00Z", "2026-10-18", Some(6_500), false)
        .await;
    link_pub_to_idea(&env, idea, hit1).await;

    let mut tx = env.db.pool().begin().await.unwrap();
    let below = evaluate_weekly_protection(&mut tx, env.domain, "2026-11-09", "2026-11-10T00:00:00Z", 5_000)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        below,
        AutoProtection::NotEvaluable {
            reason: NotEvaluable::BelowMinPublished
        }
    );

    // Add 1 more mature opp publication (20 total, 1/20 = 5% hit rate) on 2026-10-18.
    // Seed 2 otherSources pubs ONLY in the current window (2026-11-01, mature as of 2026-11-10,
    // NOT in previous window 2026-10-05..2026-11-01 as of 2026-11-03): 1/2 = 50% hit rate.
    // Current gap >= 10pp, previous otherSources = None -> WaitingForSecondWeek.
    let miss20 = seed_publication_at(&env, "2026-10-18T04:00:00Z", "2026-10-18", Some(900), false)
        .await;
    link_pub_to_idea(&env, idea, miss20).await;
    let _cur_other_hit =
        seed_publication_at(&env, "2026-11-01T04:00:00Z", "2026-11-01", Some(7_000), false).await;
    let _cur_other_miss =
        seed_publication_at(&env, "2026-11-01T04:00:00Z", "2026-11-01", Some(900), false).await;

    let mut tx = env.db.pool().begin().await.unwrap();
    let waiting = evaluate_weekly_protection(&mut tx, env.domain, "2026-11-09", "2026-11-10T00:00:00Z", 5_000)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(waiting, AutoProtection::WaitingForSecondWeek);

    // Seed 2 otherSources pubs in previous window (2026-10-20, mature as of 2026-11-03): 1/2 = 50%.
    // Now BOTH consecutive rolling 4-week windows have lifetime >= 20 and gap >= 10pp -> GapTwoWeeks.
    let _prev_other_hit =
        seed_publication_at(&env, "2026-10-20T04:00:00Z", "2026-10-20", Some(8_000), false).await;
    let _prev_other_miss =
        seed_publication_at(&env, "2026-10-20T04:00:00Z", "2026-10-20", Some(800), false).await;

    let mut tx = env.db.pool().begin().await.unwrap();
    let triggered =
        evaluate_weekly_protection(&mut tx, env.domain, "2026-11-09", "2026-11-10T00:00:00Z", 5_000)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        triggered,
        AutoProtection::Triggered {
            rule: ProtectionRule::GapTwoWeeks
        }
    );
}

async fn assert_rolling_performance_and_commands(
    env: &FixtureEnv,
    pick_hit: Uuid,
    unknown_week: &str,
    target_week: &str,
    pending_week: &str,
) {
    let current_page = read_week_for(&env.db, env.domain, "current", Some(env.member))
        .await
        .unwrap();
    assert_eq!(current_page["performance"]["opportunity"]["published"], json!(6));
    assert_eq!(current_page["performance"]["opportunity"]["hits"], json!(2));
    let opp_rate = current_page["performance"]["opportunity"]["hitRate"]
        .as_f64()
        .unwrap();
    assert!((opp_rate - (2.0 / 6.0)).abs() < 1e-9);
    assert_eq!(
        current_page["performance"]["opportunity"]["pendingMaturity"],
        json!(6)
    );
    assert_eq!(
        current_page["performance"]["bySource"]["manualSeed"]["published"],
        json!(6)
    );
    assert_eq!(
        current_page["performance"]["bySource"]["manualSeed"]["hits"],
        json!(2)
    );
    assert_eq!(
        current_page["performance"]["bySource"]["ownHit"]["published"],
        Value::Null
    );

    // Withdrawn pick's 9,500-view publication is excluded from BOTH opportunity and otherSources.
    assert_eq!(current_page["performance"]["otherSources"]["published"], json!(2));
    assert_eq!(current_page["performance"]["otherSources"]["hits"], json!(1));
    assert_eq!(current_page["performance"]["otherSources"]["hitRate"], json!(0.5));
    assert_eq!(
        current_page["performance"]["otherSources"]["label"],
        json!("未关联选题池的运营自选发稿")
    );

    let weeks = current_page["performance"]["weeks"].as_array().unwrap();
    let week_by = |w: &str| weeks.iter().find(|row| row["week"] == json!(w)).unwrap();

    let target_row = week_by(target_week);
    assert_eq!(target_row["picked"], json!(8));
    assert_eq!(target_row["hit"], json!(2));
    assert_eq!(target_row["publishedMiss"], json!(1));
    assert_eq!(target_row["withdrawnUnpublished"], json!(0));

    // Mature week whose only published post has unknown views must NOT coerce hit/miss to 0.
    let unknown_row = week_by(unknown_week);
    assert_eq!(unknown_row["picked"], json!(1));
    assert_eq!(unknown_row["hit"], Value::Null);
    assert_eq!(unknown_row["publishedMiss"], Value::Null);
    assert_eq!(unknown_row["withdrawnUnpublished"], json!(0));

    // Immature week must NOT coerce hit/miss to 0.
    let pending_row = week_by(pending_week);
    assert_eq!(pending_row["picked"], json!(1));
    assert_eq!(pending_row["hit"], Value::Null);
    assert_eq!(pending_row["publishedMiss"], Value::Null);

    // Verify v2_commands on a `hit` card: claim rejected (409), record_wrong allowed (200).
    let mut tx = env.db.pool().begin().await.unwrap();
    let claim_reply = execute_in(
        &mut tx,
        env.member,
        "运营测试员",
        Uuid::new_v4(),
        &Command::Claim { pick: pick_hit },
    )
    .await
    .unwrap();
    assert_eq!(claim_reply.status, 409);
    let correct_reply = execute_in(
        &mut tx,
        env.member,
        "运营测试员",
        Uuid::new_v4(),
        &Command::Correct {
            pick: pick_hit,
            reason: CorrectionReason::AngleUnfit,
            note: Some("事后复盘记录角度偏差".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(correct_reply.status, 200);
    tx.commit().await.unwrap();
}

struct TargetWeekPicks {
    hit: Uuid,
    miss: Uuid,
    unknown: Uuid,
    pending: Uuid,
    multi: Uuid,
    miss_immature: Uuid,
    miss_unknown: Uuid,
    withdrawn: Uuid,
    withdrawn_seed: Uuid,
}

async fn seed_target_week_picks(env: &FixtureEnv, target_week: &str) -> TargetWeekPicks {
    let (hit, idea_hit) = seed_picked_manual_seed(env, target_week, 1, "命中选题").await;
    let (miss, idea_miss) = seed_picked_manual_seed(env, target_week, 2, "未命中选题").await;
    let (unknown, idea_unknown) =
        seed_picked_manual_seed(env, target_week, 3, "阅读未知选题").await;
    let (pending, idea_pending) =
        seed_picked_manual_seed(env, target_week, 4, "待成熟选题").await;
    let (multi, idea_multi) =
        seed_picked_manual_seed(env, target_week, 5, "多人发布一中一未中").await;
    let (miss_immature, idea_mi) =
        seed_picked_manual_seed(env, target_week, 6, "多人发布一未中一待成熟").await;
    let (miss_unknown, idea_mu) =
        seed_picked_manual_seed(env, target_week, 7, "多人发布一未中一未知").await;
    let (withdrawn, idea_withdrawn) =
        seed_picked_manual_seed(env, target_week, 8, "撤回带稿选题").await;
    let withdrawn_seed: Uuid = sqlx::query_scalar(
        "SELECT source_ref FROM linggan_opportunity_v2_decision WHERE decision_ref = $1",
    )
    .bind(withdrawn)
    .fetch_one(env.db.pool())
    .await
    .unwrap();

    link_pub_to_idea(env, idea_hit, seed_publication_days_ago(env, 12, Some(8_500), false).await).await;
    link_pub_to_idea(env, idea_miss, seed_publication_days_ago(env, 12, Some(1_200), false).await).await;
    link_pub_to_idea(env, idea_unknown, seed_publication_days_ago(env, 12, Some(9_999), true).await).await;
    link_pub_to_idea(env, idea_pending, seed_publication_days_ago(env, 2, Some(9_000), false).await).await;
    link_pub_to_idea(env, idea_multi, seed_publication_days_ago(env, 12, Some(1_200), false).await).await;
    link_pub_to_idea(env, idea_multi, seed_publication_days_ago(env, 12, Some(7_500), false).await).await;
    link_pub_to_idea(env, idea_mi, seed_publication_days_ago(env, 12, Some(1_200), false).await).await;
    link_pub_to_idea(env, idea_mi, seed_publication_days_ago(env, 2, Some(9_000), false).await).await;
    link_pub_to_idea(env, idea_mu, seed_publication_days_ago(env, 12, Some(1_200), false).await).await;
    link_pub_to_idea(env, idea_mu, seed_publication_days_ago(env, 12, Some(9_999), true).await).await;
    link_pub_to_idea(env, idea_withdrawn, seed_publication_days_ago(env, 12, Some(9_500), false).await).await;
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
            (decision_ref,request_ref,domain_ref,source_kind,source_ref,problem_ref,week,result,
             matched_rule,policy_version,actor_type,pick_ref,ineligible_reason)
         SELECT gen_random_uuid(),gen_random_uuid(),domain_ref,source_kind,source_ref,problem_ref,week,
                'withdrawn','fixture_withdraw',policy_version,'system',decision_ref,'guardrail_blocked'
         FROM linggan_opportunity_v2_decision WHERE decision_ref = $1",
    )
    .bind(withdrawn)
    .execute(env.db.pool())
    .await
    .unwrap();

    TargetWeekPicks {
        hit,
        miss,
        unknown,
        pending,
        multi,
        miss_immature,
        miss_unknown,
        withdrawn,
        withdrawn_seed,
    }
}

#[tokio::test]
#[ignore = "requires scripts/test-opportunity-postgres.sh and an isolated PostgreSQL proof database"]
async fn outcome_feedback_hit_miss_maturity_and_auto_protection() {
    let env = setup_env("opportunity_v2_outcome_feedback").await;

    let (unknown_week, target_week, pending_week, unknown_pub_ts, unknown_pub_on): (
        String,
        String,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT to_char(cur - 21, 'YYYY-MM-DD'),
                to_char(cur - 14, 'YYYY-MM-DD'),
                to_char(cur - 7,  'YYYY-MM-DD'),
                (to_jsonb(((cur - 20)::timestamp AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'UTC') #>> '{}') || 'Z',
                to_char(cur - 20, 'YYYY-MM-DD')
         FROM (SELECT date_trunc('week', statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date AS cur) t",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();

    for (week, picked_count) in [(&unknown_week, 1), (&target_week, 8), (&pending_week, 1)] {
        sqlx::query(
            "INSERT INTO linggan_opportunity_v2_selection_week
                (domain_ref,week,snapshot_ref,policy_version,quota,picked_at,report)
             VALUES($1,$2::date,gen_random_uuid(),'opportunity-v2-a3.v2',20,statement_timestamp()-interval '14 days',
                    jsonb_build_object('picked',$3,'protection',jsonb_build_object('state','not_evaluable','reason','no_published_data')))",
        )
        .bind(env.domain)
        .bind(week)
        .bind(picked_count)
        .execute(env.db.pool())
        .await
        .unwrap();
    }

    let p = seed_target_week_picks(&env, &target_week).await;
    let (_pick_unk_wk, idea_unk_wk) =
        seed_picked_manual_seed(&env, &unknown_week, 1, "成熟周全未知阅读选题").await;
    let (_pick_pend_wk, idea_pend_wk) =
        seed_picked_manual_seed(&env, &pending_week, 1, "未成熟周在途选题").await;
    let pub_unk_wk =
        seed_publication_at(&env, &unknown_pub_ts, &unknown_pub_on, Some(9_999), true).await;
    link_pub_to_idea(&env, idea_unk_wk, pub_unk_wk).await;
    link_pub_to_idea(
        &env,
        idea_pend_wk,
        seed_publication_days_ago(&env, 2, Some(8_800), false).await,
    )
    .await;

    // Seed 2 unlinked control-group ("otherSources") publications: 1 hit (6,000), 1 miss (1,000).
    let _other_hit = seed_publication_days_ago(&env, 11, Some(6_000), false).await;
    let _other_miss = seed_publication_days_ago(&env, 11, Some(1_000), false).await;

    let page = read_week_for(&env.db, env.domain, &target_week, Some(env.member))
        .await
        .unwrap();
    assert_eq!(page["weekStats"]["published"], json!(7));

    let picks = page["picks"].as_array().unwrap();
    let by_ref = |id: Uuid| picks.iter().find(|row| row["pickRef"] == json!(id)).unwrap();
    assert_eq!(by_ref(p.hit)["status"], json!("hit"));
    assert_eq!(by_ref(p.hit)["reads"], json!(8_500));
    assert_eq!(by_ref(p.hit)["actions"], json!(["record_wrong"]));
    assert_eq!(by_ref(p.miss)["status"], json!("miss"));
    assert_eq!(by_ref(p.miss)["reads"], json!(1_200));
    assert_eq!(by_ref(p.unknown)["status"], json!("published"));
    assert_eq!(by_ref(p.unknown)["reads"], Value::Null);
    assert_eq!(by_ref(p.pending)["status"], json!("published"));
    assert_eq!(by_ref(p.pending)["reads"], json!(9_000));
    assert_eq!(by_ref(p.multi)["status"], json!("hit"));
    assert_eq!(by_ref(p.multi)["reads"], json!(7_500));
    assert_eq!(by_ref(p.miss_immature)["status"], json!("published"));
    assert_eq!(by_ref(p.miss_immature)["reads"], json!(9_000));
    assert_eq!(by_ref(p.miss_unknown)["status"], json!("published"));
    assert_eq!(by_ref(p.miss_unknown)["reads"], json!(1_200));
    assert!(!picks.iter().any(|row| row["pickRef"] == json!(p.withdrawn)));
    let withdrawn_detail = read_item_detail_for(
        &env.db,
        env.domain,
        SourceKind::ManualSeed,
        p.withdrawn_seed,
        &target_week,
        Some(env.member),
    )
    .await
    .unwrap();
    assert_eq!(withdrawn_detail["pick"]["status"], json!("withdrawn"));
    assert_eq!(withdrawn_detail["pick"]["reads"], Value::Null);

    assert_rolling_performance_and_commands(&env, p.hit, &unknown_week, &target_week, &pending_week).await;
    assert_protection_state_matrix().await;
    assert_auto_protection_triggers_and_caps_quota().await;
}
