use super::*;

pub(super) async fn assert_comment_page(proof: &Proof) {
    let Proof {
        db, domain, work, ..
    } = proof;
    let target = json!({"contentExternalId":WORK});
    let records=(0..27).map(|i|json!({
        "kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":WORK},
        "payload":{"commentId":format!("page-{i:02}"),"noteId":WORK,
            "text":format!("第{i}条记录里，孩子能讲思路但是写第一行会停。"),
            "authorId":format!("page-reader-{i:02}")}
    })).collect();
    fixture::submit_custom_package(
        db,
        "xhs",
        &["comments"],
        target.clone(),
        "comments",
        "xhs",
        json!({"target":target,"layers":[fixture::coverage_layer("comments",27)]}),
        records,
    )
    .await;
    schedule::tick(db, Some(*domain)).await.unwrap();
    let (count,latest_received):(i64,bool)=sqlx::query_as(
        "SELECT count(*),bool_and((detail->>'received_at')::timestamptz>(detail->>'observed_at')::timestamptz)
         FROM insights_research_need WHERE work_ref=$1 AND lane='B' AND state='handed_off' AND target_key LIKE 'page-%'",
    ).bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!((count, latest_received), (27, true));
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
                 VALUES($1,'page-00','事务回滚测试')").bind(work).execute(&mut *tx).await.unwrap();
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM insights_research_change WHERE work_ref=$1
            AND target_key='page-00' AND source_kind='restriction')",
        )
        .bind(work)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    );
    tx.rollback().await.unwrap();
    assert!(
        !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM insights_research_change WHERE work_ref=$1
            AND target_key='page-00' AND source_kind='restriction')",
        )
        .bind(work)
        .fetch_one(db.pool())
        .await
        .unwrap()
    );
    assert_eq!(current(db, "page-00").await.1, "handed_off");
}

async fn detail(
    db: &Database,
    native_id: &str,
    author: Option<&str>,
    likes: i64,
    body: &str,
    time: &str,
) -> Uuid {
    let mut payload = json!({"title":"口述与写下来的差异","bodyText":body,"likes":likes,"collects":1,"comments":1});
    if let Some(author) = author {
        payload["authorId"] = json!(author);
    }
    fixture::submit_package_at(db,"content_detail",json!({"contentExternalId":native_id}),json!({
        "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":native_id},"payload":payload,
    }),time).await;
    sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(native_id)
    .fetch_one(db.pool())
    .await
    .unwrap()
}

async fn grant(db: &Database, work: Uuid, domain: Uuid, role: &str) {
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref)
        SELECT gen_random_uuid(),public_ref,$2,$3,'domain_research','legacy_domain_migration',first_package_ref
        FROM linggan_material_content WHERE public_ref=$1")
        .bind(work).bind(domain).bind(role).execute(db.pool()).await.unwrap();
}

pub(super) async fn assert_retry_and_unknown_author(proof: &Proof) {
    const NATIVE_ID: &str = "00000000000000000b110002";
    let Proof { db, domain, .. } = proof;
    let work = detail(db, NATIVE_ID, None, 2, "这次先记录空白。", TIME).await;
    grant(db, work, *domain, "primary").await;
    fixture::submit_package_at(db,"comments",json!({"contentExternalId":NATIVE_ID}),json!({
        "kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":NATIVE_ID},
        "payload":{"noteId":NATIVE_ID,"commentId":"author-unknown","text":"原来的困难是没有人提示。","authorId":"reader"},
    }),TIME).await;
    // Another work's valid event still runs while this change waits for its profile.
    comment(
        db,
        "before-retry",
        "我能写，但常常写丢第二行",
        Some("other-reader"),
        None,
        TIME,
    )
    .await;
    schedule::tick(db, Some(*domain)).await.unwrap();
    assert_eq!(current(db, "before-retry").await.1, "handed_off");
    let state:(String,String,i32)=sqlx::query_as(
        "SELECT state,reason,attempts FROM insights_research_change WHERE work_ref=$1 AND target_key='author-unknown'",
    ).bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!(state, ("retry".into(), "profile_not_projected".into(), 1));
    advance(db, None).await.unwrap();
    sqlx::query("UPDATE insights_research_change SET next_check_at=scope_001_now() WHERE work_ref=$1 AND state='retry'")
        .bind(work).execute(db.pool()).await.unwrap();
    schedule::tick(db, Some(*domain)).await.unwrap();
    assert_eq!(current(db, "author-unknown").await.2, "work_author_unknown");
    detail(
        db,
        NATIVE_ID,
        Some("late-creator"),
        2,
        "这次先记录空白。",
        "2026-10-22T12:00:00Z",
    )
    .await;
    schedule::tick(db, Some(*domain)).await.unwrap();
    assert_eq!(current(db, "author-unknown").await.1, "handed_off");
}

