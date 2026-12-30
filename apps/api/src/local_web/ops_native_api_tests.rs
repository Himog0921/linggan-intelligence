//! OPS-NATIVE-HTTP-001 isolated Axum/PostgreSQL proof.  All members and facts are synthetic.
use super::*;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use linggan_contracts::{parse_producer_attempt, parse_producer_submission};
use linggan_evidence::{
    AccountEligibilityObservation, DispatchDecision, activate_installation_credential,
    admit_media_blob, bind_observation_account, decide_dispatch,
    grant_detail_page_session_with_lane_deliveries, report_account_eligibility,
    rotate_installation_credential, set_station_accepting, start_producer_attempt,
    submit_producer_package,
};
use linggan_intelligence::ops_ledger::{
    apply_ops_import, preview_ops_import,
    read::{
        OPS_SYNC_DETAIL_JOINS, OPS_SYNC_STATE, OpsBusiness, OpsOverviewQuery, OpsPublicationFilter,
        OverviewSlice, read_ops_accounts,
        read_ops_businesses, read_ops_daily, read_ops_overview, read_ops_overview_trend,
        read_ops_publications, read_ops_publications_scoped, read_ops_summary,
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

#[path = "../../../../crates/intelligence/tests/support/ops_export_fixture.rs"]
mod ops_export;

#[tokio::test]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn manual_cover_click_rate_is_audited_and_read_back_without_changing_views() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_cover_rate_{}", Uuid::new_v4().simple());
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let mut export = ops_export::first_export();
    export
        .publications
        .iter_mut()
        .find(|row| row["id"] == "pub-1")
        .unwrap()["coverClickRate"] = json!(18.5);
    let request = export.request("2026-10-12T22:43:00+08:00");
    let preview = preview_ops_import(&db, &request).await.unwrap();
    apply_ops_import(&db, &request, &preview.preview_hash)
        .await
        .unwrap();
    let publication: Uuid = sqlx::query_scalar(
        "SELECT publication_ref FROM linggan_ops_publication WHERE source_record_id='pub-1'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let admin = member(db.pool(), "cover-admin@example.test", "合成管理员", "admin").await;
    let other = member(
        db.pool(),
        "cover-other@example.test",
        "合成运营",
        "operator",
    )
    .await;
    let cookie = session(db.pool(), admin).await;
    let other_cookie = session(db.pool(), other).await;
    let app = app_with_database(db.clone());
    let list = format!("/api/local/ops/publications?domain=all&publication_ref={publication}");
    let path = format!("/api/local/ops/native/publications/{publication}/cover-click-rate-reports");
    let read = || async {
        let (status, body) = get(app.clone(), &list, Some(&cookie)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["total"], 1, "{body}");
        body["items"][0].clone()
    };
    let imported = read().await;
    assert_eq!(imported["coverClickRate"], 18.5);
    assert_eq!(imported["coverClickRateSource"], "imported");

    let request_id = Uuid::new_v4();
    let value =
        |request_id, rate| json!({"requestId": request_id, "reportKind": "value", "rateBps": rate});
    let (status, receipt) = post(app.clone(), &path, Some(&cookie), value(request_id, 1234)).await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    assert_eq!(uuid(&receipt["receipt"]["recordRef"]), publication);
    let (status, replayed) = post(app.clone(), &path, Some(&cookie), value(request_id, 1234)).await;
    assert_eq!(status, StatusCode::OK, "{replayed}");
    assert_eq!(replayed["receipt"]["replayed"], true);
    for (identity, body, expected) in [
        (Some(&cookie), value(request_id, 1235), StatusCode::CONFLICT),
        (
            Some(&cookie),
            value(Uuid::new_v4(), 10001),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            Some(&cookie),
            value(Uuid::new_v4(), -1),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            Some(&other_cookie),
            value(Uuid::new_v4(), 800),
            StatusCode::FORBIDDEN,
        ),
        (None, value(Uuid::new_v4(), 800), StatusCode::UNAUTHORIZED),
    ] {
        let (status, body) = post(app.clone(), &path, identity.map(String::as_str), body).await;
        assert_eq!(status, expected, "{body}");
    }
    let edited = read().await;
    assert_eq!(edited["coverClickRate"], 12.34);
    assert_eq!(edited["coverClickRateSource"], "manual");
    let (status, receipt) = post(app.clone(), &path, Some(&cookie), value(Uuid::new_v4(), 0)).await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    assert_eq!(read().await["coverClickRate"].as_f64(), Some(0.0));

    let (status, receipt) = post(
        app.clone(),
        &path,
        Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "reportKind": "cleared", "rateBps": null,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    let cleared = read().await;
    assert!(cleared["coverClickRate"].is_null());
    assert_eq!(cleared["coverClickRateSource"], "manual");
    assert_eq!(cleared["views"], imported["views"]);
    let reports: Vec<(Option<i32>, Uuid)> = sqlx::query_as(
        "SELECT rate_bps, reported_by_member_ref FROM linggan_ops_cover_click_rate_report
         WHERE publication_ref=$1 ORDER BY report_sequence",
    )
    .bind(publication)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(
        reports,
        [(Some(1234), admin), (Some(0), admin), (None, admin)]
    );
    let original: f64 = sqlx::query_scalar(
        "SELECT cover_click_rate FROM linggan_ops_publication WHERE publication_ref=$1",
    )
    .bind(publication)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(original, 18.5);
}

#[tokio::test]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn publication_link_checks_block_other_account_and_allow_correction() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_link_{}", Uuid::new_v4().simple());
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let admin = member(db.pool(), "link-admin@example.test", "合成管理员", "admin").await;
    let cookie = session(db.pool(), admin).await;
    let app = app_with_database(db.clone());
    let mut accounts = Vec::new();
    for name in ["合成账号一", "合成账号二"] {
        let (status, body) = post(
            app.clone(),
            "/api/local/ops/native/accounts",
            Some(&cookie),
            json!({
                "requestId": Uuid::new_v4(), "domainRef": ops_export::ADHD_DOMAIN,
                "platform": "xhs", "accountName": name,
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        accounts.push(uuid(&body["receipt"]["recordRef"]));
    }
    let note = "6650a1b2c3d4e5f60718293a";
    let endpoint = "/api/local/ops/native/publications";
    let create = |account_ref, publication_url| {
        json!({
            "requestId": Uuid::new_v4(), "accountRef": account_ref, "publicationUrl": publication_url,
            "publishedOn": "2026-10-20",
        })
    };
    let (status, body) = post(
        app.clone(),
        endpoint,
        Some(&cookie),
        create(
            accounts[0],
            format!("https://www.xiaohongshu.com/explore/{note}?xsec_token=first"),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let original = uuid(&body["receipt"]["recordRef"]);
    let other_url = format!("https://xiaohongshu.com/discovery/item/{note}?xsec_token=second");
    let (status, check) = post(app.clone(), &format!("{endpoint}/link-check"), Some(&cookie), json!([
        {"accountRef":accounts[1],"publicationUrl":other_url},
        {"accountRef":accounts[1],"publicationUrl":"https://xhslink.com/a/unknown"},
        {"accountRef":accounts[1],"publicationUrl":format!("https://www.xiaohongshu.com/user/profile/{note}")}
    ])).await;
    assert_eq!(status, StatusCode::OK, "{check}");
    assert_eq!(
        check["codes"],
        json!([
            "ops_native_note_other_account",
            null,
            "ops_native_note_url_invalid"
        ])
    );
    let (status, duplicate) = post(
        app.clone(),
        endpoint,
        Some(&cookie),
        create(accounts[1], other_url.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");
    assert_eq!(
        duplicate["receipt"]["code"],
        "ops_native_note_other_account"
    );
    let (status, repeated) = post(
        app.clone(), endpoint, Some(&cookie), create(accounts[0], other_url.clone()),
    ).await;
    assert_eq!(status, StatusCode::CONFLICT, "same work on same account: {repeated}");
    assert_eq!(repeated["receipt"]["code"], "ops_native_note_already_registered");
    let (status, pending) = post(
        app.clone(),
        endpoint,
        Some(&cookie),
        create(accounts[1], "https://xhslink.com/a/unknown".to_owned()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{pending}");
    let record = uuid(&pending["receipt"]["recordRef"]);
    let corrected_url =
        "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293b?xsec_token=fixture";
    let (status, edited) = post(
        app.clone(),
        &format!("{endpoint}/{record}/operator-changes"),
        Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 1, "action":"edit",
            "changes":{"publicationUrl":corrected_url},
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    let (version, url, old_url): (i64, String, String) = sqlx::query_as(
        "SELECT publication.native_version,publication.publication_url, change.previous_registration->>'publicationUrl'
           FROM linggan_ops_publication publication JOIN linggan_ops_publication_operator_change change USING(publication_ref)
          WHERE publication_ref=$1",
    ).bind(record).fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        (version, url.as_str(), old_url.as_str()),
        (2, corrected_url, "https://xhslink.com/a/unknown")
    );
    let original_path = format!("{endpoint}/{original}/operator-changes");
    let (status, revoked) = post(
        app.clone(), &original_path, Some(&cookie),
        json!({"requestId": Uuid::new_v4(), "expectedVersion": 1, "action": "delete"}),
    ).await;
    assert_eq!(status, StatusCode::OK, "{revoked}");
    let (status, reassigned) = post(app.clone(), endpoint, Some(&cookie), create(accounts[1], other_url)).await;
    assert_eq!(status, StatusCode::CREATED, "{reassigned}");
    let (status, restore) = post(
        app, &original_path, Some(&cookie),
        json!({"requestId": Uuid::new_v4(), "expectedVersion": 2, "action": "restore"}),
    ).await;
    assert_eq!(status, StatusCode::CONFLICT, "{restore}");
    assert_eq!(restore["receipt"]["code"], "ops_native_note_other_account");
}

#[tokio::test]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn publication_operator_edit_is_atomic_versioned_and_reversible() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_edit_{}", Uuid::new_v4().simple());
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let domain = ops_export::ADHD_DOMAIN;
    let admin = member(
        db.pool(),
        "publication-admin@example.test",
        "合成管理员",
        "admin",
    )
    .await;
    let stranger = member(
        db.pool(),
        "publication-other@example.test",
        "合成其他成员",
        "operator",
    )
    .await;
    let cookie = session(db.pool(), admin).await;
    let other_cookie = session(db.pool(), stranger).await;
    let app = app_with_database(db.clone());
    let mut accounts = Vec::new();
    for name in ["合成登记账号", "合成更正账号", "合成他人账号"] {
        let (status, account) = post(app.clone(), "/api/local/ops/native/accounts", Some(&cookie), json!({
            "requestId": Uuid::new_v4(), "domainRef": domain, "platform": "xhs", "accountName": name,
        })).await;
        assert_eq!(status, StatusCode::CREATED, "{account}");
        accounts.push(uuid(&account["receipt"]["recordRef"]));
    }
    sqlx::query("UPDATE linggan_ops_account SET current_responsible_member_ref=$1 WHERE account_ref=$2")
        .bind(stranger)
        .bind(accounts[2])
        .execute(db.pool())
        .await
        .unwrap();
    let (status, result) = post(
        app.clone(),
        "/api/local/ops/native/publications",
        Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "accountRef": accounts[0], "title": "原登记标题", "body": "原登记正文",
            "publicationUrl": "https://www.xiaohongshu.com/explore/65a1b2c3d4e5f60718293a91",
            "publishedAt": "2026-10-20T04:30:00+08:00",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    let publication = uuid(&result["receipt"]["recordRef"]);
    let list = format!("/api/local/ops/publications?domain={domain}&publication_ref={publication}");
    let path = format!("/api/local/ops/native/publications/{publication}/operator-changes");
    let read = |deleted| {
        let query = format!("{list}&deleted={deleted}");
        let app = app.clone();
        let cookie = &cookie;
        async move {
            let (status, body) = get(app, &query, Some(cookie)).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body
        }
    };
    let command = |action, version| {
        json!({
            "requestId": Uuid::new_v4(), "action": action, "expectedVersion": version,
        })
    };
    let mut foreign_account = command("edit", 1);
    foreign_account["changes"] = json!({"accountRef": accounts[2]});
    let (status, rejected) = post(app.clone(), &path, Some(&cookie), foreign_account).await;
    assert_eq!(status, StatusCode::CONFLICT, "{rejected}");
    assert_eq!(rejected["receipt"]["code"], "ops_native_publication_account_invalid");

    let mut move_account = command("edit", 1);
    move_account["changes"] = json!({"accountRef": accounts[1]});
    let (status, moved) = post(app.clone(), &path, Some(&cookie), move_account).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    let moved = read(false).await["items"][0].clone();
    assert_eq!(uuid(&moved["accountRef"]), accounts[1]);
    assert_eq!(moved["title"], "原登记标题");
    assert_eq!(moved["body"], "原登记正文");
    assert_eq!(moved["fieldAdoption"]["title"], "adopted");

    let mut change = command("edit", 2);
    change["changes"] = json!({"title": "更正后标题", "publishedOn": "2026-10-21",
        "views": {"value": 6001, "asOf": "2026-10-22T08:00:00+08:00"}, "rateBps": 1234, "likes": 7});
    let (status, rejection) = post(app.clone(), &path, Some(&other_cookie), change.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{rejection}");
    let mut invalid = change.clone();
    invalid["requestId"] = json!(Uuid::new_v4());
    invalid["changes"]["rateBps"] = json!(10001);
    assert_eq!(
        post(app.clone(), &path, Some(&cookie), invalid).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let original = read(false).await;
    assert_eq!(original["items"][0]["title"], "原登记标题");
    assert!(original["items"][0]["coverClickRate"].is_null());

    change["requestId"] = json!(Uuid::new_v4());
    let (status, receipt) = post(app.clone(), &path, Some(&cookie), change.clone()).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(receipt["receipt"]["resultingVersion"], 3);
    let (_, replay) = post(app.clone(), &path, Some(&cookie), change).await;
    assert_eq!(replay["receipt"]["replayed"], true);
    let row = read(false).await["items"][0].clone();
    assert_eq!(row["title"], "更正后标题");
    assert_eq!(row["businessDate"], "2026-10-21");
    assert_eq!(uuid(&row["accountRef"]), accounts[1]);
    assert_eq!(row["views"]["value"], 6001);
    assert_eq!(row["coverClickRate"], 12.34);
    assert_eq!(row["likes"], 7);
    assert_eq!(row["manualFields"], json!(["likes", "title"]));

    let (status, stale) = post(app.clone(), &path, Some(&cookie), command("delete", 1)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{stale}");
    assert_eq!(stale["receipt"]["outcome"], "stale");
    let (status, daily) = post(
        app.clone(),
        "/api/local/ops/native/daily-reports",
        Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "businessDate": "2026-10-21",
            "linksOpenedCount": 0, "followersGained": 0,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{daily}");
    let day_count = || async {
        read_ops_daily(&db, OpsBusiness::Domain(domain), None, None)
            .await
            .unwrap()
            .items
            .into_iter()
            .filter(|row| row.business_date == "2026-10-21")
            .map(|row| row.published)
            .sum::<i64>()
    };
    let overview_counts = || async {
        let overview = read_ops_overview(
            &db,
            OpsBusiness::Domain(domain),
            &OpsOverviewQuery {
                slice: OverviewSlice::Custom {
                    from: "2026-10-21".into(),
                    to: "2026-10-21".into(),
                },
                today: Some("2026-10-23".into()),
            },
        )
        .await
        .unwrap();
        let trend = read_ops_overview_trend(
            &db,
            OpsBusiness::Domain(domain),
            Some("day"),
            Some("2026-10-23"),
        )
        .await
        .unwrap();
        let hits = trend
            .points
            .iter()
            .find(|day| day.start == "2026-10-21")
            .unwrap()
            .hits;
        (
            overview.native_facts.published,
            overview.native_facts.hits,
            hits,
        )
    };
    assert_eq!(day_count().await, 1);
    assert_eq!(overview_counts().await, (1, 1, Some(1)));
    let (status, deleted) = post(app.clone(), &path, Some(&cookie), command("delete", 3)).await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(read(false).await["total"], 0);
    assert_eq!(read(true).await["items"][0]["deleted"], true);
    assert_eq!(day_count().await, 0);
    assert_eq!(overview_counts().await, (0, 0, None));
    let hidden = get(
        app.clone(),
        &format!("{list}&deleted=true"),
        Some(&other_cookie),
    )
    .await;
    assert_eq!(hidden.1["total"], 0);
    let (status, restored) = post(app.clone(), &path, Some(&cookie), command("restore", 4)).await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(read(true).await["total"], 0);
    assert_eq!(read(false).await["items"][0]["title"], "更正后标题");
    assert_eq!(day_count().await, 1);
    assert_eq!(overview_counts().await, (1, 1, Some(1)));
    let counts: (i64,i64,i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_ops_publication_operator_change WHERE publication_ref=$1),
                (SELECT count(*) FROM linggan_ops_view_report WHERE publication_ref=$1),
                (SELECT count(*) FROM linggan_ops_cover_click_rate_report WHERE publication_ref=$1)"
    ).bind(publication).fetch_one(db.pool()).await.unwrap();
    assert_eq!(counts, (4, 1, 1));
}

#[tokio::test]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn draft_registration_is_atomic_and_later_views_use_the_same_record() {
    use linggan_intelligence::content_workbench::{CreateRequest, WorkDocument, create_work_as_in};

    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_draft_link_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'合成登记领域')")
        .bind(domain)
        .execute(database.pool())
        .await
        .unwrap();
    let writer = member(
        database.pool(),
        "draft-writer@example.test",
        "合成写手",
        "operator",
    )
    .await;
    let other = member(
        database.pool(),
        "draft-other@example.test",
        "另一写手",
        "operator",
    )
    .await;
    let cookie = session(database.pool(), writer).await;
    let app = app_with_database(database.clone());
    let (status, account) = post(app.clone(), "/api/local/ops/native/accounts", Some(&cookie), json!({
        "requestId": Uuid::new_v4(), "domainRef": domain, "platform": "xhs", "accountName": "合成发布账号"
    })).await;
    assert_eq!(status, StatusCode::CREATED, "{account}");
    let account = uuid(&account["receipt"]["recordRef"]);
    let mut tx = database.pool().begin().await.unwrap();
    let mut drafts = Vec::new();
    for owner in [writer, other] {
        drafts.push(
            create_work_as_in(
                &mut tx,
                &CreateRequest {
                    request_id: Uuid::new_v4(),
                    domain_ref: domain,
                    document: WorkDocument {
                        account_ref: Some(account),
                        title: "合成发布稿".into(),
                        outline: vec!["已保存的结构化提纲".into()],
                        ..Default::default()
                    },
                },
                Some(owner),
            )
            .await
            .unwrap(),
        );
    }
    tx.commit().await.unwrap();
    let draft = &drafts[0];
    let path = "/api/local/ops/native/publications";
    let body = |work, revision| {
        json!({
            "requestId": Uuid::new_v4(), "accountRef": account,
            "publicationUrl": "https://www.xiaohongshu.com/explore/65a1b2c3d4e5f60718293a91",
            "publishedOn": "2026-10-20", "title": "合成发布稿",
            "creation": { "workId": work, "expectedRevision": revision }
        })
    };
    for (work, revision, expected) in [
        (
            drafts[1].work_id,
            drafts[1].revision.id,
            StatusCode::NOT_FOUND,
        ),
        (draft.work_id, Uuid::new_v4(), StatusCode::CONFLICT),
    ] {
        assert_eq!(
            post(app.clone(), path, Some(&cookie), body(work, revision))
                .await
                .0,
            expected
        );
    }
    let conflicting = body(draft.work_id, draft.revision.id);
    let conflicting_id = uuid(&conflicting["requestId"]);
    sqlx::query(
        "INSERT INTO linggan_creation_assets_request(request_ref,kind,command_sha256) \
         VALUES($1,'publication_unlink',repeat('a',64))",
    )
    .bind(conflicting_id)
    .execute(database.pool())
    .await
    .unwrap();
    let (status, rollback) = post(app.clone(), path, Some(&cookie), conflicting).await;
    assert_eq!(status, StatusCode::CONFLICT, "{rollback}");
    assert_eq!(rollback["code"], "ops_native_request_conflict");
    let rolled_back: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_ops_publication), \
                (SELECT count(*) FROM linggan_ops_native_write_request WHERE request_ref=$1)",
    )
    .bind(conflicting_id)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(rolled_back, (0, 0));

    let request = body(draft.work_id, draft.revision.id);
    let (status, result) = post(app.clone(), path, Some(&cookie), request.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    let publication = uuid(&result["receipt"]["recordRef"]);
    let (status, replayed) = post(app.clone(), path, Some(&cookie), request).await;
    assert_eq!(status, StatusCode::OK, "{replayed}");
    assert_eq!(replayed["receipt"]["replayed"], true);
    assert_eq!(uuid(&replayed["receipt"]["recordRef"]), publication);
    let (status, duplicate) = post(
        app.clone(),
        path,
        Some(&cookie),
        body(draft.work_id, draft.revision.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{duplicate}");
    assert_eq!(duplicate["receipt"]["outcome"], "unchanged");
    assert_eq!(uuid(&duplicate["receipt"]["recordRef"]), publication);

    let list = format!("/api/local/ops/publications?domain={domain}&publication_ref={publication}");
    let (status, pending) = get(app.clone(), &list, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending["total"], 1);
    assert_eq!(pending["items"][0]["views"]["state"], "pending");
    assert_eq!(
        uuid(&pending["items"][0]["creation"]["workId"]),
        draft.work_id
    );
    assert_eq!(
        uuid(&pending["items"][0]["creation"]["revisionId"]),
        draft.revision.id
    );

    let view = format!("/api/local/ops/native/publications/{publication}/view-reports");
    assert_eq!(
        post(
            app.clone(),
            &view,
            Some(&cookie),
            json!({
                "requestId": Uuid::new_v4(), "reportKind": "value", "viewCount": 1234,
                "asOf": "2026-10-23T08:00:00+08:00"
            })
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let (status, filled) = get(app.clone(), &list, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "{filled}");
    assert_eq!(uuid(&filled["items"][0]["ref"]), publication);
    assert_eq!(filled["items"][0]["views"]["value"], 1234);

    let edit_path = format!("/api/local/ops/native/publications/{publication}/operator-changes");
    for (version, title) in [(1, Some("核对后的登记标题")), (2, None)] {
        let (status, result) = post(app.clone(), &edit_path, Some(&cookie), json!({
            "requestId": Uuid::new_v4(), "expectedVersion": version, "action": "edit", "changes": {"title": title},
        })).await;
        assert_eq!(status, StatusCode::OK, "{result}");
        let links =
            linggan_intelligence::creation_assets::publication_links(&database, draft.work_id)
                .await
                .unwrap();
        assert_eq!(links[0].title.as_deref(), title);
    }

    let (saved_work, saved_revision, link_actor): (Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT work_ref, revision_ref, linked_by_member_ref FROM linggan_creation_publication_link WHERE publication_ref=$1"
    ).bind(publication).fetch_one(database.pool()).await.unwrap();
    assert_eq!(
        (saved_work, saved_revision, link_actor),
        (draft.work_id, draft.revision.id, writer)
    );
    let publication_count: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_ops_publication")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(publication_count, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn operator_reads_own_records_and_lead_reads_only_current_group() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_scope_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'合成团队范围领域')")
        .bind(domain)
        .execute(database.pool())
        .await
        .unwrap();
    let lead = member(
        database.pool(),
        "scope-lead@example.test",
        "合成组长",
        "lead",
    )
    .await;
    let first = member(
        database.pool(),
        "scope-first@example.test",
        "合成甲",
        "operator",
    )
    .await;
    let second = member(
        database.pool(),
        "scope-second@example.test",
        "合成乙",
        "operator",
    )
    .await;
    let outsider = member(
        database.pool(),
        "scope-outsider@example.test",
        "组外运营",
        "operator",
    )
    .await;
    let group = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_ops_group (group_ref,display_name,state,created_by_member_ref) VALUES($1,'合成运营组','active',$2)")
        .bind(group).bind(lead).execute(database.pool()).await.unwrap();
    for member_ref in [lead, first, second] {
        sqlx::query("INSERT INTO linggan_ops_group_membership_event (event_ref,group_ref,member_ref,action,acted_by_member_ref,reason,request_ref) VALUES($1,$2,$3,'joined',$4,'合成成员归组',$5)")
            .bind(Uuid::new_v4()).bind(group).bind(member_ref).bind(lead).bind(Uuid::new_v4())
            .execute(database.pool()).await.unwrap();
    }
    let app = app_with_database(database.clone());
    let cookies = [
        session(database.pool(), first).await,
        session(database.pool(), second).await,
        session(database.pool(), outsider).await,
    ];
    let mut first_account = None;
    let mut first_publication = None;
    for (index, cookie) in cookies.iter().enumerate() {
        if index == 1 {
            let (status, scoped) =
                get(app.clone(), "/api/local/ops/businesses", Some(cookie)).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(scoped, json!([]));
            let (status, options) = get(
                app.clone(),
                "/api/local/ops/account-creation-businesses",
                Some(cookie),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(options.as_array().unwrap().len(), 1);
            assert_eq!(options[0]["domainRef"], json!(domain));
            assert!(options[0].get("accountCount").is_none());
        }
        let (status, account) = post(
            app.clone(),
            "/api/local/ops/native/accounts",
            Some(cookie),
            json!({
                "requestId": Uuid::new_v4(), "domainRef": domain, "platform": "xhs",
                "accountName": format!("合成账号{index}"),
                "profileUrl": format!("https://example.test/xhs/scope-{index}"),
                "platformUserId": format!("0123456789abcdef012345{:02x}", index),
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let account_ref = uuid(&account["receipt"]["recordRef"]);
        let (status, publication) = post(app.clone(), "/api/local/ops/native/publications", Some(cookie), json!({
            "requestId": Uuid::new_v4(), "accountRef": account_ref,
            "publicationUrl": format!("https://www.xiaohongshu.com/explore/65a1b2c3d4e5f60718293a{:02x}", index),
            "publishedOn": "2026-10-20",
        })).await;
        assert_eq!(status, StatusCode::CREATED);
        if index == 0 {
            first_account = Some(account_ref);
            first_publication = Some(uuid(&publication["receipt"]["recordRef"]));
        }
        let (status, _) = post(app.clone(), "/api/local/ops/native/daily-reports", Some(cookie), json!({
            "requestId": Uuid::new_v4(), "dailyRef": null, "businessDate": "2026-10-20",
            "linksOpenedCount": index + 1, "followersGained": index + 1, "expectedVersion": null,
        })).await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let lead_cookie = session(database.pool(), lead).await;
    for (cookie, expected) in [(&cookies[0], 1), (&lead_cookie, 2)] {
        for (path, field) in [
            ("/api/local/ops/accounts", "total"),
            ("/api/local/ops/publications", "total"),
        ] {
            let (status, body) = get(app.clone(), path, Some(cookie)).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(body[field], expected, "{path}");
        }
        let (status, daily) = get(app.clone(), "/api/local/ops/daily", Some(cookie)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(daily["items"].as_array().unwrap().len(), expected as usize);
        let (status, summary) = get(app.clone(), "/api/local/ops/summary", Some(cookie)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(summary["ledgerAccounts"], expected);
    }
    let batch = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_import_batch (batch_ref,preview_hash,rule_version,source_system,source_workspace_id,exported_at,domain_ref,accounts_sha256,publications_sha256,daily_sha256,account_rows,publication_rows,daily_rows,accounts_inserted,accounts_updated,accounts_unchanged,publications_inserted,publications_updated,publications_unchanged,publications_marked_missing,daily_inserted,daily_updated,daily_unchanged,daily_marked_missing,view_reports_appended) \
         VALUES($1,repeat('a',64),'ops-import.v1','content_workbench','synthetic-scope',scope_001_now(),$2,repeat('b',64),repeat('c',64),repeat('d',64),1,2,2,1,0,0,2,0,0,0,2,0,0,0,0)",
    ).bind(batch).bind(domain).execute(database.pool()).await.unwrap();
    let imported_account = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_account (account_ref,source_system,source_record_id,domain_ref,ledger_state,platform,account_name,status,is_retained,operator_name,responsible_user_source_id,profile_link_state,review_status,source_created_at,source_updated_at,first_batch_ref,last_changed_batch_ref,current_responsible_member_ref) \
         VALUES($1,'content_workbench','scope-imported-account',$2,'in_ledger','xhs','合成迁入账号','active',true,'合成甲','source-first','missing','confirmed',scope_001_now(),scope_001_now(),$3,$3,$4)",
    ).bind(imported_account).bind(domain).bind(batch).bind(first).execute(database.pool()).await.unwrap();
    for (index, state) in [(0, "matched"), (1, "conflict_pending")] {
        let publication_ref = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ops_publication (publication_ref,source_system,source_record_id,account_ref,platform,publication_url,canonical_url,content_id_state,published_at,published_date_state,publisher_name,responsible_user_source_id,entry_source,review_status,legacy_effective_publication,legacy_data_sync_status,source_created_at,source_updated_at,first_batch_ref,last_changed_batch_ref) \
             VALUES($1,'content_workbench',$2,$3,'xhs',$4,$4,'pending_match',scope_001_now(),'as_recorded','合成甲',$5,'manual','confirmed',false,'needs_link',scope_001_now(),scope_001_now(),$6,$6)",
        ).bind(publication_ref).bind(format!("scope-historical-publication-{index}"))
         .bind(imported_account).bind(format!("https://example.test/historical/{index}"))
         .bind(if index == 0 { "source-first" } else { "source-second" }).bind(batch)
         .execute(database.pool()).await.unwrap();
        let daily_ref = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ops_daily_report (daily_ref,source_system,source_record_id,operator_name,business_date,links_opened_count,followers_gained,responsible_user_source_id,review_status,source_created_at,source_updated_at,first_batch_ref,last_changed_batch_ref) \
             VALUES($1,'content_workbench',$2,'合成甲',$3::date,0,0,$4,'confirmed',scope_001_now(),scope_001_now(),$5,$5)",
        ).bind(daily_ref).bind(format!("scope-historical-daily-{index}"))
         .bind(if index == 0 { "2026-10-18" } else { "2026-10-19" })
         .bind(if index == 0 { "source-first" } else { "source-second" }).bind(batch)
         .execute(database.pool()).await.unwrap();
        for (publication, daily) in [(Some(publication_ref), None), (None, Some(daily_ref))] {
            sqlx::query(
                "INSERT INTO linggan_ops_historical_owner_resolution (resolution_ref,request_ref,publication_ref,daily_ref,source_display_name,responsible_user_source_id,source_member_display_name,resolved_member_ref,state,import_batch_ref,rule_version,decided_by_member_ref) \
                 VALUES($1,$2,$3,$4,'合成甲',$5,$6,$7,$8,$9,'ops-historical-owner.v1',$10)",
            ).bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(publication).bind(daily)
             .bind(if index == 0 { "source-first" } else { "source-second" })
             .bind(if index == 0 { "合成甲" } else { "合成乙" })
             .bind(if index == 0 { Some(first) } else { None })
             .bind(state).bind(batch).bind(lead)
             .execute(database.pool()).await.unwrap();
        }
    }
    let (status, accounts) = get(app.clone(), "/api/local/ops/accounts", Some(&cookies[0])).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(accounts["total"], 2);
    let (status, publications) = get(
        app.clone(),
        "/api/local/ops/publications",
        Some(&cookies[0]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        publications["total"], 2,
        "conflicted history must stay out of member scope"
    );
    let (status, daily) = get(app.clone(), "/api/local/ops/daily", Some(&cookies[0])).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(daily["items"].as_array().unwrap().len(), 2);
    for kind in ["accounts", "publications", "daily"] {
        let path = format!("/api/local/ops/export?kind={kind}&format=json");
        let (status, export) = get(app.clone(), &path, Some(&cookies[0])).await;
        assert_eq!(status, StatusCode::OK, "{kind} export");
        assert_eq!(
            export["items"].as_array().unwrap().len(),
            2,
            "{kind} export scope"
        );
    }
    let historical_refs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT publication_ref FROM linggan_ops_publication
           WHERE account_ref=$1 ORDER BY source_record_id",
    )
    .bind(imported_account)
    .fetch_all(database.pool())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE linggan_ops_account SET current_responsible_member_ref=$2 WHERE account_ref=$1",
    )
    .bind(imported_account)
    .bind(second)
    .execute(database.pool())
    .await
    .unwrap();
    let pending_url =
        format!("/api/local/ops/publications?account_ref={imported_account}&views=pending");
    let (status, pending) = get(app.clone(), &pending_url, Some(&cookies[1])).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(pending["total"], 1);
    assert_eq!(pending["items"][0]["ref"], historical_refs[0].to_string());
    for (idx, publication) in historical_refs.iter().enumerate() {
        let (status, response) = post(
            app.clone(),
            &format!("/api/local/ops/native/publications/{publication}/view-reports"),
            Some(&cookies[1]),
            json!({"requestId":Uuid::new_v4(),"reportKind":"value",
                "viewCount":1200,"asOf":"2026-10-21T00:00:00Z"}),
        )
        .await;
        assert_eq!(
            status,
            if idx == 0 {
                StatusCode::CREATED
            } else {
                StatusCode::FORBIDDEN
            },
            "{response}"
        );
    }
    let (status, pending) = get(app.clone(), &pending_url, Some(&cookies[1])).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pending["total"], 0);
    // 1200 views are reported now: filled, but below the hit line, so `views=hit` keeps it out.
    let hit_url = format!("/api/local/ops/publications?account_ref={imported_account}&views=hit");
    let (status, hits) = get(app.clone(), &hit_url, Some(&cookies[1])).await;
    assert_eq!(status, StatusCode::OK, "{hits}");
    assert_eq!(hits["total"], 0, "1200 views are not a hit");
    let (status, rejected) = get(
        app.clone(),
        "/api/local/ops/publications?views=bogus",
        Some(&cookies[1]),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(rejected["code"], "ops_parameter_invalid");
    let recorded: (Uuid, String) = sqlx::query_as(
        "SELECT report.reported_by_member_ref, publication.publisher_name
           FROM linggan_ops_view_report report JOIN linggan_ops_publication publication USING(publication_ref)
          WHERE report.publication_ref=$1",
    ).bind(historical_refs[0]).fetch_one(database.pool()).await.unwrap();
    assert_eq!(recorded, (second, "合成甲".to_owned()));
    sqlx::query(
        "UPDATE linggan_ops_account SET current_responsible_member_ref=$2 WHERE account_ref=$1",
    )
    .bind(imported_account)
    .bind(first)
    .execute(database.pool())
    .await
    .unwrap();
    let (status, after) = get(
        app.clone(),
        &format!("/api/local/ops/publications?account_ref={imported_account}"),
        Some(&cookies[1]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after["total"], 0);
    let first_account = first_account.unwrap();
    let first_publication = first_publication.unwrap();
    sqlx::query(
        "UPDATE linggan_ops_account SET current_responsible_member_ref=$2 WHERE account_ref=$1",
    )
    .bind(first_account)
    .bind(second)
    .execute(database.pool())
    .await
    .unwrap();
    let (status, current_owner_publications) = get(
        app.clone(),
        "/api/local/ops/publications",
        Some(&cookies[1]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        current_owner_publications["total"], 2,
        "current account owner can see a native publication created by its former owner"
    );
    let (status, exported) = get(
        app.clone(),
        "/api/local/ops/export?kind=publications&format=json",
        Some(&cookies[1]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(exported["items"].as_array().unwrap().len(), 2);
    let view_path = format!("/api/local/ops/native/publications/{first_publication}/view-reports");
    let report = || json!({ "requestId": Uuid::new_v4(), "reportKind": "value", "viewCount": 12, "asOf": "2026-10-23T08:00:00+08:00" });
    let (status, _) = post(app.clone(), &view_path, Some(&cookies[0]), report()).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "former account owner cannot edit views after handover"
    );
    let (status, _) = post(app.clone(), &view_path, Some(&cookies[1]), report()).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "current account owner can maintain that publication"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn native_only_summary_is_available_without_forging_an_import_batch() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_nsum_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let owner = member(
        database.pool(),
        "native-summary@example.test",
        "原生汇总",
        "operator",
    )
    .await;
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'原生汇总领域')")
        .bind(domain)
        .execute(database.pool())
        .await
        .unwrap();
    let app = app_with_database(database.clone());
    let cookie = session(database.pool(), owner).await;
    let (status, account) = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(),
            "domainRef": domain,
            "platform": "xhs",
            "accountName": "仅原生账号",
            "profileUrl": "https://example.test/xhs/native-summary",
            "platformUserId": "0123456789abcdef01234567"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let summary = read_ops_summary(&database, OpsBusiness::All).await.unwrap();
    assert_eq!(
        summary.as_of, None,
        "native writes never manufacture import provenance"
    );
    assert!(summary.native_data_present);
    assert_eq!(
        (summary.active_accounts, summary.ledger_accounts),
        (Some(1), Some(1))
    );
    assert_eq!(
        (summary.month_published, summary.month_hits),
        (Some(0), Some(0))
    );
    assert_eq!(summary.month_followers_gained.value, None);

    let account_ref = uuid(&account["receipt"]["recordRef"]);
    let (status, result) = post(
        app.clone(), "/api/local/ops/native/publications", Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "accountRef": account_ref,
            "publicationUrl": "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293a",
            "publishedOn": "2026-12-07"
        }),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    let (status, result) = post(
        app.clone(), "/api/local/ops/native/daily-reports", Some(&cookie),
        json!({"requestId": Uuid::new_v4(), "businessDate": "2026-12-07", "linksOpenedCount": 6}),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    let page = read_ops_overview(&database, OpsBusiness::All, &OpsOverviewQuery {
        slice: OverviewSlice::Yesterday, today: Some("2026-12-08".into()),
    }).await.unwrap();
    assert_eq!(page.native_facts.links_opened, Some(6));
    assert_eq!(page.kpi.current.links_opened, Some(6), "the headline includes the saved report");
    assert_eq!(page.kpi.current.published, Some(1));
    assert_eq!(page.kpi.current.followers_gained, None);
    assert_eq!(page.kpi.current.conversion_rate, None);
    assert!(page.window.covered.is_none() && page.window.previous.is_none());
    assert_eq!(page.ranking[0].links_opened, Some(6));
    assert_eq!(page.ranking[0].responsible_accounts, 1);
    assert_eq!(page.daily_output.published.first().map(|row| row.xhs), Some(1));
    assert_eq!(page.platform_share.unwrap().xhs, 1);
    assert_eq!(page.matrix.cells.first().map(|row| row.published), Some(1));
    assert!(!page.matrix.accounts[0].retired, "an active native account is still in use");

    // December 6 has a publication and no daily report. It must still be in the monthly count.
    let (status, result) = post(
        app.clone(), "/api/local/ops/native/publications", Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "accountRef": account_ref,
            "publicationUrl": "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293b",
            "publishedOn": "2026-12-06"
        }),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    sqlx::query("UPDATE linggan_ops_member SET activated_at='2026-12-01T00:00:00Z' WHERE member_ref=$1")
        .bind(owner).execute(database.pool()).await.unwrap();

    let (status, result) = post(
        app.clone(), "/api/local/ops/native/daily-reports", Some(&cookie),
        json!({"requestId": Uuid::new_v4(), "businessDate": "2026-12-08", "followersGained": 0}),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{result}");
    let week = read_ops_overview(&database, OpsBusiness::All, &OpsOverviewQuery {
        slice: OverviewSlice::Week, today: Some("2026-12-08".into()),
    }).await.unwrap();
    assert_eq!(week.kpi.current.followers_gained, Some(0));
    assert_eq!(week.target.period_followers, Some(0));
    assert!(week.target.elapsed_days.is_none() && week.target.projected_end.is_none());
    let (status, daily) = get(app.clone(), "/api/local/ops/daily", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK, "{daily}");
    let report = daily["items"].as_array().unwrap().iter()
        .find(|row| row["businessDate"] == "2026-12-08").unwrap();
    assert_eq!((report["published"].as_i64(), report["monthPublished"].as_i64()), (Some(0), Some(2)));
    let counted = daily["progress"].as_array().unwrap().iter()
        .find(|day| day["date"] == "2026-12-08").unwrap();
    assert_eq!((counted["expected"].as_i64(), counted["submitted"].as_i64()), (Some(1), Some(1)));
    // Legacy rows may have a signed URL but no extracted platform ID. This synthetic
    // duplicate straddles the weekly boundary. Rank across dates before aggregating.
    sqlx::query("UPDATE linggan_ops_publication SET platform_content_id=NULL,content_id_state='pending_match',
        publication_url='https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293a?xsec_token=synthetic',
        canonical_url='https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293a'
        WHERE native_published_on='2026-12-06'").execute(database.pool()).await.unwrap();
    let deduped = read_ops_overview(&database, OpsBusiness::All, &OpsOverviewQuery {
        slice: OverviewSlice::Month, today: Some("2026-12-08".into()),
    }).await.unwrap();
    assert_eq!(deduped.native_facts.duplicate_registrations, 1);
    assert_eq!(deduped.native_facts.published, 1);
    assert_eq!(deduped.kpi.current.published, Some(1));
    let primary: Uuid = sqlx::query_scalar(
        "SELECT publication_ref FROM linggan_ops_publication WHERE native_published_on='2026-12-06'",
    ).fetch_one(database.pool()).await.unwrap();
    let (status, refreshed) = post(
        app.clone(), &format!("/api/local/ops/native/publications/{primary}/operator-changes"), Some(&cookie),
        json!({"requestId": Uuid::new_v4(), "expectedVersion": 1, "action":"edit",
            "changes":{"publicationUrl":"https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293a?xsec_token=renewed"}}),
    ).await;
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    let (_, daily) = get(app, "/api/local/ops/daily", Some(&cookie)).await;
    let report = daily["items"].as_array().unwrap().iter()
        .find(|row| row["businessDate"] == "2026-12-08").unwrap();
    assert_eq!(report["monthPublished"], 1);

}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn member_deactivation_revokes_sessions_and_leaves_current_accounts_pending() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_member_stop_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let admin = member(
        database.pool(),
        "stop-admin@example.test",
        "停用管理员",
        "admin",
    )
    .await;
    let departing = member(
        database.pool(),
        "stop-member@example.test",
        "离职运营",
        "operator",
    )
    .await;
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'停用合成业务')")
        .bind(domain)
        .execute(database.pool())
        .await
        .unwrap();
    let app = app_with_database(database.clone());
    let admin_cookie = session(database.pool(), admin).await;
    let departing_cookie = session(database.pool(), departing).await;
    let (status, account) = post(app.clone(), "/api/local/ops/native/accounts", Some(&departing_cookie), json!({
        "requestId":Uuid::new_v4(),"domainRef":domain,"platform":"xhs","accountName":"待接管账号",
        "profileUrl":"https://example.test/xhs/stop","platformUserId":"0123456789abcdef01234567","deviceCode":null,"followerCount":null,"ipLocation":null,"notes":null
    })).await;
    assert_eq!(status, StatusCode::CREATED);
    let account_ref: Uuid = account["receipt"]["recordRef"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    // A password/identity refresh does not make an emergency stop wait on a new preview.
    sqlx::query("UPDATE linggan_ops_member SET version=version+1 WHERE member_ref=$1")
        .bind(departing)
        .execute(database.pool())
        .await
        .unwrap();
    let request_id = Uuid::new_v4();
    let body = json!({"requestId":request_id,"expectedVersion":1,"reason":"合成离职停用"});
    let mut account_lock = database.pool().begin().await.unwrap();
    sqlx::query("SELECT account_ref FROM linggan_ops_account WHERE account_ref=$1 FOR UPDATE")
        .bind(account_ref)
        .execute(&mut *account_lock)
        .await
        .unwrap();
    sqlx::query("SELECT session_ref FROM linggan_ops_session WHERE member_ref=$1 FOR SHARE")
        .bind(admin)
        .execute(&mut *account_lock)
        .await
        .unwrap();
    let (status, stopped) = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        post(
            app.clone(),
            &format!("/api/local/auth/members/{departing}/deactivate"),
            Some(&admin_cookie),
            body.clone(),
        ),
    )
    .await
    .expect("emergency stop must not wait for account processing or a shared admin session lock");
    account_lock.rollback().await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stopped["outcome"], "accepted");
    assert!(stopped["unassignedAccountCount"].is_null());
    let state: (String, Option<Uuid>, i64, i64) = sqlx::query_as(
        "SELECT member.state,account.current_responsible_member_ref,account.responsibility_version,
                (SELECT count(*) FROM linggan_ops_session WHERE member_ref=$1 AND revoked_at IS NOT NULL)
         FROM linggan_ops_member member CROSS JOIN linggan_ops_account account
         WHERE member.member_ref=$1 AND account.account_ref=$2",
    ).bind(departing).bind(account_ref).fetch_one(database.pool()).await.unwrap();
    assert_eq!(state, ("disabled".to_owned(), Some(departing), 1, 1));
    let (status, pending) = get(
        app.clone(),
        &format!("/api/local/ops/accounts?pending_from={departing}"),
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pending["total"], 1);
    assert_eq!(
        pending["items"][0]["pendingFromMemberRef"],
        departing.to_string()
    );
    assert!(pending["items"][0]["currentResponsibleMemberRef"].is_null());
    let (status, lookup) = get(
        app.clone(),
        &format!("/api/local/auth/deactivations/{request_id}"),
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lookup["requestId"], request_id.to_string());
    let (status, _) = get(
        app.clone(),
        "/api/local/ops/members",
        Some(&departing_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, replay) = post(
        app,
        &format!("/api/local/auth/members/{departing}/deactivate"),
        Some(&admin_cookie),
        body,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(replay["replayed"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn planned_offboarding_requires_all_recipients_and_commits_once() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_plan_stop_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let admin = member(database.pool(), "planner@example.test", "管理员", "admin").await;
    let departing = member(database.pool(), "outgoing@example.test", "离职组长", "lead").await;
    let first = member(database.pool(), "first@example.test", "接任甲", "operator").await;
    let second = member(database.pool(), "second@example.test", "接任乙", "operator").await;
    let domain = Uuid::new_v4();
    let group = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'交接合成业务')")
        .bind(domain)
        .execute(database.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO linggan_ops_group(group_ref,display_name,state) VALUES($1,'交接合成组','active')")
        .bind(group).execute(database.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_ops_group_membership_event
          (event_ref,group_ref,member_ref,action,acted_by_member_ref,reason,request_ref)
        VALUES($1,$2,$3,'joined',$4,'synthetic',$5)",
    )
    .bind(Uuid::new_v4())
    .bind(group)
    .bind(departing)
    .bind(admin)
    .bind(Uuid::new_v4())
    .execute(database.pool())
    .await
    .unwrap();

    let app = app_with_database(database.clone());
    let admin_cookie = session(database.pool(), admin).await;
    let departing_cookie = session(database.pool(), departing).await;
    let mut accounts = Vec::new();
    for index in 0..2 {
        let (status, body) = post(app.clone(), "/api/local/ops/native/accounts", Some(&departing_cookie), json!({
            "requestId":Uuid::new_v4(), "domainRef":domain, "platform":"xhs", "accountName":format!("合成账号 {index}"),
            "profileUrl":null, "platformUserId":null, "deviceCode":null, "followerCount":null, "ipLocation":null, "notes":null
        })).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        accounts.push(uuid(&body["receipt"]["recordRef"]));
    }
    let (status, preview) = get(
        app.clone(),
        &format!("/api/local/auth/members/{departing}/offboarding-preview"),
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["accounts"].as_array().unwrap().len(), 2);
    assert_eq!(preview["groupVacancyRef"], group.to_string());
    let path = format!("/api/local/auth/members/{departing}/deactivate");
    let assignment = |index: usize, recipient: Uuid| {
        json!({
            "accountRef": accounts[index], "responsibilityVersion": 1, "nextMemberRef": recipient, "groupRef": null,
        })
    };
    let (status, rejected) = post(
        app.clone(),
        &path,
        Some(&admin_cookie),
        json!({
            "requestId":Uuid::new_v4(), "expectedVersion":1, "reason":"合成交接",
            "assignments":[assignment(0,first),assignment(1,Uuid::new_v4())],
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{rejected}");
    let (status, still_active) = get(
        app.clone(),
        "/api/local/ops/accounts",
        Some(&departing_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(still_active["total"], 2);
    let request_id = Uuid::new_v4();
    let plan = json!({"requestId":request_id, "expectedVersion":1, "reason":"合成交接",
        "assignments":[assignment(0,first),assignment(1,second)]});
    // Reject the audit write after session revocation, the receipt and the owner update.
    // Only this disposable schema sees the constraint. Retrying the same ID must still work.
    sqlx::query(
        "ALTER TABLE linggan_ops_account_responsibility_change ADD CONSTRAINT proof_reject_handover
         CHECK (deactivation_request_ref IS NULL) NOT VALID",
    )
    .execute(database.pool())
    .await
    .unwrap();
    let (status, failure) = post(app.clone(), &path, Some(&admin_cookie), plan.clone()).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{failure}");
    assert_eq!(failure["code"], "ops_auth_unavailable");
    let (status, unchanged) = get(
        app.clone(),
        "/api/local/ops/accounts",
        Some(&departing_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(unchanged["total"], 2);
    let stored: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_ops_member_deactivation_request WHERE request_ref=$1)",
    )
    .bind(request_id)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert!(!stored);
    sqlx::query("ALTER TABLE linggan_ops_account_responsibility_change DROP CONSTRAINT proof_reject_handover")
        .execute(database.pool()).await.unwrap();
    let (status, receipt) = post(app.clone(), &path, Some(&admin_cookie), plan.clone()).await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(receipt["transfers"].as_array().unwrap().len(), 2);
    assert_eq!(receipt["groupVacancyRef"], group.to_string());
    let (status, replay) = post(app.clone(), &path, Some(&admin_cookie), plan).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(replay["replayed"], true);
    let (status, _) = get(
        app.clone(),
        "/api/local/ops/accounts",
        Some(&departing_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for (recipient, account) in [(first, accounts[0]), (second, accounts[1])] {
        let cookie = session(database.pool(), recipient).await;
        let (status, list) = get(app.clone(), "/api/local/ops/accounts", Some(&cookie)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(list["total"], 1);
        assert_eq!(list["items"][0]["ref"], account.to_string());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn native_commands_are_session_bound_idempotent_and_versioned() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_native_http_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let owner = member(
        database.pool(),
        "owner@example.test",
        "本人运营",
        "operator",
    )
    .await;
    let other = member(
        database.pool(),
        "other@example.test",
        "他人运营",
        "operator",
    )
    .await;
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'原生 HTTP 合成领域')")
        .bind(domain)
        .execute(database.pool())
        .await
        .unwrap();
    let owner_cookie = session(database.pool(), owner).await;
    let other_cookie = session(database.pool(), other).await;
    sqlx::query(
        "INSERT INTO observation_domain (domain_ref,name) VALUES($1,'历史迁入合成业务') \
         ON CONFLICT (domain_ref) DO NOTHING",
    )
    .bind(ops_export::ADHD_DOMAIN)
    .execute(database.pool())
    .await
    .unwrap();
    let export = ops_export::first_export();
    let historical_request = export.request("2026-10-12T22:43:00+08:00");
    let historical_preview = preview_ops_import(&database, &historical_request)
        .await
        .unwrap();
    apply_ops_import(
        &database,
        &historical_request,
        &historical_preview.preview_hash,
    )
    .await
    .unwrap();
    assert!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_ops_publication_field_adoption \
             WHERE source_kind='workbench_import'",
        )
        .fetch_one(database.pool())
        .await
        .unwrap()
            > 0,
        "an import writes its current fields into the same adoption stream rather than relying on the registration projection",
    );
    let unassigned_publication: Uuid = sqlx::query_scalar(
        "SELECT publication_ref FROM linggan_ops_publication \
         WHERE source_system='content_workbench' AND account_ref IS NULL",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    let app = app_with_database(database.clone());

    let account_request = Uuid::new_v4();
    let account_body = json!({
        "requestId": account_request,
        "domainRef": domain,
        "platform": "xhs",
        "accountName": "原生账号",
        "profileUrl": "https://example.test/xhs/profile",
        "platformUserId": "0123456789abcdef01234567"
    });
    let unauthenticated = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        None,
        account_body.clone(),
    )
    .await;
    assert_eq!(unauthenticated.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        hostile_post(
            app.clone(),
            "/api/local/ops/native/accounts",
            account_body.clone(),
        )
        .await,
        StatusCode::FORBIDDEN,
        "native commands remain behind the enclosing local-origin guard"
    );
    let invalid_request = Uuid::new_v4();
    let invalid_daily = json!({
        "requestId": invalid_request,
        "businessDate": "2026-02-30",
        "linksOpenedCount": 0,
        "followersGained": 0
    });
    let (invalid_status, invalid) = post(
        app.clone(),
        "/api/local/ops/native/daily-reports",
        Some(&owner_cookie),
        invalid_daily.clone(),
    )
    .await;
    assert_eq!(invalid_status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid["receipt"]["outcome"], "rejected");
    assert_eq!(invalid["receipt"]["code"], "ops_native_daily_invalid");
    let (invalid_replay_status, invalid_replay) = post(
        app.clone(),
        "/api/local/ops/native/daily-reports",
        Some(&owner_cookie),
        invalid_daily,
    )
    .await;
    assert_eq!(invalid_replay_status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid_replay["receipt"]["replayed"], true);
    let mut uppercase_identity = account_body.clone();
    uppercase_identity["requestId"] = json!(Uuid::new_v4());
    uppercase_identity["platformUserId"] = json!("0123456789ABCDEF01234567");
    let invalid_identity = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&owner_cookie),
        uppercase_identity,
    )
    .await;
    assert_eq!(invalid_identity.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        invalid_identity.1["receipt"]["code"],
        "ops_native_account_identity_invalid"
    );
    let unassigned_request = Uuid::new_v4();
    let unassigned_body = json!({
        "requestId": unassigned_request,
        "reportKind": "value",
        "viewCount": 1,
        "asOf": "2026-10-23T08:00:00+08:00"
    });
    let unassigned = post(
        app.clone(),
        &format!("/api/local/ops/native/publications/{unassigned_publication}/view-reports"),
        Some(&owner_cookie),
        unassigned_body.clone(),
    )
    .await;
    assert_eq!(unassigned.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        unassigned.1["receipt"]["code"],
        "ops_native_account_unassigned"
    );
    let unassigned_replay = post(
        app.clone(),
        &format!("/api/local/ops/native/publications/{unassigned_publication}/view-reports"),
        Some(&owner_cookie),
        unassigned_body,
    )
    .await;
    assert_eq!(unassigned_replay.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unassigned_replay.1["receipt"]["replayed"], true);
    let (status, account_response) = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&owner_cookie),
        account_body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(account_response["receipt"]["outcome"], "accepted");
    let account_ref = uuid(&account_response["receipt"]["recordRef"]);
    let (replay_status, replay) = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&owner_cookie),
        account_body.clone(),
    )
    .await;
    assert_eq!(replay_status, StatusCode::OK);
    assert_eq!(replay["receipt"]["replayed"], true);
    let mut expected = account_response["receipt"].clone();
    expected["replayed"] = json!(true);
    assert_eq!(replay["receipt"], expected);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_ops_account WHERE source_system='linggan_native'",
        )
        .fetch_one(database.pool())
        .await
        .unwrap(),
        1
    );
    let mut changed_account_body = account_body.clone();
    changed_account_body["accountName"] = Value::String("篡改后的载荷".to_owned());
    let (_, conflict) = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&owner_cookie),
        changed_account_body,
    )
    .await;
    assert_eq!(conflict["code"], "ops_native_request_conflict");

    let denied = post(
        app.clone(),
        "/api/local/ops/native/publications",
        Some(&other_cookie),
        publication_body(Uuid::new_v4(), account_ref),
    )
    .await;
    assert_eq!(denied.0, StatusCode::FORBIDDEN);
    assert_eq!(denied.1["receipt"]["outcome"], "rejected");
    let publication_request = Uuid::new_v4();
    let (status, publication) = post(
        app.clone(),
        "/api/local/ops/native/publications",
        Some(&owner_cookie),
        publication_body(publication_request, account_ref),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let publication_ref = uuid(&publication["receipt"]["recordRef"]);
    let date_precision: (Option<String>, String) = sqlx::query_as(
        "SELECT published_at::text,native_published_precision FROM linggan_ops_publication WHERE publication_ref=$1",
    )
    .bind(publication_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(date_precision, (None, "day".to_owned()));
    let native_title_adoption: (String, String, Option<String>, Uuid) = sqlx::query_as(
        "SELECT source_kind,disposition,value_text,source_request_ref \
           FROM linggan_ops_publication_field_adoption \
          WHERE publication_ref=$1 AND field_name='title'",
    )
    .bind(publication_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(
        native_title_adoption,
        (
            "native_registration".to_owned(),
            "adopted".to_owned(),
            Some("只知道日期的发布".to_owned()),
            publication_request,
        ),
        "an explicitly entered native title is a source-bound current field, not a list fallback",
    );

    let batch_good = publication_body(Uuid::new_v4(), account_ref);
    let mut batch_bad = publication_body(Uuid::new_v4(), account_ref);
    batch_bad["publishedOn"] = Value::String("2026-02-30".to_owned());
    let (batch_status, batch) = post(
        app.clone(),
        "/api/local/ops/native/publications/batch",
        Some(&owner_cookie),
        json!({"publications": [batch_good, batch_bad]}),
    )
    .await;
    assert_eq!(batch_status, StatusCode::OK);
    assert_eq!(batch["items"][0]["status"], StatusCode::CREATED.as_u16());
    assert_eq!(batch["items"][0]["receipt"]["outcome"], "accepted");
    let batch_publication_ref = uuid(&batch["items"][0]["receipt"]["recordRef"]);
    assert_eq!(
        batch["items"][1]["status"],
        StatusCode::UNPROCESSABLE_ENTITY.as_u16()
    );
    assert_eq!(
        batch["items"][1]["receipt"]["code"],
        "ops_native_publication_date_invalid"
    );

    let (batch_view_status, batch_view) = post(
        app.clone(),
        "/api/local/ops/native/view-reports/batch",
        Some(&owner_cookie),
        json!({"reports": [
            {"publicationRef": batch_publication_ref, "requestId": Uuid::new_v4(), "reportKind": "value", "viewCount": 0, "asOf": "2026-10-23T08:00:00+08:00"},
            {"publicationRef": Uuid::new_v4(), "requestId": Uuid::new_v4(), "reportKind": "value", "viewCount": 1, "asOf": "2026-10-23T08:00:00+08:00"}
        ]}),
    )
    .await;
    assert_eq!(batch_view_status, StatusCode::OK);
    assert_eq!(
        batch_view["items"][0]["status"],
        StatusCode::CREATED.as_u16()
    );
    assert_eq!(batch_view["items"][0]["receipt"]["outcome"], "accepted");
    assert_eq!(
        batch_view["items"][1]["status"],
        StatusCode::NOT_FOUND.as_u16()
    );
    assert_eq!(
        batch_view["items"][1]["receipt"]["code"],
        "ops_native_publication_not_found"
    );

    let mut invalid_publication = publication_body(Uuid::new_v4(), account_ref);
    invalid_publication["publishedOn"] = Value::String("2026-02-30".to_owned());
    let invalid_publication = post(
        app.clone(),
        "/api/local/ops/native/publications",
        Some(&owner_cookie),
        invalid_publication,
    )
    .await;
    assert_eq!(invalid_publication.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        invalid_publication.1["receipt"]["code"],
        "ops_native_publication_date_invalid"
    );

    let view_request = Uuid::new_v4();
    let (status, view) = post(
        app.clone(),
        &format!("/api/local/ops/native/publications/{publication_ref}/view-reports"),
        Some(&owner_cookie),
        json!({ "requestId": view_request, "reportKind": "value", "viewCount": 0, "asOf": "2026-10-23T08:00:00+08:00" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(view["receipt"]["outcome"], "accepted");
    let invalid_view = post(
        app.clone(),
        &format!("/api/local/ops/native/publications/{publication_ref}/view-reports"),
        Some(&owner_cookie),
        json!({ "requestId": Uuid::new_v4(), "reportKind": "value", "viewCount": 1, "asOf": "2026-10-23T08:00:00+16:00" }),
    )
    .await;
    assert_eq!(invalid_view.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        invalid_view.1["receipt"]["code"],
        "ops_native_as_of_invalid"
    );
    let invalid_zero_year = post(
        app.clone(),
        &format!("/api/local/ops/native/publications/{publication_ref}/view-reports"),
        Some(&owner_cookie),
        json!({ "requestId": Uuid::new_v4(), "reportKind": "value", "viewCount": 1, "asOf": "0000-10-23T08:00:00Z" }),
    )
    .await;
    assert_eq!(invalid_zero_year.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        invalid_zero_year.1["receipt"]["code"],
        "ops_native_as_of_invalid"
    );
    let stored_view: (i64, Uuid) = sqlx::query_as(
        "SELECT view_count,request_ref FROM linggan_ops_view_report WHERE publication_ref=$1",
    )
    .bind(publication_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(stored_view, (0, view_request));

    let daily_request = Uuid::new_v4();
    let daily_body = json!({
        "requestId": daily_request,
        "businessDate": "2026-10-20",
        "linksOpenedCount": null,
        "followersGained": null,
        "expectedVersion": null
    });
    let (status, daily) = post(
        app.clone(),
        "/api/local/ops/native/daily-reports",
        Some(&owner_cookie),
        daily_body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let daily_ref = uuid(&daily["receipt"]["recordRef"]);
    let (replay_status, replay) = post(
        app.clone(),
        "/api/local/ops/native/daily-reports",
        Some(&owner_cookie),
        daily_body,
    )
    .await;
    assert_eq!(replay_status, StatusCode::OK);
    assert_eq!(replay["receipt"]["replayed"], true);
    let daily = read_ops_daily(&database, OpsBusiness::All, Some("本人运营"), None)
        .await
        .unwrap();
    assert!(daily.items.iter().any(|item| {
        item.r#ref == daily_ref
            && item.source == "native"
            && item.native_version == Some(1)
            && item.member_ref == Some(owner)
            && item.links_opened.is_none()
            && item.followers_gained.is_none()
            && item.month_followers_gained.is_none()
            && item.execution == "not_filled"
    }));
    let (wrong_status, wrong) = post(
        app.clone(),
        "/api/local/ops/native/daily-reports",
        Some(&owner_cookie),
        json!({ "requestId": Uuid::new_v4(), "businessDate": "2026-10-20",
                "linksOpenedCount": 99, "followersGained": 99, "expectedVersion": 1,
                "dailyRef": Uuid::new_v4() }),
    )
    .await;
    assert_eq!(wrong_status, StatusCode::FORBIDDEN);
    assert_eq!(wrong["receipt"]["code"], "ops_native_daily_not_owned");
    let (status, updated) = post(
        app.clone(),
        "/api/local/ops/native/daily-reports",
        Some(&owner_cookie),
        json!({ "requestId": Uuid::new_v4(), "businessDate": "2026-10-20", "linksOpenedCount": 0, "followersGained": 0, "expectedVersion": 1, "dailyRef": daily_ref }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["receipt"]["resultingVersion"], 2);
    let stale = post(
        app.clone(),
        "/api/local/ops/native/daily-reports",
        Some(&owner_cookie),
        json!({ "requestId": Uuid::new_v4(), "businessDate": "2026-10-20", "linksOpenedCount": 1, "followersGained": 1, "expectedVersion": 1, "dailyRef": daily_ref }),
    )
    .await;
    assert_eq!(stale.0, StatusCode::CONFLICT);
    assert_eq!(stale.1["receipt"]["outcome"], "stale");
    let daily_row: (i64, Option<i32>, Option<i32>) = sqlx::query_as(
        "SELECT native_version,links_opened_count,followers_gained FROM linggan_ops_daily_report WHERE daily_ref=$1",
    )
    .bind(daily_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(daily_row, (2, Some(0), Some(0)));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_ops_daily_report_revision WHERE daily_ref=$1",
        )
        .bind(daily_ref)
        .fetch_one(database.pool())
        .await
        .unwrap(),
        2,
        "the stale write only adds its immutable receipt, not a revision"
    );
    let same_name = member(
        database.pool(),
        "same-name@example.test",
        "本人运营",
        "operator",
    )
    .await;
    let same_name_cookie = session(database.pool(), same_name).await;
    let (status, same_name_report) = post(
        app,
        "/api/local/ops/native/daily-reports",
        Some(&same_name_cookie),
        json!({ "requestId": Uuid::new_v4(), "businessDate": "2026-10-20",
                "linksOpenedCount": 0, "followersGained": 0, "expectedVersion": null }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let same_name_ref = uuid(&same_name_report["receipt"]["recordRef"]);
    let daily = read_ops_daily(&database, OpsBusiness::All, Some("本人运营"), None)
        .await
        .unwrap();
    assert!(
        daily
            .items
            .iter()
            .any(|item| item.r#ref == daily_ref && item.published > 0)
    );
    let other_daily = daily
        .items
        .iter()
        .find(|item| item.r#ref == same_name_ref)
        .unwrap();
    assert_eq!(other_daily.member_ref, Some(same_name));
    assert_eq!(other_daily.published, 0);
    assert_eq!(other_daily.month_published, 0);
    assert_eq!(other_daily.execution, "not_published");

    let accounts = read_ops_accounts(&database, OpsBusiness::All, None)
        .await
        .unwrap();
    assert!(
        accounts
            .items
            .iter()
            .any(|item| item.r#ref == account_ref && item.source == "native")
    );
    assert!(
        read_ops_businesses(&database)
            .await
            .unwrap()
            .iter()
            .any(|business| business.domain_ref == domain && business.account_count == 1)
    );
    let publications = read_ops_publications(
        &database,
        OpsBusiness::All,
        OpsPublicationFilter {
            page: 1,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let imported_item = publications
        .items
        .iter()
        .find(|item| item.source == "imported")
        .expect("the first page retains an imported publication");
    let imported_current: (String, Option<String>) = sqlx::query_as(
        "SELECT disposition,value_text FROM linggan_ops_publication_field_adoption \
         WHERE publication_ref=$1 AND field_name='title' \
         ORDER BY observed_at::timestamptz DESC,created_at DESC,adoption_ref DESC LIMIT 1",
    )
    .bind(imported_item.r#ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert!(
        imported_item.title.as_deref()
            == (imported_current.0 == "adopted")
                .then_some(imported_current.1.as_deref())
                .flatten(),
        "the list reads the imported baseline from field adoption, without falling back to the registration row",
    );
    assert!(publications.items.iter().any(|item| {
        item.r#ref == publication_ref
            && item.business_date == "2026-10-20"
            && item.source == "native"
            && item.publisher.as_deref() == Some("本人运营")
            && item.title.as_deref() == Some("只知道日期的发布")
    }));
    let overview = read_ops_overview(
        &database,
        OpsBusiness::All,
        &OpsOverviewQuery {
            slice: OverviewSlice::Week,
            today: Some("2026-10-23".to_owned()),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        overview.window.complete_through.as_deref(),
        Some("2026-10-11")
    );
    assert_eq!(
        (
            overview.native_facts.observed,
            overview.native_facts.latest_business_date.as_deref(),
            overview.native_facts.published,
            overview.native_facts.links_opened,
            overview.native_facts.followers_gained,
            overview.native_facts.hits,
        ),
        (true, Some("2026-10-20"), 2, Some(0), Some(0), 0),
        "native current facts must stay visible without claiming historical coverage",
    );
    let trend =
        read_ops_overview_trend(&database, OpsBusiness::All, Some("day"), Some("2026-10-23"))
            .await
            .unwrap();
    let native_day = trend
        .points
        .iter()
        .find(|point| point.start == "2026-10-20")
        .unwrap();
    assert_eq!(
        trend.native_latest_business_date.as_deref(),
        Some("2026-10-20")
    );
    assert_eq!(native_day.coverage, "not_migrated");
    assert!(native_day.native_facts);
    assert_eq!(
        (native_day.followers_gained, native_day.hits),
        (Some(0), Some(0))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn native_account_lifecycle_is_versioned_idempotent_and_never_edits_imported_rows() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_al_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let owner = member(
        database.pool(),
        "account-lifecycle-owner@example.test",
        "账号负责人",
        "operator",
    )
    .await;
    let other = member(
        database.pool(),
        "account-lifecycle-other@example.test",
        "无关运营",
        "operator",
    )
    .await;
    let domain = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO observation_domain (domain_ref,name) VALUES($1,'账号生命周期合成领域')",
    )
    .bind(domain)
    .execute(database.pool())
    .await
    .unwrap();
    let owner_cookie = session(database.pool(), owner).await;
    let other_cookie = session(database.pool(), other).await;
    let app = app_with_database(database.clone());

    let (created_status, created) = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(),
            "domainRef": domain,
            "platform": "xhs",
            "accountName": "生命周期账号",
            "profileUrl": "https://example.test/xhs/lifecycle",
            "platformUserId": "0123456789abcdef01234567"
        }),
    )
    .await;
    assert_eq!(created_status, StatusCode::CREATED);
    let account_ref = uuid(&created["receipt"]["recordRef"]);

    let update_body = json!({
        "requestId": Uuid::new_v4(),
        "expectedVersion": 1,
        "accountName": "生命周期账号（已维护）",
        "profileUrl": "https://example.test/xhs/lifecycle",
        "handle": "lifecycle",
        "status": "warming",
        "isRetained": true,
        "followerCount": 0,
        "deviceCode": "dev-lifecycle",
        "ipLocation": "上海",
        "notes": "隔离生命周期测试"
    });
    let (update_status, updated) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}"),
        Some(&owner_cookie),
        update_body.clone(),
    )
    .await;
    assert_eq!(update_status, StatusCode::OK);
    assert_eq!(updated["receipt"]["outcome"], "accepted");
    assert_eq!(updated["receipt"]["resultingVersion"], 2);
    let (replay_status, replay) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}"),
        Some(&owner_cookie),
        update_body,
    )
    .await;
    assert_eq!(replay_status, StatusCode::OK);
    assert_eq!(replay["receipt"]["replayed"], true);
    let mut expected = updated["receipt"].clone();
    expected["replayed"] = json!(true);
    assert_eq!(replay["receipt"], expected);
    let row: (
        String,
        String,
        Option<String>,
        String,
        bool,
        Option<i64>,
        i64,
    ) = sqlx::query_as(
        "SELECT account_name,status,handle,notes,is_retained,follower_count,native_version \
         FROM linggan_ops_account WHERE account_ref=$1",
    )
    .bind(account_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            "生命周期账号（已维护）".to_owned(),
            "warming".to_owned(),
            Some("lifecycle".to_owned()),
            "隔离生命周期测试".to_owned(),
            true,
            Some(0),
            2,
        )
    );
    let (unchanged_status, unchanged) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}"),
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 2,
            "accountName": "生命周期账号（已维护）", "profileUrl": "https://example.test/xhs/lifecycle",
            "handle": "lifecycle", "status": "warming", "isRetained": true, "followerCount": 0,
            "deviceCode": "dev-lifecycle", "ipLocation": "上海", "notes": "隔离生命周期测试"
        }),
    )
    .await;
    assert_eq!(unchanged_status, StatusCode::OK);
    assert_eq!(unchanged["receipt"]["outcome"], "unchanged");
    assert_eq!(unchanged["receipt"]["resultingVersion"], 2);
    let (stale_status, stale) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}"),
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 1,
            "accountName": "过期写入", "profileUrl": null, "handle": null, "status": "active",
            "isRetained": true, "followerCount": null, "deviceCode": null, "ipLocation": null, "notes": null
        }),
    )
    .await;
    assert_eq!(stale_status, StatusCode::CONFLICT);
    assert_eq!(stale["receipt"]["outcome"], "stale");
    let (denied_status, denied) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}"),
        Some(&other_cookie),
        json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 2,
            "accountName": "越权写入", "profileUrl": null, "handle": null, "status": "active",
            "isRetained": true, "followerCount": null, "deviceCode": null, "ipLocation": null, "notes": null
        }),
    )
    .await;
    assert_eq!(denied_status, StatusCode::FORBIDDEN);
    assert_eq!(denied["receipt"]["code"], "ops_native_forbidden");

    let archive_body = json!({
        "requestId": Uuid::new_v4(), "expectedVersion": 2, "reason": "账号暂停运营"
    });
    let (archive_status, archived) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}/archive"),
        Some(&owner_cookie),
        archive_body.clone(),
    )
    .await;
    assert_eq!(archive_status, StatusCode::OK);
    assert_eq!(archived["receipt"]["resultingVersion"], 3);
    let (_, archive_replay) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}/archive"),
        Some(&owner_cookie),
        archive_body,
    )
    .await;
    assert_eq!(archive_replay["receipt"]["replayed"], true);
    let (status, archived_page) =
        get(app.clone(), "/api/local/ops/accounts", Some(&owner_cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(archived_page["items"][0]["ref"], account_ref.to_string());
    assert_eq!(archived_page["items"][0]["status"], "archived");
    assert_eq!(archived_page["total"], 1);
    assert_eq!(archived_page["active"], 0);
    let archived_row: (String, String, Option<String>, i64) = sqlx::query_as(
        "SELECT native_record_state,ledger_state,native_archive_reason,native_version \
         FROM linggan_ops_account WHERE account_ref=$1",
    )
    .bind(account_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(
        archived_row,
        (
            "archived".to_owned(),
            "native_archived".to_owned(),
            Some("账号暂停运营".to_owned()),
            3,
        )
    );
    let (inactive_status, inactive) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}"),
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 3,
            "accountName": "不应写入", "profileUrl": null, "handle": null, "status": "active",
            "isRetained": true, "followerCount": null, "deviceCode": null, "ipLocation": null, "notes": null
        }),
    )
    .await;
    assert_eq!(inactive_status, StatusCode::CONFLICT);
    assert_eq!(inactive["receipt"]["code"], "ops_native_account_inactive");
    let (restore_status, restored) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}/restore"),
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 3, "reason": "恢复排期"
        }),
    )
    .await;
    assert_eq!(restore_status, StatusCode::OK);
    assert_eq!(restored["receipt"]["resultingVersion"], 4);
    let restored_row: (String, String, Option<String>, bool, i64) = sqlx::query_as(
        "SELECT native_record_state,ledger_state,native_archive_reason,native_archived_at IS NULL,native_version \
         FROM linggan_ops_account WHERE account_ref=$1",
    )
    .bind(account_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(restored_row.0, "active");
    assert_eq!(restored_row.1, "native_active");
    assert!(restored_row.2.is_none() && restored_row.3);
    assert_eq!(restored_row.4, 4);

    sqlx::query(
        "INSERT INTO observation_domain (domain_ref,name) VALUES($1,'历史迁入合成业务') \
         ON CONFLICT (domain_ref) DO NOTHING",
    )
    .bind(ops_export::ADHD_DOMAIN)
    .execute(database.pool())
    .await
    .unwrap();
    let historical_request = ops_export::first_export().request("2026-10-12T22:43:00+08:00");
    let historical_preview = preview_ops_import(&database, &historical_request)
        .await
        .unwrap();
    apply_ops_import(
        &database,
        &historical_request,
        &historical_preview.preview_hash,
    )
    .await
    .unwrap();
    let imported_ref: Uuid = sqlx::query_scalar(
        "SELECT account_ref FROM linggan_ops_account WHERE source_system='content_workbench' LIMIT 1",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    let (imported_status, imported) = post(
        app,
        &format!("/api/local/ops/native/accounts/{imported_ref}"),
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 1,
            "accountName": "不能覆盖历史", "profileUrl": null, "handle": null, "status": "active",
            "isRetained": true, "followerCount": null, "deviceCode": null, "ipLocation": null, "notes": null
        }),
    )
    .await;
    assert_eq!(imported_status, StatusCode::FORBIDDEN);
    assert_eq!(
        imported["receipt"]["code"],
        "ops_native_account_not_editable"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn native_account_responsibility_is_versioned_idempotent_and_group_bounded() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_resp_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let admin = member(
        database.pool(),
        "responsibility-admin@example.test",
        "管理员",
        "admin",
    )
    .await;
    let lead = member(
        database.pool(),
        "responsibility-lead@example.test",
        "组长",
        "lead",
    )
    .await;
    let owner = member(
        database.pool(),
        "responsibility-owner@example.test",
        "原负责人",
        "operator",
    )
    .await;
    let successor = member(
        database.pool(),
        "responsibility-successor@example.test",
        "接任运营",
        "operator",
    )
    .await;
    let other_group_member = member(
        database.pool(),
        "responsibility-other@example.test",
        "异组运营",
        "operator",
    )
    .await;
    let disabled = member(
        database.pool(),
        "responsibility-disabled@example.test",
        "停用运营",
        "operator",
    )
    .await;
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'责任交接合成领域')")
        .bind(domain)
        .execute(database.pool())
        .await
        .unwrap();
    let primary_group = Uuid::new_v4();
    let other_group = Uuid::new_v4();
    for (group_ref, display_name) in [(primary_group, "交接主组"), (other_group, "交接异组")]
    {
        sqlx::query(
            "INSERT INTO linggan_ops_group (group_ref,display_name,state,created_by_member_ref) \
             VALUES($1,$2,'active',$3)",
        )
        .bind(group_ref)
        .bind(display_name)
        .bind(admin)
        .execute(database.pool())
        .await
        .unwrap();
    }
    for (member_ref, group_ref) in [
        (lead, primary_group),
        (owner, primary_group),
        (successor, primary_group),
        (other_group_member, other_group),
    ] {
        sqlx::query(
            "INSERT INTO linggan_ops_group_membership_event \
             (event_ref,group_ref,member_ref,action,acted_by_member_ref,reason,request_ref) \
             VALUES($1,$2,$3,'joined',$4,'合成交接分组',$5)",
        )
        .bind(Uuid::new_v4())
        .bind(group_ref)
        .bind(member_ref)
        .bind(admin)
        .bind(Uuid::new_v4())
        .execute(database.pool())
        .await
        .unwrap();
    }
    let app = app_with_database(database.clone());
    let admin_cookie = session(database.pool(), admin).await;
    let lead_cookie = session(database.pool(), lead).await;
    let owner_cookie = session(database.pool(), owner).await;
    let (status, created) = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(), "domainRef": domain, "platform": "xhs",
            "accountName": "待交接原生账号", "profileUrl": "https://example.test/xhs/responsibility",
            "platformUserId": "0123456789abcdef01234567"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let account_ref = uuid(&created["receipt"]["recordRef"]);
    let transfer_request = Uuid::new_v4();
    let transfer_body = json!({
        "requestId": transfer_request, "nextMemberRef": successor, "expectedVersion": 1,
        "reason": "本周排班交接"
    });
    let (status, transferred) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}/responsibility"),
        Some(&lead_cookie),
        transfer_body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(transferred["receipt"]["outcome"], "accepted");
    assert_eq!(transferred["receipt"]["resultingVersion"], 2);
    let (status, replay) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}/responsibility"),
        Some(&lead_cookie),
        transfer_body,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(replay["receipt"]["replayed"], true);
    let current: (Option<Uuid>, i64, String, i64) = sqlx::query_as(
        "SELECT current_responsible_member_ref,responsibility_version,source_system,native_version \
         FROM linggan_ops_account WHERE account_ref=$1",
    )
    .bind(account_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(
        current,
        (Some(successor), 2, "linggan_native".to_owned(), 1)
    );
    let (status, account_page) = get(
        app.clone(),
        &format!("/api/local/ops/accounts?domain={domain}"),
        Some(&lead_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let rendered_account = account_page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["ref"] == account_ref.to_string())
        .unwrap();
    assert_eq!(
        rendered_account["currentResponsibleMemberRef"],
        successor.to_string()
    );
    assert_eq!(rendered_account["currentResponsibleName"], "接任运营");
    assert_eq!(rendered_account["responsibilityVersion"], 2);
    // 页签按当前负责人：另建一个仍归原负责人的账号，筛选与计数都只看当前负责人。
    let (status, kept) = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(), "domainRef": domain, "platform": "xhs",
            "accountName": "仍归原负责人账号", "profileUrl": "https://example.test/xhs/kept",
            "platformUserId": "0123456789abcdef01234568"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let kept_ref = uuid(&kept["receipt"]["recordRef"]);
    let (status, all_page) = get(
        app.clone(),
        &format!("/api/local/ops/accounts?domain={domain}"),
        Some(&lead_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all_page["total"], 2);
    let (status, _) = get(
        app.clone(),
        &format!("/api/local/ops/accounts?domain={domain}&operator=legacy"),
        Some(&lead_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let tabs: Vec<(String, String)> = all_page["responsibles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tab| {
            (
                tab["memberRef"].as_str().unwrap().to_owned(),
                tab["displayName"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut expected_tabs = vec![
        (owner.to_string(), "原负责人".to_owned()),
        (successor.to_string(), "接任运营".to_owned()),
    ];
    expected_tabs.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    assert_eq!(
        tabs, expected_tabs,
        "tabs are the current responsibles, not the registrants"
    );
    for (who, only) in [(successor, account_ref), (owner, kept_ref)] {
        let (status, page) = get(
            app.clone(),
            &format!("/api/local/ops/accounts?domain={domain}&responsible={who}"),
            Some(&lead_cookie),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["ref"], only.to_string());
        assert_eq!(page["total"], 1, "the count follows the selected tab");
        let active = i64::from(items[0]["status"] == "active");
        assert_eq!(page["active"], active, "运营中 counts status=active only");
    }
    let (status, roster) = get(app.clone(), "/api/local/ops/members", Some(&lead_cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(roster.as_array().unwrap().iter().any(|item| {
        item["memberRef"] == successor.to_string()
            && item["displayName"] == "接任运营"
            && item["role"] == "operator"
    }));
    let change_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_ops_account_responsibility_change WHERE account_ref=$1",
    )
    .bind(account_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(
        change_count, 1,
        "an identical request cannot write a second handover"
    );
    let (status, cross_group) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}/responsibility"),
        Some(&lead_cookie),
        json!({
            "requestId": Uuid::new_v4(), "nextMemberRef": other_group_member, "expectedVersion": 2,
            "reason": "错误跨组交接"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(cross_group["receipt"]["code"], "ops_native_forbidden");
    let (status, unassigned) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}/responsibility"),
        Some(&admin_cookie),
        json!({
            "requestId": Uuid::new_v4(), "nextMemberRef": null, "expectedVersion": 2,
            "reason": "离职后待管理员接管"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(unassigned["receipt"]["resultingVersion"], 3);
    let (status, after_unassign) = get(
        app.clone(),
        &format!("/api/local/ops/accounts?domain={domain}&responsible={successor}"),
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after_unassign["total"], 0);
    assert!(after_unassign["items"].as_array().unwrap().is_empty());
    assert!(
        after_unassign["responsibles"]
            .as_array()
            .unwrap()
            .iter()
            .all(|tab| tab["memberRef"] != successor.to_string()),
        "a member who no longer holds an account loses the tab"
    );
    sqlx::query("UPDATE linggan_ops_member SET state='disabled',disabled_at=scope_001_now() WHERE member_ref=$1")
        .bind(disabled)
        .execute(database.pool())
        .await
        .unwrap();
    let (status, inactive_target) = post(
        app.clone(),
        &format!("/api/local/ops/native/accounts/{account_ref}/responsibility"),
        Some(&admin_cookie),
        json!({
            "requestId": Uuid::new_v4(), "nextMemberRef": disabled, "expectedVersion": 3,
            "reason": "不能把账号交给已停用成员"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        inactive_target["receipt"]["code"],
        "ops_native_responsibility_target_inactive"
    );
    let (status, stale) = post(
        app,
        &format!("/api/local/ops/native/accounts/{account_ref}/responsibility"),
        Some(&admin_cookie),
        json!({
            "requestId": Uuid::new_v4(), "nextMemberRef": successor, "expectedVersion": 2,
            "reason": "过期页面不能覆盖新责任"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        stale["receipt"]["code"],
        "ops_native_responsibility_version_stale"
    );
    let change_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_ops_account_responsibility_change WHERE account_ref=$1",
    )
    .bind(account_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(
        change_count, 2,
        "rejected and stale commands never become handover history"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn publication_sync_target_migration_preserves_manually_updated_domains() {
    let migration = include_str!("../../../../database/migrations/0274_ops_account_profile_and_sync_target.sql");
    let (previous, _) = full_schema_fixture::FULL_MIGRATIONS.split_once(migration).unwrap();
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_tgt_{}", Uuid::new_v4().simple());
    let db = linggan_storage_postgres::testing::isolated_proof_schema(&url, &schema, previous)
        .await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO observation_domain(domain_ref,name)
             VALUES ('00000000-0000-4000-8000-000000000098','合成同步领域');
         INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,source)
             SELECT gen_random_uuid(),'xhs','creator',key,'manual'
               FROM (VALUES ('sync-only'),('manually-enrolled')) AS targets(key);
         INSERT INTO collection_observation_target_transition
             (transition_ref,target_ref,to_state,actor,reason_code)
             SELECT gen_random_uuid(),target_ref,'pending_decision','person','ops_publication_sync_control_target'
               FROM collection_observation_target WHERE identity_key IN ('sync-only','manually-enrolled');
         INSERT INTO observation_domain_target(domain_ref,target_ref,role,created_at,updated_at)
             SELECT '00000000-0000-4000-8000-000000000098',target_ref,'primary',
                    '2026-12-09 08:00:00+08', '2026-12-09 08:00:00.000003+08'
               FROM collection_observation_target WHERE identity_key IN ('sync-only','manually-enrolled');
         INSERT INTO collection_acquisition_request
             (request_ref,target_ref,domain_ref,observation_role,lane,purpose,requested_by,requested_at)
             SELECT gen_random_uuid(),target_ref,'00000000-0000-4000-8000-000000000098','primary',
                    'deep_archive','ops_publication_sync','person','2026-12-09 08:00:00.000010+08'
               FROM collection_observation_target WHERE identity_key IN ('sync-only','manually-enrolled');
         UPDATE observation_domain_target SET updated_at='2026-12-09 08:10:00+08'
          WHERE target_ref=(SELECT target_ref FROM collection_observation_target WHERE identity_key='manually-enrolled');",
    ).execute(db.pool()).await.unwrap();
    sqlx::raw_sql(migration).execute(db.pool()).await.unwrap();
    let purposes: Vec<(String, String)> = sqlx::query_as(
        "SELECT identity_key,purpose_kind FROM collection_observation_target
          WHERE identity_key IN ('sync-only','manually-enrolled') ORDER BY identity_key",
    ).fetch_all(db.pool()).await.unwrap();
    assert_eq!(purposes, [
        ("manually-enrolled".to_owned(), "long_term".to_owned()),
        ("sync-only".to_owned(), "ops_publication_sync".to_owned()),
    ]);
    assert_eq!(sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM collection_acquisition_request WHERE purpose='ops_publication_sync'",
    ).fetch_one(db.pool()).await.unwrap(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn publication_sync_reuses_a_registered_signed_link_without_granting_access() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_signed_sync_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url, &schema, full_schema_fixture::FULL_MIGRATIONS,
    ).await.unwrap();
    let owner = member(database.pool(), "signed-sync@example.test", "同步测试", "operator").await;
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'同步测试业务')")
        .bind(domain).execute(database.pool()).await.unwrap();
    let app = app_with_database(database.clone());
    let cookie = session(database.pool(), owner).await;
    let (status, account) = post(
        app.clone(), "/api/local/ops/native/accounts", Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "domainRef": domain, "platform": "xhs",
            "accountName": "同步测试账号",
            "profileUrl": "https://www.xiaohongshu.com/user/profile/0123456789abcdef01234567",
        }),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{account}");
    let account_ref = uuid(&account["receipt"]["recordRef"]);
    for publication_url in [
        "https://xiaohongshu.com/explore/6650a1b2c3d4e5f60718293b?xsec_token=SYNTHETIC",
        "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293c#?xsec_token=SYNTHETIC",
    ] {
        let (status, publication) = post(
            app.clone(), "/api/local/ops/native/publications", Some(&cookie),
            json!({
                "requestId": Uuid::new_v4(), "accountRef": account_ref,
                "publicationUrl": publication_url, "publishedOn": "2026-12-07"
            }),
        ).await;
        assert_eq!(status, StatusCode::CREATED, "{publication}");
        let publication_ref = uuid(&publication["receipt"]["recordRef"]);
        let (status, receipt) = post(
            app.clone(), "/api/local/ops/publication-syncs", Some(&cookie),
            json!({"idempotencyKey": Uuid::new_v4(), "publicationRefs": [publication_ref]}),
        ).await;
        assert_eq!(status, StatusCode::CREATED, "{receipt}");
        assert_eq!(receipt["items"][0]["code"], "ops_sync_execution_locator_unavailable");
    }
    let (status, publication) = post(
        app.clone(), "/api/local/ops/native/publications", Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "accountRef": account_ref,
            "publicationUrl": "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293a?xsec_token=SYNTHETIC_SAVED_LINK",
            "publishedOn": "2026-12-07"
        }),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{publication}");
    let publication_ref = uuid(&publication["receipt"]["recordRef"]);
    let (status, receipt) = post(
        app.clone(), "/api/local/ops/publication-syncs", Some(&cookie),
        json!({"idempotencyKey": Uuid::new_v4(), "publicationRefs": [publication_ref]}),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    assert_eq!(receipt["items"][0]["decision"], "blocked");
    assert_eq!(receipt["items"][0]["code"], "authorization_missing");
    assert!(receipt["items"][0]["workOrderRef"].is_null());
    assert!(!receipt.to_string().contains("SYNTHETIC_SAVED_LINK"));
    let source: (String, String, i64) = sqlx::query_as(
        "SELECT expected_content_id,expected_author_id,publication_version FROM linggan_ops_publication_execution_locator WHERE publication_ref=$1",
    ).bind(publication_ref).fetch_one(database.pool()).await.unwrap();
    assert_eq!(source, ("6650a1b2c3d4e5f60718293a".into(), "0123456789abcdef01234567".into(), 1));
    let (target_ref, purpose): (Uuid, String) = sqlx::query_as(
        "SELECT target_ref,purpose_kind FROM collection_observation_target WHERE identity_key=$1",
    ).bind(&source.1).fetch_one(database.pool()).await.unwrap();
    assert_eq!(purpose, "ops_publication_sync");
    let identity = linggan_contracts::TargetIdentity::creator("xhs", &source.1).unwrap();
    let (enrolled, _) = linggan_evidence::store_pending_target(
        &database, &identity, linggan_contracts::TargetSource::Manual, Some("手动观察"), None, Some(domain),
    ).await.unwrap();
    assert_eq!(enrolled.target_ref, target_ref);
    assert_eq!(sqlx::query_scalar::<_, String>(
        "SELECT purpose_kind FROM collection_observation_target WHERE target_ref=$1"
    ).bind(target_ref).fetch_one(database.pool()).await.unwrap(), "long_term");
    // An account correction retains the original signed post URL. Each version must
    // have its own immutable author binding, even when the URL bytes are identical.
    let (status, corrected) = post(
        app.clone(), "/api/local/ops/native/accounts", Some(&cookie),
        json!({
            "requestId": Uuid::new_v4(), "domainRef": domain, "platform": "xhs",
            "accountName": "更正后的账号",
            "profileUrl": "https://www.xiaohongshu.com/user/profile/abcdef0123456789abcdef01",
        }),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{corrected}");
    let corrected_ref = uuid(&corrected["receipt"]["recordRef"]);
    let (status, moved) = post(
        app.clone(), &format!("/api/local/ops/native/publications/{publication_ref}/operator-changes"),
        Some(&cookie), json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 1, "action": "edit",
            "changes": {"accountRef": corrected_ref},
        }),
    ).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    let (status, second) = post(
        app.clone(), "/api/local/ops/publication-syncs", Some(&cookie),
        json!({"idempotencyKey": Uuid::new_v4(), "publicationRefs": [publication_ref]}),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(second["items"][0]["code"], "authorization_missing", "{second}");
    let sources: Vec<(i64, Uuid, String, Uuid)> = sqlx::query_as(
        "SELECT publication_version, account_ref, expected_author_id, locator_ref
           FROM linggan_ops_publication_execution_locator WHERE publication_ref=$1 ORDER BY publication_version",
    ).bind(publication_ref).fetch_all(database.pool()).await.unwrap();
    assert_eq!(sources.len(), 2);
    assert_eq!((sources[0].0, sources[0].1, sources[0].2.as_str()), (1, account_ref, source.1.as_str()));
    assert_eq!((sources[1].0, sources[1].1, sources[1].2.as_str()), (2, corrected_ref, "abcdef0123456789abcdef01"));
    assert_ne!(sources[0].3, sources[1].3);
    let (status, repeated) = post(
        app, &format!("/api/local/ops/native/publications/{publication_ref}/execution-locators"),
        Some(&cookie), json!({
            "requestId": Uuid::new_v4(),
            "signedLocator": "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293a?xsec_token=SYNTHETIC_SAVED_LINK",
        }),
    ).await;
    assert_eq!(status, StatusCode::CREATED, "{repeated}");
    assert_eq!(uuid(&repeated["receipt"]["recordRef"]), sources[1].3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn publication_sync_requires_explicit_scope_and_then_uses_exact_collection_work() {
    exercise_publication_sync_author(true, false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn publication_sync_reports_wrong_author_and_rejects_its_media() {
    exercise_publication_sync_author(false, false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn publication_sync_douyin_dispatches_and_verifies_the_author() {
    exercise_publication_sync_author(true, true).await;
    exercise_publication_sync_author(false, true).await;
}

async fn ops_test_installation(database: &Database, name: &str, station_ref: Uuid) -> (Uuid, String) {
    let installation_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO execution_station(station_ref,display_name,daily_work_quota) \
         VALUES($1,$2,10000)",
    )
    .bind(station_ref)
    .bind(name)
    .execute(database.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO plugin_installation \
         (installation_ref,install_key,station_ref,claim_kind,claimed_at,plugin_version,capabilities) \
         VALUES($1,$2,$3,'person',scope_001_now(),'0.8.61', \
                '[\"content_detail\",\"media_slots\",\"xhs.pageAccess\"]'::jsonb)",
    )
    .bind(installation_ref)
    .bind(installation_ref.to_string())
    .bind(station_ref)
    .execute(database.pool())
    .await
    .unwrap();
    set_station_accepting(database, station_ref, true, "person")
        .await
        .unwrap();
    let grant = rotate_installation_credential(database, installation_ref)
        .await
        .unwrap();
    let credential = grant.raw_credential.expose_once().to_owned();
    activate_installation_credential(
        database,
        installation_ref,
        grant.credential_ref,
        &credential,
    )
    .await
    .unwrap();
    (installation_ref, credential)
}

async fn exercise_publication_sync_author(author_matches: bool, douyin: bool) {
    let platform = if douyin { "douyin" } else { "xhs" };
    let author = if douyin { "MS4wLjABAAAAExample" } else { "0123456789abcdef01234567" };
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_sync_http_{}", Uuid::new_v4().simple());
    let database = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let owner = member(
        database.pool(),
        "sync-owner@example.test",
        "同步本人",
        "operator",
    )
    .await;
    let other = member(
        database.pool(),
        "sync-other@example.test",
        "同步他人",
        "operator",
    )
    .await;
    let domain = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain (domain_ref,name) VALUES($1,'同步合成领域')")
        .bind(domain)
        .execute(database.pool())
        .await
        .unwrap();
    let app = app_with_database(database.clone());
    let owner_cookie = session(database.pool(), owner).await;
    let other_cookie = session(database.pool(), other).await;
    let (status, account) = post(
        app.clone(),
        "/api/local/ops/native/accounts",
        Some(&owner_cookie),
        if douyin {
            json!({"requestId": Uuid::new_v4(), "domainRef": domain, "platform": platform,
                "accountName": "同步抖音账号", "profileUrl": format!("https://www.douyin.com/user/{author}")})
        } else { json!({
            "requestId": Uuid::new_v4(), "domainRef": domain, "platform": "xhs",
            "accountName": "同步小红书账号", "profileUrl": "https://example.test/xhs/sync",
            "platformUserId": author
        }) },
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let account_ref = uuid(&account["receipt"]["recordRef"]);
    let note = if douyin { "7123456789012345678" } else { "6650a1b2c3d4e5f60718293a" };
    let (status, publication) = post(
        app.clone(),
        "/api/local/ops/native/publications",
        Some(&owner_cookie),
        json!({
            "requestId": Uuid::new_v4(), "accountRef": account_ref,
            "publicationUrl": if douyin { format!("https://www.douyin.com/user/{author}?modal_id={note}") } else { format!("https://www.xiaohongshu.com/explore/{note}") },
            "publishedOn": "2026-10-20"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let publication_ref = uuid(&publication["receipt"]["recordRef"]);
    let request_ref = Uuid::new_v4();
    let body = json!({ "idempotencyKey": request_ref, "publicationRefs": [publication_ref] });
    if !douyin {
        // Selection spans the entire filtered set, independently of the current ledger page.
        let selection = format!(
            "/api/local/ops/publications?sync_candidates=true&domain={domain}&page=2&from=2026-10-20&to=2026-10-20"
        );
        let (status, options) = get(app.clone(), &selection, Some(&owner_cookie)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(options["items"].as_array().unwrap().len(), 1);
        assert_eq!(options["items"][0]["ref"], publication_ref.to_string());
        assert_eq!(options["items"][0]["businessDate"], "2026-10-20");
        assert_eq!(options["items"][0]["hasDetail"], false);
        assert_eq!(options["items"][0]["issue"], "ops_sync_execution_locator_unavailable");
        assert!(options["items"][0].get("url").is_none());
        for (cookie, path) in [
            (&other_cookie, selection.clone()),
            (&owner_cookie, selection.replace("10-20", "10-19")),
            (&owner_cookie, format!("{selection}&platform=douyin")),
            (&owner_cookie, format!("{selection}&views=hit")),
            (&owner_cookie, format!("{selection}&account=absent")),
            (&owner_cookie, format!("{selection}&deleted=true")),
        ] {
            let (status, hidden) = get(app.clone(), &path, Some(cookie)).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(hidden["items"], json!([]));
        }
        assert_eq!(
            hostile_post(
                app.clone(),
                "/api/local/ops/publication-syncs",
                body.clone()
            )
            .await,
            StatusCode::FORBIDDEN
        );
        let (status, first) = post(
            app.clone(),
            "/api/local/ops/publication-syncs",
            Some(&owner_cookie),
            body.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(first["replayed"], false);
        assert_eq!(first["items"][0]["decision"], "blocked");
        assert_eq!(
            first["items"][0]["code"],
            "ops_sync_execution_locator_unavailable"
        );
        assert!(first["items"][0]["acquisitionRequestRef"].is_null());
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM collection_acquisition_request")
                .fetch_one(database.pool())
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM collection_work_order")
                .fetch_one(database.pool())
                .await
                .unwrap(),
            0
        );
        let (wrong_status, wrong) = post(
            app.clone(),
            &format!("/api/local/ops/native/publications/{publication_ref}/execution-locators"),
            Some(&owner_cookie),
            json!({ "requestId": Uuid::new_v4(), "signedLocator":
                "https://www.xiaohongshu.com/explore/aaaaaaaaaaaaaaaaaaaaaaaa?xsec_token=SYNTHETIC&xsec_source=pc_user" }),
        ).await;
        assert_eq!(wrong_status, StatusCode::CONFLICT);
        assert_eq!(
            wrong["receipt"]["code"],
            "ops_native_execution_locator_identity_conflict"
        );
        assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM linggan_ops_publication_execution_locator WHERE publication_ref=$1")
            .bind(publication_ref).fetch_one(database.pool()).await.unwrap(), 0);
        let signed_locator = format!(
            "https://www.xiaohongshu.com/explore/{note}?xsec_token=SYNTHETIC_SIGNED_INPUT&xsec_source=pc_user"
        );
        let (status, locator) = post(
            app.clone(),
            &format!("/api/local/ops/native/publications/{publication_ref}/execution-locators"),
            Some(&owner_cookie),
            json!({ "requestId": Uuid::new_v4(), "signedLocator": signed_locator }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(locator["receipt"]["outcome"], "accepted");
        assert!(
            locator["receipt"].get("signedLocator").is_none(),
            "a signed execution input is never echoed in a command receipt"
        );
        let frozen_source: (String, String, i64) = sqlx::query_as(
            "SELECT expected_content_id,expected_author_id,publication_version \
               FROM linggan_ops_publication_execution_locator WHERE publication_ref=$1",
        )
        .bind(publication_ref)
        .fetch_one(database.pool())
        .await
        .unwrap();
        assert_eq!(
            frozen_source,
            (note.to_owned(), "0123456789abcdef01234567".to_owned(), 1)
        );
    } else {
        let (status, blocked) = post(app.clone(), "/api/local/ops/publication-syncs",
            Some(&owner_cookie), body.clone()).await;
        assert_eq!(status, StatusCode::CREATED, "{blocked}");
        assert_eq!(blocked["items"][0]["code"], "authorization_missing", "{blocked}");
    }
    let (status, sourced_sync) = post(
        app.clone(),
        "/api/local/ops/publication-syncs",
        Some(&owner_cookie),
        json!({ "idempotencyKey": Uuid::new_v4(), "publicationRefs": [publication_ref] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(sourced_sync["items"][0]["decision"], "blocked");
    assert_eq!(
        sourced_sync["items"][0]["code"], "authorization_missing",
        "a frozen locator alone does not authorize platform work"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM collection_acquisition_request")
            .fetch_one(database.pool())
            .await
            .unwrap(),
        if douyin { 2 } else { 1 },
        "a refused authorization decision remains auditable"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM collection_work_order")
            .fetch_one(database.pool())
            .await
            .unwrap(),
        0,
        "no authorization means no queue instruction"
    );
    let designated = std::env::var("LINGGAN_OPS_DOUYIN_STATION_REF")
        .ok()
        .filter(|_| douyin)
        .map(|value| Uuid::parse_str(&value).unwrap());
    let station = designated.unwrap_or_else(Uuid::new_v4);
    // The matching Douyin case exercises an explicitly routed single-publication grant.
    // The mismatch case uses the daily authorization without an installation pin.
    let pinned = douyin && author_matches;
    let install = || ops_test_installation(&database, "运营同步隔离工位", station);
    let paired = if pinned { Some(install().await) } else { None };
    let authorization_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO collection_acquisition_authorization \
         (authorization_ref,platform,target_kind,lane,purpose,max_works_per_target, \
          allowed_task_templates,allowed_dispatch_lanes,max_work_units,granted_by,expires_at,max_targets) \
         VALUES($1,$2,'creator','deep_archive',$3,1, \
                ARRAY['ops_publication_sync'],ARRAY['batch'],1,'person', \
                scope_001_now()+interval '1 day',1)",
    )
    .bind(authorization_ref)
    .bind(platform)
    .bind(if let Some((installation_ref, _)) = &paired {
        format!("ops_publication_sync:{publication_ref}:installation:{installation_ref}")
    } else if douyin {
        "ops_publication_sync".to_owned()
    } else {
        format!("ops_publication_sync:{publication_ref}")
    })
    .execute(database.pool())
    .await
    .unwrap();
    let public_app = router_with_public_access(
        LocalWebState {
            database: LocalDatabaseState::Ready(Arc::new(database.clone())),
            active_media_sessions: Arc::new(tokio::sync::Mutex::new(BTreeSet::new())),
            account_digest_key: None,
        },
        public_access::PublicAccess::parse("https://intelligence.example.com").unwrap(),
    );
    let public_sync = |cookie: &str| {
        Request::builder()
            .method("POST")
            .uri("/api/local/ops/publication-syncs")
            .header(header::HOST, "intelligence.example.com")
            .header("x-forwarded-proto", "https")
            .header(header::ORIGIN, "https://intelligence.example.com")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, cookie)
            .body(Body::from(json!({
                "idempotencyKey": Uuid::new_v4(), "publicationRefs": [publication_ref]
            }).to_string()))
            .unwrap()
    };
    if !pinned && designated.is_some() {
        let blocked = public_app.clone().oneshot(public_sync(&owner_cookie)).await.unwrap();
        let response: Value = serde_json::from_slice(
            &to_bytes(blocked.into_body(), 65_536).await.unwrap(),
        ).unwrap();
        let item = &response["items"][0];
        assert_eq!(item["decision"], "blocked", "{response}");
        assert_eq!(item["code"], "station_unavailable");
        assert!(item["workOrderRef"].is_null());
    }
    let (installation_ref, credential) = match paired {
        Some(pair) => pair,
        None => install().await,
    };
    let accepted = public_app.clone().oneshot(public_sync(&owner_cookie)).await.unwrap();
    let status = accepted.status();
    let accepted_sync: Value = serde_json::from_slice(
        &to_bytes(accepted.into_body(), 65_536).await.unwrap(),
    ).unwrap();
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(accepted_sync["items"][0]["decision"], "accepted");
    assert_eq!(accepted_sync["items"][0]["code"], "within_authorization");
    let accepted_request_ref = uuid(&accepted_sync["requestRef"]);
    assert!(accepted_sync["items"][0]["execution"]["images"].is_null());
    let forbidden = public_app.oneshot(public_sync(&other_cookie)).await.unwrap();
    assert_eq!(forbidden.status(), StatusCode::CREATED);
    let forbidden: Value = serde_json::from_slice(
        &to_bytes(forbidden.into_body(), 65_536).await.unwrap(),
    ).unwrap();
    assert_eq!(forbidden["items"][0]["decision"], "forbidden");
    assert!(forbidden["items"][0]["workOrderRef"].is_null());

    let publication_filter = OpsPublicationFilter {
        publication_ref: Some(publication_ref),
        page: 1,
        ..Default::default()
    };
    for (viewer, expected_receipt) in [(owner, Some(accepted_request_ref)), (other, None)] {
        let visible = read_ops_publications_scoped(
            &database, OpsBusiness::Domain(domain), publication_filter.clone(), Some(&[owner]), Some(viewer),
        ).await.unwrap();
        assert_eq!(visible.items.len(), 1);
        assert_eq!(visible.items[0].sync.state, "queued");
        assert_eq!(visible.items[0].sync.request_ref, expected_receipt);
    }
    let collection_request_ref = uuid(&accepted_sync["items"][0]["acquisitionRequestRef"]);
    let work_order_ref = uuid(&accepted_sync["items"][0]["workOrderRef"]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM collection_work_order_ops_publication_target \
             WHERE work_order_ref=$1 AND publication_ref=$2 AND publication_version=1 \
               AND content_external_id=$3 AND author_external_id=$4 AND acquire_media"
        )
        .bind(work_order_ref)
        .bind(publication_ref)
        .bind(note)
        .bind(author)
        .fetch_one(database.pool())
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM collection_work_order_material_target WHERE work_order_ref=$1"
        )
        .bind(work_order_ref)
        .fetch_one(database.pool())
        .await
        .unwrap(),
        0,
        "the admitted post is not fabricated as Material"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM collection_acquisition_request WHERE request_ref=$1 AND purpose='ops_publication_sync'"
        )
        .bind(collection_request_ref)
        .fetch_one(database.pool())
        .await
        .unwrap(),
        1
    );
    let (status, replay) = post(
        app.clone(),
        "/api/local/ops/publication-syncs",
        Some(&owner_cookie),
        body,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(replay["replayed"], true);
    let (status, conflict) = post(
        app.clone(),
        "/api/local/ops/publication-syncs",
        Some(&other_cookie),
        json!({ "idempotencyKey": request_ref, "publicationRefs": [publication_ref] }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["code"], "ops_sync_request_conflict");

    let admin = member(
        database.pool(),
        "sync-admin@example.test",
        "同步管理员",
        "admin",
    )
    .await;
    let admin_cookie = session(database.pool(), admin).await;
    let (status, stopped) = post(
        app.clone(),
        &format!("/api/local/auth/members/{owner}/deactivate"),
        Some(&admin_cookie),
        json!({"requestId":Uuid::new_v4(),"expectedVersion":1,"reason":"合成同步发起人离职"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stopped}");
    let (status, _) = post(
        app.clone(),
        "/api/local/ops/publication-syncs",
        Some(&owner_cookie),
        json!({"idempotencyKey":Uuid::new_v4(),"publicationRefs":[publication_ref]}),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let stored_actor: Uuid = sqlx::query_scalar(
        "SELECT actor_member_ref FROM linggan_ops_publication_sync_request WHERE request_ref=$1",
    )
    .bind(accepted_request_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(stored_actor, owner);
    // This stays entirely inside the isolated proof database, but exercises the actual shared
    // queue → live claim → Attempt → Package → Receipt path rather than inserting a package.
    let observed_account = report_account_eligibility(
        &database,
        installation_ref,
        &credential,
        AccountEligibilityObservation::Authenticated {
            raw_platform_account_id: "0123456789abcdef01234567",
        },
        Some(b"ops-publication-sync-isolated-proof"),
    )
    .await
    .unwrap();
    bind_observation_account(
        &database,
        observed_account.account_ref.expect("authenticated account"),
        installation_ref,
        "person",
    )
    .await
    .unwrap();
    if douyin {
        let old = decide_dispatch(&database, &installation_ref.to_string(), &credential).await.unwrap();
        assert!(!matches!(old, DispatchDecision::Dispatch { .. }));
        sqlx::query("UPDATE plugin_installation SET plugin_version='0.8.74',capabilities=capabilities || '[\"douyin.detail.v1\"]'::jsonb WHERE installation_ref=$1")
            .bind(installation_ref).execute(database.pool()).await.unwrap();
    }
    let other_installation = if pinned || designated.is_some() {
        let (other_id, other_credential) = ops_test_installation(&database, "另一台可用抖音工位", Uuid::new_v4()).await;
        sqlx::query("UPDATE plugin_installation SET plugin_version='0.9.2',capabilities=capabilities || '[\"douyin.detail.v1\"]'::jsonb WHERE installation_ref=$1")
            .bind(other_id).execute(database.pool()).await.unwrap();
        let first = decide_dispatch(&database, &other_id.to_string(), &other_credential).await.unwrap();
        assert!(matches!(first, DispatchDecision::NothingWaiting), "an unassigned plugin must not take daily Douyin work: {first:?}");
        Some((other_id, other_credential))
    } else {
        None
    };
    let dispatch = decide_dispatch(&database, &installation_ref.to_string(), &credential)
        .await
        .unwrap();
    let DispatchDecision::Dispatch {
        task_id,
        task_spec,
        execution_source_url: Some(execution_source_url),
        ..
    } = dispatch
    else {
        panic!("the exact Ops work must dispatch through the shared live-claim path: {dispatch:?}");
    };
    assert_eq!(task_spec["platform"],platform);
    assert_eq!(task_spec["source"], "scheduled");
    assert_eq!(task_spec["capabilitiesRequested"][0], "content_detail");
    assert_eq!(task_spec["target"]["contentExternalId"], note);
    let detail_session = grant_detail_page_session_with_lane_deliveries(
        &database,
        &installation_ref.to_string(),
        &credential,
        task_id,
        Uuid::new_v4(),
        &execution_source_url,
    )
    .await
    .expect("the claimed exact publication must receive a detail page session");
    let linggan_evidence::DetailPageSessionGrant::Authorized {
        session_ref: first_session_ref,
        prepared_lanes,
        ..
    } = detail_session
    else {
        panic!("the browser must be authorized to prepare detail and media delivery");
    };
    assert_eq!(prepared_lanes.len(), 2);
    assert_eq!(prepared_lanes[0].task_id, task_id);
    let attempt_id = prepared_lanes[0].attempt_id;
    let attempt = parse_producer_attempt(
        &json!({
            "contractVersion":"linggan.producer.attempt.v1", "taskId":task_id,
            "attemptId":attempt_id, "producerInstanceId":installation_ref
        })
        .to_string(),
    )
    .unwrap();
    start_producer_attempt(&database, &attempt).await.unwrap();
    let package_ref = Uuid::new_v4();
    let submission = parse_producer_submission(
        &json!({
            "contractVersion":"linggan.producer.capture-package.v1", "taskId":task_id,
            "attemptId":attempt_id, "producerInstanceId":installation_ref,
            "submissionId":Uuid::new_v4(),
            "capturePackage":{
                "contractVersion":"linggan.producer.capture-package.v1", "packageRef":package_ref,
                "packageKind":"content_detail", "platform":platform,
                "observedAt":"2026-10-23T08:00:00Z", "capturedAt":"2026-10-23T08:00:01Z",
                "coverage":{"target":{"basis":"known_set","contentExternalId":note},"layers":[{
                    "capability":"content_detail","observed":1,"attempted":1,"acquired":1,
                    "verified":0,"failed":0,"notAttempted":0,"unknown":0,"stoppedReason":"fixture_complete"
                }]},
                "records":[{"kind":"content_detail","sourceObject":{"platform":platform,"type":"content","externalId":note},"payload":{
                    "title":"隔离运营回填标题", "bodyText":"隔离运营回填正文",
                    "type":"normal", "platformContentId":note,
                    "dataSource":if douyin { "douyin_note_detail_dom" } else { "xhs_detail_dom" },
                    "canonicalUrl":if douyin { format!("https://www.douyin.com/note/{note}") } else { format!("https://www.xiaohongshu.com/explore/{note}") },
                    "publishedAt":1792515784000_i64,
                    "publishedAtText":if douyin { Some("2026-10-21 11:36:37") } else { None },
                    "publishedAtSourceField":if douyin { "发布时间" } else { "publishTime" },
                    "publishedAtSourceKind":if douyin { "visible_text" } else { "platform_epoch" },
                    "publishedAtPrecision":if douyin { "unknown" } else { "millisecond" },
                    "publishedAtParserVersion":if douyin { None } else { Some("xhs-detail-time-v2") },
                    "authorId":if author_matches { author } else { "abcdef0123456789abcdef01" },
                    "authorName":"合成实际作者",
                    "likeCount":71, "collectCount":9, "commentCount":6
                }}]
            }
        })
        .to_string(),
    )
    .unwrap();
    let outcome = submit_producer_package(&database, &submission)
        .await
        .unwrap();
    let linggan_evidence::RuntimeSubmissionOutcome::Acknowledged {
        receipt_ref,
        execution_effect,
        ..
    } = outcome
    else {
        panic!("a first valid package must receive an acknowledgement");
    };
    assert_eq!(execution_effect, "COMPLETED_LIVE_STEP");
    let projection: Option<(Uuid, Uuid, Uuid, Uuid, i64, String)> = sqlx::query_as(
        "SELECT publication_ref,content_public_ref,package_ref,receipt_ref,publication_version,observed_at \
           FROM linggan_ops_publication_material_projection WHERE receipt_ref=$1",
    )
    .bind(receipt_ref)
    .fetch_optional(database.pool())
    .await
    .unwrap();
    assert_eq!(projection.is_some(), author_matches);
    if douyin {
        assert_eq!(execution_source_url, format!("https://www.douyin.com/video/{note}"));
    }
    if let Some(projection) = &projection {
        assert_eq!(projection.0, publication_ref);
        assert_eq!(projection.2, package_ref);
        assert_eq!(projection.3, receipt_ref);
        assert_eq!(projection.4, 1);
        assert_eq!(projection.5, "2026-10-23T08:00:00Z");
        let adopted: Vec<(String, String, Option<String>, Option<i64>)> = sqlx::query_as(
            "SELECT field_name,disposition,value_text,value_count \
               FROM linggan_ops_publication_field_adoption \
              WHERE projection_ref=(SELECT projection_ref FROM linggan_ops_publication_material_projection WHERE receipt_ref=$1) \
              ORDER BY field_name",
        )
        .bind(receipt_ref)
        .fetch_all(database.pool())
        .await
        .unwrap();
        assert_eq!(
            adopted,
            vec![
                (
                    "body".into(),
                    "adopted".into(),
                    Some("隔离运营回填正文".into()),
                    None
                ),
                ("collect_count".into(), "adopted".into(), None, Some(9)),
                ("comment_count".into(), "adopted".into(), None, Some(6)),
                ("like_count".into(), "adopted".into(), None, Some(71)),
                ("published_at".into(), (if douyin { "not_provided" } else { "conflict" }).into(), None, None),
                (
                    "title".into(),
                    "adopted".into(),
                    Some("隔离运营回填标题".into()),
                    None
                ),
            ],
            "the Receipt leaves a field-level provenance trail; missing evidence is not a zero",
        );
        let untouched: (Option<String>, Option<String>, Option<i64>, Option<i64>, Option<i64>, Option<f64>, Option<String>, Uuid, Uuid) = sqlx::query_as(
            "SELECT title,body,like_count,collect_count,comment_count,cover_click_rate,publisher_name,account_ref, \
                    native_publisher_member_ref \
               FROM linggan_ops_publication WHERE publication_ref=$1",
        )
        .bind(publication_ref)
        .fetch_one(database.pool())
        .await
        .unwrap();
        assert_eq!(
            untouched,
            (None, None, None, None, None, None, None, account_ref, owner)
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM linggan_material_domain_usage WHERE content_public_ref=$1",
            )
            .bind(projection.1)
            .fetch_one(database.pool())
            .await
            .unwrap(),
            0,
            "Ops projection adds an explicit own-use link without rewriting domain usage"
        );
    }
    let media_dispatch = linggan_evidence::decide_dispatch_after_receipt(
        &database, &installation_ref.to_string(), &credential, douyin.then_some(receipt_ref),
    )
        .await
        .unwrap();
    let DispatchDecision::Dispatch {
        task_id: media_task_id,
        task_spec: media_task_spec,
        ..
    } = media_dispatch
    else {
        panic!(
            "the exact Ops work must continue through its approved media slot task: {media_dispatch:?}"
        );
    };
    assert_eq!(media_task_spec["capabilitiesRequested"][0], "media_slots");
    assert_eq!(media_task_spec["target"]["contentExternalId"], note);
    assert_eq!(prepared_lanes[1].task_id, media_task_id);
    let media_attempt_id = prepared_lanes[1].attempt_id;
    let media_attempt = parse_producer_attempt(
        &json!({
            "contractVersion":"linggan.producer.attempt.v1", "taskId":media_task_id,
            "attemptId":media_attempt_id, "producerInstanceId":installation_ref
        })
        .to_string(),
    )
    .unwrap();
    start_producer_attempt(&database, &media_attempt)
        .await
        .unwrap();
    let media_package_ref = Uuid::new_v4();
    let observation_ref = Uuid::new_v4();
    let slot = |role: &str, ordinal: i32, id: Uuid, uri: &str| json!({
        "kind":"media_slot","slotKey":format!("{platform}:{note}:{role}:{ordinal}"),
        "observationRef":id,"slot":{"role":role,"ordinal":ordinal},
        "observation":{"externalUri":uri,"candidateUris":[uri],"observedAt":"2026-10-23T08:01:00Z"},
        "sourceObject":{"platform":platform,"type":"content","externalId":note}
    });
    let first = "https://media.example/ops-sync-cover.jpg";
    let mut slots = vec![slot("image", 1, observation_ref, first)];
    if pinned {
        slots.push(slot("cover", 1, Uuid::new_v4(), first));
        slots.push(slot("image", 2, Uuid::new_v4(), "https://media.example/second.jpg"));
    }
    let media_submission = parse_producer_submission(
        &json!({
            "contractVersion":"linggan.producer.capture-package.v1", "taskId":media_task_id,
            "attemptId":media_attempt_id, "producerInstanceId":installation_ref,
            "submissionId":Uuid::new_v4(),
            "capturePackage":{
                "contractVersion":"linggan.producer.capture-package.v1", "packageRef":media_package_ref,
                "packageKind":"media_slots", "platform":platform,
                "observedAt":"2026-10-23T08:01:00Z", "capturedAt":"2026-10-23T08:01:01Z",
                "coverage":{"target":{"basis":"known_set","contentExternalId":note},"layers":[{
                    "capability":"media_slots","observed":slots.len(),"attempted":slots.len(),"acquired":0,
                    "verified":0,"failed":0,"notAttempted":0,"unknown":0,
                    "stoppedReason":"media_acquisition_not_started"
                }]},
                "records":slots
            }
        })
        .to_string(),
    )
    .unwrap();
    let media_outcome = submit_producer_package(&database, &media_submission)
        .await
        .unwrap();
    let linggan_evidence::RuntimeSubmissionOutcome::Acknowledged {
        receipt_ref: media_receipt_ref,
        execution_effect: media_effect,
        ..
    } = media_outcome
    else {
        panic!("a valid media-slot package must receive an acknowledgement");
    };
    assert_eq!(media_effect, "COMPLETED_LIVE_STEP");
    if !author_matches {
        let (status, receipt) = get(
            app.clone(),
            &format!("/api/local/ops/publication-syncs/{accepted_request_ref}"),
            Some(&admin_cookie),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(receipt["items"][0]["execution"]["state"], "author_mismatch");
        assert!(receipt["items"][0]["execution"]["images"].is_null());
        assert_eq!(
            receipt["items"][0]["execution"]["observedAuthor"],
            "合成实际作者"
        );
        assert_eq!(sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_ops_publication_media_projection WHERE receipt_ref=$1",
        ).bind(media_receipt_ref).fetch_one(database.pool()).await.unwrap(), 0);
        let row = read_ops_publications(
            &database,
            OpsBusiness::Domain(domain),
            OpsPublicationFilter {
                publication_ref: Some(publication_ref),
                page: 1,
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .items
        .remove(0);
        assert_eq!(row.sync.state, "author_mismatch");
        assert_eq!(row.sync.observed_author.as_deref(), Some("合成实际作者"));
        assert!(row.title.is_none() && row.likes.is_none() && !row.cover.available);
        assert_eq!(row.media.state, "author_mismatch");
        assert_eq!(row.media.available, 0);
        return;
    }
    let projection = projection.unwrap();
    let media_projection: (Uuid, Uuid, Uuid, String) = sqlx::query_as(
        "SELECT publication_ref,package_ref,observation_ref,slot_key \
           FROM linggan_ops_publication_media_projection \
          WHERE receipt_ref=$1 AND record_ordinal=0",
    )
    .bind(media_receipt_ref)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(
        media_projection,
        (
            publication_ref,
            media_package_ref,
            observation_ref,
            format!("{platform}:{note}:image:1")
        )
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_media_acquisition_work WHERE observation_ref=$1"
        )
        .bind(observation_ref)
        .fetch_one(database.pool())
        .await
        .unwrap(),
        1,
        "an observed Ops slot is handed to the shared byte-acquisition lifecycle, not a parallel downloader"
    );
    let (status, waiting) = get(
        app.clone(),
        &format!("/api/local/ops/publication-syncs/{accepted_request_ref}"),
        Some(&admin_cookie),
    ).await;
    assert_eq!(status, StatusCode::OK);
    let images = &waiting["items"][0]["execution"]["images"];
    assert_eq!(images["observed"], 1);
    assert_eq!(images["available"], 0);
    assert_eq!(images["pending"], 1);
    let jobs = if pinned { 2 } else { 1 };
    assert_eq!(waiting["items"][0]["execution"]["noteImages"]["total"], jobs);
    assert_eq!(waiting["items"][0]["execution"]["noteImages"]["pending"], jobs);
    if let Some((other_id, other_credential)) = other_installation {
        let scheduled: Vec<(String, i32, bool)> = sqlx::query_as(
            "SELECT s.role,s.ordinal,j.work_ref IS NOT NULL
             FROM linggan_media_observation o JOIN linggan_media_slot s USING(slot_key)
             LEFT JOIN linggan_media_acquisition_work j USING(observation_ref)
             WHERE o.package_ref=$1 ORDER BY s.role,s.ordinal",
        ).bind(media_package_ref).fetch_all(database.pool()).await.unwrap();
        assert_eq!(scheduled, [
            ("cover".into(), 1, false), ("image".into(), 1, true), ("image".into(), 2, true)
        ]);
        let other_media = linggan_evidence::claim_media_acquisition(
            &database, &other_id.to_string(), &other_credential,
        ).await.unwrap();
        assert!(matches!(other_media, linggan_evidence::MediaAcquisitionDecision::NothingWaiting { .. }));
    }
    assert_first_preview_dispatch(&database, installation_ref, &credential, observation_ref).await;
    if douyin {
        assert_eq!(waiting["items"][0]["publication"]["platform"], "douyin");
        assert_eq!(waiting["items"][0]["needsReview"], true);
        let (_, page) = get(app.clone(), &format!("/api/local/ops/publications?domain={domain}&publication_ref={publication_ref}"), Some(&admin_cookie)).await;
        assert_eq!(page["items"][0]["sync"]["publicationTimeText"], "2026-10-21 11:36:37", "{page}");
        assert!(page["items"][0]["sync"]["platformAt"].is_null());
        // A later terminal read has no new projection. The prior preview must not
        // hide the page failure or count as a new receipt.
        let states: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "WITH collection_work_order AS (
                 SELECT $1::uuid AS work_order_ref,'completed' AS queue_state
             ), collection_work_order_lease_task AS (
                 SELECT lease_ref,task_id,'unavailable' AS execution_state,sequence_no
                 FROM collection_work_order_lease_task WHERE task_id=$2
             ), collection_work_order_lease_task_dispatch_failure AS (
                 SELECT $2::uuid AS task_id,'page_unavailable' AS failure_code,
                        'unavailable' AS failure_disposition
             ), linggan_runtime_attempt AS (
                 SELECT * FROM linggan_runtime_attempt WHERE false
             ) SELECT {OPS_SYNC_STATE}
               FROM linggan_ops_publication_sync_item item
               {OPS_SYNC_DETAIL_JOINS}
               WHERE item.request_ref=$3"
        )))
        .bind(work_order_ref).bind(task_id).bind(accepted_request_ref)
        .fetch_all(database.pool()).await.unwrap();
        assert_eq!(states, ["detail_page_unavailable"]);
        let (status, next) = post(
            app.clone(), "/api/local/ops/publication-syncs", Some(&admin_cookie),
            json!({"idempotencyKey":Uuid::new_v4(),"publicationRefs":[publication_ref]}),
        ).await;
        assert_eq!(status, StatusCode::CREATED, "{next}");
        assert_eq!(next["items"][0]["decision"], "accepted", "{next}");
        let routes: Vec<String> = sqlx::query_scalar(
            "SELECT loc.locator_url FROM collection_work_order_ops_publication_target target
             JOIN linggan_ops_publication_execution_locator loc USING(locator_ref)
             WHERE target.publication_ref=$1 ORDER BY target.created_at",
        )
        .bind(publication_ref).fetch_all(database.pool()).await.unwrap();
        assert_eq!(routes, [format!("https://www.douyin.com/video/{note}"),
                            format!("https://www.douyin.com/note/{note}")]);
        return;
    }
    // Model a later media-only lease without mutating the real append-only lease history.
    // Also exercise ended work against an older attempt with a receipt but no matching projection.
    let progress: Vec<(String, Uuid)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH collection_work_order_lease AS (
           SELECT $1::uuid AS work_order_ref, lease_ref, 1 AS issued_at
           FROM collection_work_order_lease_task WHERE task_id=$2
           UNION ALL SELECT $1, $4::uuid, 2
         ), collection_work_order_lease_task AS (
           SELECT lease_ref,task_id,execution_state,sequence_no FROM collection_work_order_lease_task WHERE task_id=$2
           UNION ALL SELECT $4,$3::uuid,'completed',1
         ), collection_work_order AS (
           SELECT $1 AS work_order_ref, unnest(ARRAY['completed','cancelled']) AS queue_state
         )
         SELECT {OPS_SYNC_STATE},task.task_id
         FROM (SELECT publication_ref,work_order_ref,decision,platform,expected_author_id,
                      expected_content_id,publication_version+offsets.delta AS publication_version,offsets.delta
               FROM linggan_ops_publication_sync_item CROSS JOIN (VALUES (0),(1)) offsets(delta)
               WHERE request_ref=$5) item
         {OPS_SYNC_DETAIL_JOINS}
         ORDER BY item.delta,work.queue_state"
    )))
    .bind(work_order_ref).bind(task_id).bind(media_task_id)
    .bind(Uuid::new_v4()).bind(accepted_request_ref)
    .fetch_all(database.pool()).await.unwrap();
    assert_eq!(progress, ["material_projected", "material_projected", "stopped", "no_qualified_result"]
        .map(|state| (state.to_owned(), task_id)));
    let image_bytes = super::evidence_fixture::png_bytes(12, 16, [232, 238, 247]);
    let blob_hash = hex::encode(Sha256::digest(&image_bytes));
    let storage_key = format!("blobs/ops-sync-{observation_ref}.png");
    let media_root = std::env::var_os("LINGGAN_LOCAL_MEDIA_ROOT").expect("isolated media root");
    let preview_file = std::path::PathBuf::from(media_root).join(&storage_key);
    std::fs::create_dir_all(preview_file.parent().unwrap()).unwrap();
    std::fs::write(&preview_file, &image_bytes).unwrap();
    admit_media_blob(
        &database,
        observation_ref,
        &blob_hash,
        "image/png",
        image_bytes.len().try_into().unwrap(),
        &storage_key,
    )
    .await
    .unwrap();
    let dry_run = linggan_evidence::replay_exact_ops_publication_projections(
        &database,
        accepted_request_ref,
        false,
    )
    .await
    .unwrap();
    assert_eq!(
        (dry_run.eligible_receipts, dry_run.replayed_receipts),
        (2, 0),
        "a projection replay dry-run never writes"
    );
    let replay = linggan_evidence::replay_exact_ops_publication_projections(
        &database,
        accepted_request_ref,
        true,
    )
    .await
    .unwrap();
    assert_eq!(
        (replay.eligible_receipts, replay.replayed_receipts),
        (2, 2),
        "projection-only replay consumes the prior detail and media Receipts without another task"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_ops_publication_material_projection WHERE receipt_ref=$1"
        )
        .bind(receipt_ref)
        .fetch_one(database.pool())
        .await
        .unwrap(),
        1,
        "replay remains idempotent for the detail projection"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_ops_publication_media_projection WHERE receipt_ref=$1"
        )
        .bind(media_receipt_ref)
        .fetch_one(database.pool())
        .await
        .unwrap(),
        1,
        "replay remains idempotent for the media projection"
    );
    let (status, receipt) = get(
        app.clone(),
        &format!("/api/local/ops/publication-syncs/{accepted_request_ref}"),
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        receipt["items"][0]["execution"]["state"],
        "material_projected"
    );
    assert_eq!(receipt["items"][0]["execution"]["images"]["available"], 1);
    assert_eq!(receipt["items"][0]["execution"]["images"]["pending"], 0);
    assert_eq!(
        receipt["items"][0]["execution"]["taskId"],
        task_id.to_string()
    );
    assert_eq!(
        receipt["items"][0]["execution"]["attemptId"],
        attempt_id.to_string()
    );
    assert_eq!(
        receipt["items"][0]["execution"]["packageRef"],
        package_ref.to_string()
    );
    assert_eq!(
        receipt["items"][0]["execution"]["receiptRef"],
        receipt_ref.to_string()
    );
    assert_eq!(
        receipt["items"][0]["execution"]["materialRef"],
        projection.1.to_string()
    );
    let persisted = read_ops_publications(
        &database,
        OpsBusiness::Domain(domain),
        OpsPublicationFilter {
            page: 1,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let row = persisted
        .items
        .iter()
        .find(|item| item.r#ref == publication_ref)
        .expect("the Operations list keeps the registered publication");
    assert_eq!(row.sync.request_ref, Some(accepted_request_ref));
    assert_eq!(row.sync.decision.as_deref(), Some("accepted"));
    assert_eq!(row.sync.state, "material_projected");
    assert_eq!(row.sync.decision_code.as_deref(), Some("within_authorization"));
    assert!(row.sync.submitted_at.is_some());
    assert!(row.sync.last_projected_at.is_some());
    assert_eq!(row.title.as_deref(), Some("隔离运营回填标题"));
    assert_eq!(row.body.as_deref(), Some("隔离运营回填正文"));
    assert_eq!(
        (row.likes, row.collects, row.comments),
        (Some(71), Some(9), Some(6))
    );
    assert_eq!(
        (
            row.field_adoption.title,
            row.field_adoption.body,
            row.field_adoption.likes,
            row.field_adoption.collects,
            row.field_adoption.comments,
        ),
        ("adopted", "adopted", "adopted", "adopted", "adopted"),
        "a qualified Receipt exposes its field-adoption decisions independently from the values"
    );
    assert_eq!(row.media.state, "available");
    assert!(row.cover.available, "a verified body image should be usable as a preview");
    assert_eq!(row.cover.source.as_deref(), Some("collected_image"));
    let preview_route = format!("/ops/covers/{publication_ref}");
    let preview_request = Request::builder()
        .uri(preview_route.as_str())
        .header(header::HOST, "127.0.0.1:3000")
        .header(header::COOKIE, admin_cookie.as_str())
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(preview_request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    assert_eq!(to_bytes(response.into_body(), 65_536).await.unwrap().as_ref(), &image_bytes);
    assert_eq!(get(app.clone(), &preview_route, None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        (row.media.observed, row.media.available, row.media.failed),
        (1, 1, 0)
    );

    // The formal ledger can receive a later resubmission after one completed work order.
    // Leave the second order untouched so its visible state stays queued.
    let read_current = || async {
        read_ops_publications(&database, OpsBusiness::Domain(domain), publication_filter.clone())
            .await
            .unwrap()
            .items
            .remove(0)
    };
    // 17:03 UTC is the next day in Shanghai. A date-only correction must clear
    // the conflict on all surfaces without changing the original observation.
    assert_eq!(row.field_adoption.published_at, "conflict");
    assert_eq!(receipt["items"][0]["needsReview"], true);
    let (status, edit) = post(
        app.clone(), &format!("/api/local/ops/native/publications/{publication_ref}/operator-changes"),
        Some(&admin_cookie), json!({"requestId": Uuid::new_v4(), "expectedVersion": 1, "action": "edit",
            "changes": {"publishedOn":"2026-10-21"}}),
    ).await;
    assert_eq!(status, StatusCode::OK, "{edit}");
    assert_eq!(read_current().await.field_adoption.published_at, "adopted");
    let (_, updated) = get(app.clone(), &format!("/api/local/ops/publication-syncs/{accepted_request_ref}"),
        Some(&admin_cookie)).await;
    assert_eq!(updated["items"][0]["needsReview"], false);
    let page = read_ops_overview(&database, OpsBusiness::Domain(domain), &OpsOverviewQuery {
        slice: OverviewSlice::Month, today: Some("2026-10-23".into()),
    }).await.unwrap();
    assert_eq!(page.native_facts.date_conflicts, 0);
    assert_eq!(page.native_facts.published, 1);
    let (status, next) = post(
        app.clone(),
        "/api/local/ops/publication-syncs",
        Some(&admin_cookie),
        json!({"idempotencyKey": Uuid::new_v4(), "publicationRefs": [publication_ref]}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{next}");
    assert_eq!(next["items"][0]["execution"]["state"], "queued", "{next}");
    assert!(next["items"][0]["execution"]["images"].is_null());
    let waiting = read_current().await;
    assert_eq!(waiting.sync.request_ref, Some(uuid(&next["requestRef"])));
    assert_eq!(waiting.sync.state, "queued");
    assert_eq!(waiting.sync.last_projected_at, row.sync.last_projected_at);
    assert!(waiting.cover.available);

    assert_eq!((waiting.media.state, waiting.media.available), ("not_requested", 0));
    assert!(waiting.cover.previous);
    assert_eq!(receipt["items"][0]["publication"]["title"], "隔离运营回填标题");
    assert_eq!(receipt["items"][0]["publication"]["accountName"], "同步小红书账号");
    // A browser rejected this exact locator. The next queued Ops order must stop
    // its own lanes and record the frozen locator identity instead of aborting dispatch.
    sqlx::query(
        "UPDATE collection_detail_page_session
         SET state='stopped',stop_reason='detail_page_url_invalid',finished_at=scope_001_now()
         WHERE session_ref=$1",
    )
    .bind(first_session_ref)
    .execute(database.pool())
    .await
    .unwrap();
    let dispatch = decide_dispatch(&database, &installation_ref.to_string(), &credential)
        .await
        .expect("a rejected Ops locator must not abort the next station poll");
    assert!(!dispatch.permits_execution());
    let stopped: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT capability, input_source_kind, state
         FROM collection_execution_input_eligibility
         WHERE object_kind='ops_publication' AND object_ref=$1 ORDER BY capability",
    )
    .bind(publication_ref)
    .fetch_all(database.pool())
    .await
    .unwrap();
    assert_eq!(
        stopped,
        ["comments", "content_detail", "media_slots", "replies"].map(|capability| (
            capability.to_owned(),
            "ops_execution_locator".to_owned(),
            "input_blocked".to_owned(),
        )),
    );

    let halted = read_current().await;
    let (_, stale) = post(
        app.clone(), "/api/local/ops/publication-syncs", Some(&admin_cookie),
        json!({"idempotencyKey": Uuid::new_v4(), "publicationRefs": [publication_ref]}),
    ).await;
    assert_eq!(halted.sync.state, "stopped");
    assert_eq!(halted.sync.issue.as_deref(), Some("ops_sync_link_rejected"));
    assert_eq!(halted.media.state, "not_requested");
    assert_eq!(stale["items"][0]["code"], "ops_sync_link_rejected");
    assert_eq!(stale["items"][0]["decision"], "blocked");
    assert!(stale["items"][0]["workOrderRef"].is_null());
    let (_, stale_picker) = get(
        app.clone(), &format!("/api/local/ops/publications?domain={domain}&sync_candidates=true"),
        Some(&admin_cookie)
    ).await;
    assert_eq!(stale_picker["items"][0]["issue"], "ops_sync_link_rejected");
    let (status, corrected) = post(
        app.clone(),
        &format!("/api/local/ops/native/publications/{publication_ref}/operator-changes"),
        Some(&admin_cookie),
        json!({
            "requestId": Uuid::new_v4(), "expectedVersion": 2, "action": "edit",
            "changes": {"publicationUrl": "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f60718293b?xsec_token=fixture"},
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{corrected}");
    let revised = read_current().await;
    assert_eq!(revised.sync.state, "not_requested");
    assert!(revised.sync.issue.is_none());
    assert!(revised.sync.last_projected_at.is_none());
    assert!(!revised.cover.available);
    std::fs::remove_file(preview_file).unwrap();
}

async fn assert_first_preview_dispatch(
    database: &Database,
    installation: Uuid,
    credential: &str,
    preview: Uuid,
) {
    use linggan_evidence::{MediaAcquisitionDecision::Acquired, claim_media_acquisition};

    let ordinary = super::material_projection_media_fixture::seed_media(database).await;
    let older = sqlx::query(
        "UPDATE linggan_media_acquisition_work SET next_attempt_at=scope_001_now()-interval '1 hour'
         WHERE observation_ref=$1",
    )
    .bind(ordinary)
    .execute(database.pool())
    .await
    .unwrap();
    assert_eq!(older.rows_affected(), 1);

    let key = installation.to_string();
    let claim = || claim_media_acquisition(database, &key, credential);
    let Acquired { work_ref, observation_ref, claim_generation, .. } = claim().await.unwrap() else {
        panic!("missing first preview lease");
    };
    assert_eq!(observation_ref, preview);
    assert!(matches!(claim().await.unwrap(), Acquired {
        work_ref: replay, claim_generation: generation, ..
    } if replay == work_ref && generation == claim_generation));

    // A preview in backoff must leave the station free for ordinary work.
    let failure = linggan_evidence::record_media_acquisition_failure(
        database, work_ref, preview, &key, credential, claim_generation, "network_error",
    )
    .await
    .unwrap();
    assert_eq!(failure.state, "retry_wait");
    assert!(matches!(claim().await.unwrap(), Acquired { observation_ref, .. }
        if observation_ref == ordinary));
}

fn publication_body(request_id: Uuid, account_ref: Uuid) -> Value {
    json!({
        "requestId": request_id,
        "accountRef": account_ref,
        "publicationUrl": "https://example.test/xhs/post/date-only",
        "publishedOn": "2026-10-20",
        "title": "只知道日期的发布"
    })
}

async fn member(pool: &sqlx::PgPool, email: &str, display_name: &str, role: &str) -> Uuid {
    let member_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_member \
         (member_ref,email_normalized,display_name,role,state,password_hash,activated_at) \
         VALUES($1,$2,$3,$4,'active','synthetic-only',scope_001_now())",
    )
    .bind(member_ref)
    .bind(email)
    .bind(display_name)
    .bind(role)
    .execute(pool)
    .await
    .unwrap();
    member_ref
}

async fn session(pool: &sqlx::PgPool, member_ref: Uuid) -> String {
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    sqlx::query(
        "INSERT INTO linggan_ops_session (session_ref,member_ref,token_sha256,expires_at) \
         VALUES($1,$2,$3,scope_001_now()+interval '1 hour')",
    )
    .bind(Uuid::new_v4())
    .bind(member_ref)
    .bind(digest.as_slice())
    .execute(pool)
    .await
    .unwrap();
    format!("linggan_ops_session={token}")
}

async fn post(app: Router, path: &str, cookie: Option<&str>, body: Value) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::HOST, "127.0.0.1:3000")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    if let Some(cookie) = cookie {
        request
            .headers_mut()
            .insert(header::COOKIE, cookie.parse().unwrap());
    }
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 65_536).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn get(app: Router, path: &str, cookie: Option<&str>) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("GET")
        .uri(path)
        .header(header::HOST, "127.0.0.1:3000")
        .body(Body::empty())
        .unwrap();
    if let Some(cookie) = cookie {
        request
            .headers_mut()
            .insert(header::COOKIE, cookie.parse().unwrap());
    }
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 65_536).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn hostile_post(app: Router, path: &str, body: Value) -> StatusCode {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::HOST, "attacker.test")
        .header(header::ORIGIN, "https://attacker.test")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    app.oneshot(request).await.unwrap().status()
}

fn uuid(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().unwrap()).unwrap()
}

#[tokio::test]
#[ignore = "isolated PostgreSQL; scripts/test-web-app-postgres.sh"]
async fn operations_rollout_preserves_history_and_enforces_current_writes() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("ops_rollout_{}", Uuid::new_v4().simple());
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url, &schema, full_schema_fixture::FULL_MIGRATIONS,
    ).await.unwrap();
    let operator = member(db.pool(), "rollout-self@example.test", "运营甲", "operator").await;
    let assistant = member(db.pool(), "rollout-helper@example.test", "合成助理", "operator").await;
    let admin = member(db.pool(), "rollout-admin@example.test", "合成管理员", "admin").await;
    let former = member(db.pool(), "rollout-former@example.test", "合成离职人员", "operator").await;
    let testing = member(db.pool(), "rollout-test@example.test", "合成验收写手", "operator").await;
    sqlx::query("UPDATE linggan_ops_member SET state='disabled', disabled_at=scope_001_now() WHERE member_ref=$1")
        .bind(former).execute(db.pool()).await.unwrap();
    sqlx::query("UPDATE linggan_ops_member SET ops_test_member=true WHERE member_ref=$1")
        .bind(testing).execute(db.pool()).await.unwrap();
    let mut export = ops_export::first_export();
    export.accounts[0]["profileUrl"] = json!("https://xhslink.cn/a/SYNTHETIC_PROFILE");
    for (record, name) in [
        ("rollout-former", "合成离职人员"),
        ("rollout-test", "合成验收写手"),
    ] {
        let mut publication = ops_export::publication(
            record, Some(("acc-1", "SYNTHETIC 账号甲")), "xhs",
            &format!("https://xhslink.com/a/{record}"), "2026-09-10T02:00:00.000Z", None,
        );
        publication["publisherName"] = json!(name);
        export.publications.push(publication);
        let mut daily = ops_export::daily(record, name, "2026-09-10", 0, 0, 0);
        daily["operatorName"] = json!(name);
        export.daily.push(daily);
    }
    let request = export.request("2026-10-12T22:43:00+08:00");
    let preview = preview_ops_import(&db, &request).await.unwrap();
    apply_ops_import(&db, &request, &preview.preview_hash).await.unwrap();

    let admin_cookie = session(db.pool(), admin).await;
    let operator_cookie = session(db.pool(), operator).await;
    let assistant_cookie = session(db.pool(), assistant).await;
    let app = app_with_database(db.clone());
    let account: Uuid = sqlx::query_scalar("SELECT account_ref FROM linggan_ops_account WHERE source_record_id='acc-1'")
        .fetch_one(db.pool()).await.unwrap();
    let transfer = format!("/api/local/ops/native/accounts/{account}/responsibility");
    let (status, body) = post(app.clone(), &transfer, Some(&admin_cookie), json!({
        "requestId":Uuid::new_v4(), "expectedVersion":1, "nextMemberRef":operator, "reason":"验收分配"
    })).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let device = format!("/api/local/ops/native/accounts/{account}/device-code");
    let update = json!({"requestId":Uuid::new_v4(),"expectedVersion":1,"deviceCode":"NEW-02"});
    let (status, body) = post(app.clone(), &device, Some(&assistant_cookie), json!({
        "requestId":Uuid::new_v4(),"expectedVersion":1,"deviceCode":"WRONG"
    })).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _) = post(app.clone(), &device, Some(&operator_cookie), json!({
        "requestId":Uuid::new_v4(),"expectedVersion":1
    })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "an omitted field must not clear the device code");
    let (status, body) = post(app.clone(), &device, Some(&operator_cookie), update.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["receipt"]["resultingVersion"], 2);
    let (_, replayed) = post(app.clone(), &device, Some(&operator_cookie), update).await;
    assert_eq!(replayed["receipt"]["replayed"], true);
    let (status, stale) = post(app.clone(), &device, Some(&operator_cookie), json!({
        "requestId":Uuid::new_v4(),"expectedVersion":1,"deviceCode":"STALE"
    })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{stale}");
    let (_, exported) = get(app.clone(), "/api/local/ops/export?kind=accounts&format=json", Some(&operator_cookie)).await;
    assert_eq!(exported["items"][0]["deviceCode"], "NEW-02");
    assert_eq!(exported["items"][0]["currentResponsibleName"], "运营甲");
    assert!(exported["items"][0].get("operator").is_none());
    let (status, body) = post(app.clone(), &device, Some(&operator_cookie), json!({
        "requestId":Uuid::new_v4(),"expectedVersion":2,"deviceCode":null
    })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, accounts) = get(app.clone(), "/api/local/ops/accounts", Some(&operator_cookie)).await;
    assert!(accounts["items"][0]["deviceCode"].is_null());
    assert_eq!(accounts["items"][0]["deviceCodeVersion"], 3);
    let original: String = sqlx::query_scalar("SELECT device_code FROM linggan_ops_account WHERE account_ref=$1")
        .bind(account).fetch_one(db.pool()).await.unwrap();
    assert_eq!(original, "SYN-01");

    let profile = "https://www.xiaohongshu.com/user/profile/0123456789abcdef01234567";
    let profile_update = json!({
        "requestId": Uuid::new_v4(), "expectedVersion": 3, "deviceCode": null,
        "profileUrl": format!("{profile}?share_source=SYNTHETIC")
    });
    let (status, _) = post(app.clone(), &device, Some(&assistant_cookie), profile_update.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let mut command = profile_update;
    command["requestId"] = json!(Uuid::new_v4());
    let (status, body) = post(app.clone(), &device, Some(&operator_cookie), command).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["receipt"]["resultingVersion"], 4);
    let (status, body) = post(app.clone(), &device, Some(&operator_cookie), json!({
        "requestId": Uuid::new_v4(), "expectedVersion": 4, "deviceCode": "SYN-03"
    })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, accounts) = get(app.clone(), "/api/local/ops/accounts", Some(&operator_cookie)).await;
    assert_eq!(accounts["items"][0]["profileUrl"], profile);
    assert_eq!(accounts["items"][0]["syncIdentity"], "identified");
    assert_eq!(accounts["items"][0]["deviceCode"], "SYN-03");
    assert_eq!(sqlx::query_scalar::<_, String>("SELECT profile_url FROM linggan_ops_account WHERE account_ref=$1")
        .bind(account).fetch_one(db.pool()).await.unwrap(), "https://xhslink.cn/a/SYNTHETIC_PROFILE");
    let (status, publication) = post(app.clone(), "/api/local/ops/native/publications", Some(&operator_cookie), json!({
        "requestId": Uuid::new_v4(), "accountRef": account, "publishedOn": "2026-12-08",
        "publicationUrl": "https://www.xiaohongshu.com/explore/abcdefabcdefabcdefabcdef?xsec_token=SYNTHETIC",
    })).await;
    assert_eq!(status, StatusCode::CREATED, "{publication}");
    let publication_ref = uuid(&publication["receipt"]["recordRef"]);
    let (status, receipt) = post(app.clone(), "/api/local/ops/publication-syncs", Some(&operator_cookie), json!({
        "idempotencyKey": Uuid::new_v4(), "publicationRefs": [publication_ref],
    })).await;
    assert_eq!(status, StatusCode::CREATED, "{receipt}");
    assert_eq!(receipt["items"][0]["code"], "authorization_missing");
    assert_eq!(sqlx::query_scalar::<_, String>(
        "SELECT expected_author_id FROM linggan_ops_publication_execution_locator WHERE publication_ref=$1",
    ).bind(publication_ref).fetch_one(db.pool()).await.unwrap(), "0123456789abcdef01234567");

    let operating_status = format!("/api/local/ops/native/accounts/{account}/operating-status");
    let previous_status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM linggan_ops_account WHERE account_ref=$1",
    )
    .bind(account)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let new_status = if previous_status.as_deref() == Some("paused") { "active" } else { "paused" };
    let (status, _) = post(app.clone(), &operating_status, Some(&assistant_cookie), json!({
        "requestId": Uuid::new_v4(), "expectedVersion": 1, "status": new_status,
    })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = post(app.clone(), &operating_status, Some(&operator_cookie), json!({
        "requestId": Uuid::new_v4(), "expectedVersion": 1, "status": "archived",
    })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let change = json!({"requestId": Uuid::new_v4(), "expectedVersion": 1, "status": new_status});
    let (status, accepted) = post(app.clone(), &operating_status, Some(&operator_cookie), change.clone()).await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    assert_eq!(accepted["receipt"]["resultingVersion"], 2);
    let (_, replayed) = post(app.clone(), &operating_status, Some(&operator_cookie), change).await;
    assert_eq!(replayed["receipt"]["replayed"], true);
    let (status, _) = post(app.clone(), &operating_status, Some(&operator_cookie), json!({
        "requestId": Uuid::new_v4(), "expectedVersion": 1, "status": new_status,
    })).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, accounts) = get(app.clone(), "/api/local/ops/accounts", Some(&operator_cookie)).await;
    assert_eq!(accounts["items"][0]["status"], new_status);
    assert_eq!(accounts["items"][0]["statusVersion"], 2);
    assert_eq!(accounts["items"][0]["deviceCodeVersion"], 5);
    assert_eq!(accounts["active"], i64::from(new_status == "active"));
    let (_, exported) = get(app.clone(), "/api/local/ops/export?kind=accounts&format=json", Some(&operator_cookie)).await;
    assert_eq!(exported["items"][0]["status"], new_status);
    let (original_status, history_count): (Option<String>, i64) = sqlx::query_as(
        "SELECT status, (SELECT count(*) FROM linggan_ops_imported_account_status_change WHERE account_ref=$1) \
         FROM linggan_ops_account WHERE account_ref=$1",
    )
    .bind(account)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!((original_status, history_count), (previous_status, 1));

    let daily = "/api/local/ops/native/daily-reports";
    let (status, body) = post(app.clone(), daily, Some(&assistant_cookie), json!({
        "requestId":Uuid::new_v4(),"businessDate":"2026-12-07","linksOpenedCount":6
    })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let report = uuid(&body["receipt"]["recordRef"]);
    sqlx::query("UPDATE linggan_ops_member SET push_cards_only=true WHERE member_ref=$1")
        .bind(assistant).execute(db.pool()).await.unwrap();
    let (_, identity) = get(app.clone(), "/api/local/auth/session", Some(&assistant_cookie)).await;
    assert_eq!(identity["member"]["pushCardsOnly"], true);
    let (status, _) = post(app.clone(), daily, Some(&assistant_cookie), json!({
        "requestId":Uuid::new_v4(),"businessDate":"2026-12-08","returnCardsCount":1
    })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "a stale form must not submit the previous metric");
    for (cookie, update) in [
        (&operator_cookie, json!({"pushCardsCount":1})),
        (&assistant_cookie, json!({"followersGained":0, "pushCardsCount":1})),
        (&assistant_cookie, json!({})),
    ] {
        let mut payload = json!({"requestId":Uuid::new_v4(),"businessDate":"2026-12-08"});
        payload.as_object_mut().unwrap().extend(update.as_object().unwrap().clone());
        let (status, body) = post(app.clone(), daily, Some(cookie), payload).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["receipt"]["code"],"ops_native_daily_metrics_not_applicable");
    }
    let (_, reports) = get(app.clone(), "/api/local/ops/daily", Some(&assistant_cookie)).await;
    assert_eq!(reports["items"][0]["execution"], "push_cards_pending");
    let (status, body) = post(app.clone(), daily, Some(&assistant_cookie), json!({
        "requestId":Uuid::new_v4(),"businessDate":"2026-12-07","dailyRef":report,
        "expectedVersion":1,"pushCardsCount":0
    })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, exported) = get(app.clone(), "/api/local/ops/export?kind=daily&format=json", Some(&assistant_cookie)).await;
    let row = &exported["items"][0];
    assert_eq!(row["pushCardsCount"], 0);
    assert_eq!(row["execution"], "done");
    assert_eq!(row["linksOpened"], 6);
    assert!(row["followersGained"].is_null());
    let audited: (Option<i32>, Option<i32>) = sqlx::query_as(
        "SELECT links_opened_count,push_cards_count FROM linggan_ops_daily_report_revision WHERE daily_ref=$1 AND resulting_version=2",
    ).bind(report).fetch_one(db.pool()).await.unwrap();
    assert_eq!(audited, (Some(6), Some(0)));
    let week = read_ops_overview(&db, OpsBusiness::All, &OpsOverviewQuery {
        slice: OverviewSlice::Week, today: Some("2026-12-08".into()),
    }).await.unwrap();
    assert_eq!(week.kpi.current.links_opened, None, "previous fields on a push-card report are audit values");
    let (status, body) = post(app.clone(), daily, Some(&assistant_cookie), json!({
        "requestId":Uuid::new_v4(),"businessDate":"2026-12-08","pushCardsCount":3
    })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, reports) = get(app.clone(), "/api/local/ops/daily", Some(&assistant_cookie)).await;
    assert_eq!(reports["items"][0]["pushCardsCount"], 3);
    assert_eq!(reports["items"][0]["execution"], "done");
    assert!(reports["items"][0]["linksOpened"].is_null());


    for path in ["/api/local/ops/publications", "/api/local/ops/daily"] {
        let (status, result) = get(app.clone(), path, Some(&admin_cookie)).await;
        assert_eq!(status, StatusCode::OK, "{result}");
        for name in ["合成离职人员", "合成验收写手"] {
            assert!(!result["operators"].as_array().unwrap().iter().any(|value| value==name));
            assert!(result["items"].as_array().unwrap().iter().any(|item|
                item["publisher"]==name || item["operator"]==name));
        }
    }
    let (_, members) = get(app, "/api/local/ops/members", Some(&admin_cookie)).await;
    assert!(!members.as_array().unwrap().iter().any(|item| item["displayName"]=="合成验收写手"));
}