pub(super) async fn assert_auto_requalification_and_reconcile(proof: &Proof) {
    let Proof {
        db, domain, work, ..
    } = proof;
    let input = "先口述，再写下第一行。";
    detail(
        db,
        WORK,
        Some("creator"),
        700,
        input,
        "2026-10-23T10:00:00Z",
    )
    .await;
    advance(db, None).await.unwrap();
    schedule::tick(db, Some(*domain)).await.unwrap();
    let needs: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT n.need_ref,n.input_basis FROM insights_research_need n
         JOIN insights_research_demand d USING(need_ref)
         WHERE d.source_kind='auto' AND d.state='active' AND n.work_ref=$1 ORDER BY n.question_key",
    )
    .bind(work)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(needs.len(), 2);
    let before = needs[0].1.clone();
    detail(
        db,
        WORK,
        Some("creator"),
        720,
        "这次先写两步，再讲出来。",
        "2026-10-23T11:00:00Z",
    )
    .await;
    // Isolated missing-notification proof: suppress only this material wakeup.
    sqlx::query(
        "UPDATE insights_research_change SET state='blocked',reason='fixture_missing_notification'
                 WHERE work_ref=$1 AND source_kind='material' AND state='received'",
    )
    .bind(work)
    .execute(db.pool())
    .await
    .unwrap();
    schedule::tick(db, Some(*domain)).await.unwrap();
    assert!(sqlx::query_scalar::<_,bool>(
        "SELECT EXISTS(SELECT FROM insights_research_change WHERE work_ref=$1 AND source_kind='reconcile' AND state='received')",
    ).bind(work).fetch_one(db.pool()).await.unwrap());
    schedule::tick(db, Some(*domain)).await.unwrap();
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM insights_research_need WHERE work_ref=$1 AND lane='A'
                     AND input_basis<>$2 AND state IN ('waiting','partial','available'))",
        )
        .bind(work)
        .bind(before)
        .fetch_one(db.pool())
        .await
        .unwrap()
    );
    detail(
        db,
        WORK,
        Some("creator"),
        2,
        "这次先写两步，再讲出来。",
        "2026-10-23T12:00:00Z",
    )
    .await;
    advance(db, None).await.unwrap();
    schedule::tick(db, Some(*domain)).await.unwrap();
    assert_eq!(sqlx::query_scalar::<_,i64>(
        "SELECT count(*) FROM insights_research_demand WHERE source_kind='auto' AND state='active'",
    ).fetch_one(db.pool()).await.unwrap(),0);
}

async fn domain_with_scope(proof: &Proof, name: &str, purpose: &str, role: &str) -> Uuid {
    let Proof {
        db, actor, work, ..
    } = proof;
    let domain: Uuid = sqlx::query_scalar(
        "INSERT INTO observation_domain(domain_ref,name,status)
        VALUES(gen_random_uuid(),$1,'active') RETURNING domain_ref",
    )
    .bind(name)
    .fetch_one(db.pool())
    .await
    .unwrap();
    record_policy(
        db,
        &PolicyCommand {
            event_key: format!("p11:{domain}"),
            actor_ref: *actor,
            domain_ref: domain,
            previous_policy_ref: None,
            purpose: purpose.into(),
            read_enabled: true,
            dispatch_enabled: false,
            reason: "隔离验证".into(),
        },
    )
    .await
    .unwrap();
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(domain).execute(db.pool()).await.unwrap();
    grant(db, *work, domain, role).await;
    domain
}

pub(super) async fn assert_roles_and_member_revocation(proof: &Proof) {
    let Proof {
        db,
        work,
        actor,
        other,
        ..
    } = proof;
    let reference = domain_with_scope(proof, "外域参照", "operating", "reference").await;
    let expression = domain_with_scope(proof, "表达研究域", "expression", "primary").await;
    detail(
        db,
        WORK,
        Some("creator"),
        600,
        "先比两种写法。",
        "2026-10-23T13:00:00Z",
    )
    .await;
    advance(db, None).await.unwrap();
    comment(
        db,
        "expression-boundary",
        "我家写第二行时停住了",
        Some("some-reader"),
        None,
        TIME,
    )
    .await;
    for domain in [reference, expression] {
        schedule::tick(db, Some(domain)).await.unwrap();
    }
    let planned: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT domain_ref,question_key FROM insights_research_need WHERE domain_ref=ANY($1)",
    )
    .bind(&[reference, expression])
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(planned, [(expression, "expression".into())]);

    let profile = sqlx::query_scalar(
        "SELECT profile_ref FROM insights_note_semantic_profile
        WHERE domain_ref=$1 AND subject_ref=$2 AND visible",
    )
    .bind(reference)
    .bind(work)
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("UPDATE linggan_ops_member SET role='operator' WHERE member_ref=$1")
        .bind(other)
        .execute(db.pool())
        .await
        .unwrap();
    let grant_ref: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by)
        VALUES(gen_random_uuid(),$1,$2,$3) RETURNING grant_ref",
    )
    .bind(other)
    .bind(reference)
    .bind(actor)
    .fetch_one(db.pool())
    .await
    .unwrap();
    // A reader grant does not permit changing policy. Nor can the human
    // command be used to impersonate the internal worker principal.
    for actor_ref in [*other, Uuid::nil()] {
        let denied = record_policy(
            db,
            &PolicyCommand {
                actor_ref,
                domain_ref: reference,
                event_key: format!("deny-policy-{actor_ref}"),
                previous_policy_ref: None,
                purpose: "operating".into(),
                read_enabled: true,
                dispatch_enabled: false,
                reason: "隔离权限负例".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            denied,
            linggan_intelligence::insights::research::write::WriteOutcome::Rejected(
                "invalid_actor_or_event"
            )
        );
    }
    let admin_request = register(db, profile, *actor).await;
    let operator_request = register(db, profile, *other).await;
    schedule::tick(db, Some(reference)).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM insights_research_demand WHERE state='active' AND required
         AND component_key='expression' AND request_ref=ANY($1)",
        )
        .bind(&[admin_request, operator_request])
        .fetch_one(db.pool())
        .await
        .unwrap(),
        2
    );
    sqlx::query("UPDATE linggan_cli_research SET revoked_at=scope_001_now(),revoked_by=$2 WHERE grant_ref=$1")
        .bind(grant_ref).bind(actor).execute(db.pool()).await.unwrap();
    schedule::tick(db, Some(reference)).await.unwrap();
    let (admin_status,operator_status):(String,String)=sqlx::query_as(
        "SELECT a.status,b.status FROM insights_research_request a CROSS JOIN insights_research_request b
         WHERE a.request_ref=$1 AND b.request_ref=$2",
    ).bind(admin_request).bind(operator_request).fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        (admin_status.as_str(), operator_status.as_str()),
        ("pending", "blocked")
    );
}

pub(super) async fn assert_row_error_replay(proof: &Proof) {
    let Proof { db, domain, .. } = proof;
    sqlx::raw_sql(
        "CREATE FUNCTION proof_block_one_research_target() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF NEW.target_key='proof-row-error' THEN RAISE EXCEPTION 'synthetic failure'; END IF;
            RETURN NEW;
         END $$;
         CREATE TRIGGER proof_block_one_research_target BEFORE INSERT ON insights_research_need
         FOR EACH ROW EXECUTE FUNCTION proof_block_one_research_target();",
    )
    .execute(db.pool())
    .await
    .unwrap();
    comment(
        db,
        "proof-row-error",
        "孩子写字时有时会停在第一行",
        Some("error-reader"),
        None,
        TIME,
    )
    .await;
    comment(
        db,
        "proof-row-good",
        "孩子写完第一行仍会问下一步",
        Some("good-reader"),
        None,
        TIME,
    )
    .await;
    schedule::tick(db, Some(*domain)).await.unwrap();
    assert_eq!(current(db, "proof-row-good").await.1, "handed_off");
    let failure:(String,String,i32)=sqlx::query_as(
        "SELECT state,reason,attempts FROM insights_research_change WHERE source_kind='comment' AND target_key='proof-row-error'",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(failure, ("retry".into(), "P0001".into(), 1));
    sqlx::raw_sql(
        "DROP TRIGGER proof_block_one_research_target ON insights_research_need;
         DROP FUNCTION proof_block_one_research_target();
         UPDATE insights_research_change SET next_check_at=scope_001_now() WHERE target_key='proof-row-error'",
    ).execute(db.pool()).await.unwrap();
    schedule::tick(db, Some(*domain)).await.unwrap();
    assert_eq!(current(db, "proof-row-error").await.1, "handed_off");
    let attempts:Vec<(String,i32)>=sqlx::query_as(
        "SELECT target_key,attempts FROM insights_research_change
         WHERE source_kind='comment' AND target_key IN ('proof-row-error','proof-row-good') ORDER BY target_key",
    ).fetch_all(db.pool()).await.unwrap();
    assert_eq!(
        attempts,
        [("proof-row-error".into(), 2), ("proof-row-good".into(), 1)]
    );
}

async fn confirm_ownership(db: &Database, native_id: &str) {
    sqlx::query(
        "INSERT INTO insights_ownership_history(platform,native_id,publication_ref)
         VALUES('xhs',$1,gen_random_uuid())",
    )
    .bind(native_id)
    .execute(db.pool())
    .await
    .unwrap();
}

pub(super) async fn assert_unavailable_without_profile(proof: &Proof) {
    const NATIVE_ID: &str = "00000000000000000b110003";
    let Proof { db, domain, .. } = proof;
    let work = detail(db, NATIVE_ID, Some("own-creator"), 2, "我方记录。", TIME).await;
    grant(db, work, *domain, "primary").await;
    confirm_ownership(db, NATIVE_ID).await;
    advance(db, None).await.unwrap();

    let target = json!({"contentExternalId":NATIVE_ID});
    let records = (1..=29)
        .map(|index| {
            json!({
                "kind":"comment",
                "sourceObject":{"platform":"xhs","type":"content","externalId":NATIVE_ID},
                "payload":{"commentId":format!("owned-{index}"),"noteId":NATIVE_ID,
                    "text":"合成留言。","authorId":"reader"},
            })
        })
        .collect();
    fixture::submit_custom_package(
        db,
        "xhs",
        &["comments"],
        target.clone(),
        "comments",
        "xhs",
        json!({"target":target,"layers":[fixture::coverage_layer("comments",29)]}),
        records,
    )
    .await;
    let mut changes: Vec<(Uuid, String)> = sqlx::query_as(
        "UPDATE insights_research_change SET state='retry',reason='profile_not_projected',
             attempts=34,next_check_at=scope_001_now()
         WHERE work_ref=$1 AND source_kind='comment' AND profile_ref IS NULL
         RETURNING change_ref,target_key",
    )
    .bind(work)
    .fetch_all(db.pool())
    .await
    .unwrap();
    changes.sort_unstable();
    assert_eq!(changes.len(), 29);

    for _ in 0..2 {
        schedule::tick(db, Some(*domain)).await.unwrap();
        let blocked: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT change_ref,target_key FROM insights_research_change
             WHERE work_ref=$1 AND source_kind='comment' AND attempts=35
               AND state='blocked' AND reason='scope_unavailable' AND next_check_at IS NULL
             ORDER BY change_ref",
        )
        .bind(work)
        .fetch_all(db.pool())
        .await
        .unwrap();
        assert_eq!(blocked, changes);
    }
    let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_material_comment WHERE content_public_ref=$1),
                (SELECT count(*) FROM insights_research_need WHERE work_ref=$1),
                (SELECT count(*) FROM insights_research_dispatch_job),
                (SELECT count(*) FROM linggan_ai_batch),
                (SELECT count(*) FROM linggan_model_invocation)",
    )
    .bind(work)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(counts, (29, 0, 0, 0, 0));
}

pub(super) async fn assert_unavailable_with_profile(proof: &Proof) {
    let Proof {
        db,
        domain,
        profile,
        actor,
        ..
    } = proof;
    let request = register(db, *profile, *actor).await;
    schedule::tick(db, Some(*domain)).await.unwrap();
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM insights_research_demand WHERE request_ref=$1 AND state='active'",
    )
    .bind(request)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(active, 2);

    confirm_ownership(db, WORK).await;
    comment(
        db,
        "scope-withdrawal",
        "作品失去合法用途后的合成留言。",
        Some("reader"),
        None,
        TIME,
    )
    .await;
    schedule::tick(db, Some(*domain)).await.unwrap();
    let (status, reason, ended_demands): (String, String, i64) = sqlx::query_as(
        "SELECT q.status,q.reason,(SELECT count(*) FROM insights_research_demand d
          JOIN insights_research_need n USING(need_ref)
          WHERE d.request_ref=q.request_ref AND d.state='ended' AND d.ended_at IS NOT NULL
            AND n.state='blocked' AND n.reason='scope_unavailable')
         FROM insights_research_request q WHERE q.request_ref=$1",
    )
    .bind(request)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        (status, reason, ended_demands),
        ("blocked".into(), "scope_changed".into(), 2)
    );
}
