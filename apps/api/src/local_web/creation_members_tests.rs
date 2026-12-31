use super::{app_with_database, full_schema_fixture, ops_auth_tests};
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::Response,
};
use linggan_intelligence::content_workbench::{self as workbench, WorkDocument};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

async fn credentials(db: &Database, name: &str, role: &str) -> (Uuid, String) {
    let member =
        ops_auth_tests::active_member(db.pool(), &format!("{name}@example.test"), role).await;
    let cookie = ops_auth_tests::stored_session(
        db.pool(),
        member,
        &Uuid::new_v4().to_string(),
        "0 seconds",
        "1 hour",
    )
    .await;
    (member, cookie)
}

pub(super) async fn admin_app(db: Database) -> Router {
    let (_, cookie) = credentials(&db, "legacy-creation-http-admin", "admin").await;
    let cookie = HeaderValue::from_str(&cookie).unwrap();
    app_with_database(db).layer(middleware::from_fn(
        move |mut request: Request, next: Next| {
            let cookie = cookie.clone();
            async move {
                request
                    .headers_mut()
                    .entry(header::COOKIE)
                    .or_insert(cookie);
                next.run(request).await
            }
        },
    ))
}

async fn request(
    app: &Router,
    method: Method,
    path: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:4185");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    if body.is_some() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    let response: Response = app
        .clone()
        .oneshot(
            request
                .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

#[tokio::test]
#[ignore = "isolated PostgreSQL; synthetic members, accounts and drafts"]
async fn creation_members_share_reads_and_keep_writes_and_assets_scoped() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &format!("writer_member_{}", Uuid::new_v4().simple()),
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let domain: Uuid = sqlx::query_scalar("SELECT domain_ref FROM observation_domain WHERE status='active' ORDER BY domain_ref LIMIT 1")
        .fetch_one(db.pool()).await.unwrap();
    let (admin, admin_cookie) = credentials(&db, "admin-creation", "admin").await;
    let (writer, writer_cookie) = credentials(&db, "writer-creation", "operator").await;
    let (_, other_cookie) = credentials(&db, "other-creation", "operator").await;
    let (lead, lead_cookie) = credentials(&db, "lead-creation", "lead").await;
    let (_, other_lead_cookie) = credentials(&db, "other-lead-creation", "lead").await;
    let group = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_group(group_ref,display_name,state) VALUES($1,'合成组','active')",
    )
    .bind(group)
    .execute(db.pool())
    .await
    .unwrap();
    for member in [writer, lead] {
        sqlx::query("INSERT INTO linggan_ops_group_membership_event(event_ref,group_ref,member_ref,action,acted_by_member_ref,reason,request_ref) VALUES($1,$2,$3,'joined',$4,'合成成员测试',$5)")
            .bind(Uuid::new_v4()).bind(group).bind(member).bind(admin).bind(Uuid::new_v4()).execute(db.pool()).await.unwrap();
    }
    let app = app_with_database(db.clone());
    let source_prepare = "/ops/api/creation/sources/prepare";
    let unknown_source_payload = json!({
        "domainRef": domain, "title": "作业启动", "angle": "第一步", "triggerCollection": true,
    });
    for (cookie, expected_status) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(writer_cookie.as_str()), StatusCode::FORBIDDEN),
        (
            Some(admin_cookie.as_str()),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let (status, _) = request(
            &app,
            Method::POST,
            source_prepare,
            cookie,
            Some(unknown_source_payload.clone()),
        )
        .await;
        assert_eq!(status, expected_status);
    }
    let create_path = "/api/local/ops/creation/works";
    let account = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_ops_account(account_ref,source_system,source_record_id,domain_ref,ledger_state,platform,account_name,profile_link_state,native_record_state,current_responsible_member_ref,native_version,native_created_by_member_ref,native_updated_by_member_ref,status) VALUES($1,'linggan_native',$1::text,$2,'native_active','xhs','成员合成账号','missing','active',$3,1,$3,$3,'active')")
        .bind(account).bind(domain).bind(writer).execute(db.pool()).await.unwrap();
    let document = WorkDocument {
        title: "成员合成稿".into(),
        account_ref: Some(account),
        paragraphs: vec![workbench::Paragraph {
            id: Uuid::new_v4(),
            text: "共享正文".into(),
        }],
        ..Default::default()
    };
    let create = json!({"requestId":Uuid::new_v4(),"domainRef":domain,"document":document});
    assert_eq!(
        request(&app, Method::POST, create_path, None, Some(create.clone()))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request(
            &app,
            Method::POST,
            create_path,
            Some(&other_cookie),
            Some(create.clone())
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, receipt) = request(
        &app,
        Method::POST,
        create_path,
        Some(&writer_cookie),
        Some(create),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    let work: Uuid = serde_json::from_value(receipt["workId"].clone()).unwrap();
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT created_by_member_ref FROM linggan_creation_work WHERE work_ref=$1",
    )
    .bind(work)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(owner, Some(writer));
    let work_path = format!("{create_path}/{work}");
    let (status, other) = request(&app, Method::GET, &work_path, Some(&other_cookie), None).await;
    assert_eq!(status, StatusCode::OK, "{other}");
    assert_eq!(other["draft"]["paragraphs"][0]["text"], "共享正文");
    assert_eq!(other["draft"]["accountRef"], Value::Null);
    assert_eq!(other["editable"], false);
    let save = json!({"requestId":Uuid::new_v4(),"expectedRevision":receipt["revision"]["id"],"document":document});
    assert_eq!(
        request(
            &app,
            Method::POST,
            &work_path,
            Some(&other_cookie),
            Some(save.clone())
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(
            &app,
            Method::POST,
            &work_path,
            Some(&writer_cookie),
            Some(save)
        )
        .await
        .0,
        StatusCode::OK
    );

    let identity_command = json!({
        "requestId": Uuid::new_v4(), "expectedRevision": 0, "orgRelation": "coach",
        "bioDisclosesRelation": true, "hasRealPerson": true, "backingPersonRole": "合成老师",
        "canProvideExperience": null
    });
    let (status, identity) = request(
        &app,
        Method::PUT,
        &format!("/ops/api/creation/accounts/{account}/identity"),
        Some(&admin_cookie),
        Some(identity_command),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{identity}");
    let identity_actor: Option<Uuid> = sqlx::query_scalar(
        "SELECT saved_by_member_ref FROM linggan_creation_account_identity WHERE account_ref=$1",
    )
    .bind(account)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(identity_actor, Some(admin));

    let asset_path = format!("/api/local/ops/creation/accounts/{account}/assets");
    for (cookie, status) in [
        (&writer_cookie, StatusCode::OK),
        (&lead_cookie, StatusCode::OK),
        (&other_lead_cookie, StatusCode::FORBIDDEN),
        (&other_cookie, StatusCode::FORBIDDEN),
        (&admin_cookie, StatusCode::OK),
    ] {
        let (actual, response) = request(&app, Method::GET, &asset_path, Some(cookie), None).await;
        assert_eq!(actual, status);
        if status == StatusCode::OK {
            assert_eq!(response["identity"]["backingPersonRole"], "合成老师");
        } else {
            assert!(!response.to_string().contains("合成老师"));
        }
    }

    let legacy = workbench::create_work(
        &db,
        &workbench::CreateRequest {
            request_id: Uuid::new_v4(),
            domain_ref: domain,
            document: WorkDocument {
                title: "旧稿".into(),
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();
    let (status, item) = request(
        &app,
        Method::GET,
        &format!("{create_path}/{}", legacy.work_id),
        Some(&writer_cookie),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{item}");
    assert_eq!(item["ownership"], "unknown");
    assert_eq!(item["editable"], false);
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/ops/api/creation/works",
            Some(&writer_cookie),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(
            &app,
            Method::GET,
            "/ops/api/creation/works",
            Some(&admin_cookie),
            None
        )
        .await
        .0,
        StatusCode::OK
    );

    assert_eq!(
        request(
            &app,
            Method::POST,
            "/api/local/auth/logout",
            Some(&writer_cookie),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        request(&app, Method::GET, &work_path, Some(&writer_cookie), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL; private delivery receipts and shared work creation"]
async fn writing_handoffs_are_atomic_private_and_replayable() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &format!("writing_handoff_{}", Uuid::new_v4().simple()),
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let domain: Uuid = sqlx::query_scalar(
        "SELECT domain_ref FROM observation_domain WHERE status='active' ORDER BY domain_ref LIMIT 1",
    )
    .fetch_one(db.pool()).await.unwrap();
    let (admin, admin_cookie) = credentials(&db, "handoff-admin", "admin").await;
    let (writer, writer_cookie) = credentials(&db, "handoff-writer", "operator").await;
    sqlx::query(
        "INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by)
         VALUES(gen_random_uuid(),$1,$2,$3)",
    )
    .bind(writer)
    .bind(domain)
    .bind(admin)
    .execute(db.pool())
    .await
    .unwrap();
    let app = app_with_database(db.clone());
    let path = format!("/api/insights/writing-handoffs?domain_ref={domain}");
    for (owner, cookie, route, other) in [
        (
            writer,
            &writer_cookie,
            "/api/local/ops/creation/works",
            &admin_cookie,
        ),
        (
            admin,
            &admin_cookie,
            "/ops/api/creation/works",
            &writer_cookie,
        ),
    ] {
        let plan = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO insights_personal_writing_plan(plan_ref,owner_member_ref,domain_ref,title,document)
             VALUES($1,$2,$3,'私人写案','{}'::jsonb)",
        )
        .bind(plan).bind(owner).bind(domain).execute(db.pool()).await.unwrap();
        let origin = format!("writing_plan_ref={plan}&writing_plan_revision=1");
        let create = format!("{route}?{origin}");
        let document = WorkDocument {
            title: "交付作品".into(),
            ..Default::default()
        };
        let command = json!({"requestId": Uuid::new_v4(), "domainRef":domain, "document":document});
        let (status, receipt) = request(
            &app,
            Method::POST,
            &create,
            Some(cookie),
            Some(command.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{receipt}");
        let work = receipt["workId"].as_str().unwrap();
        assert!(!receipt.to_string().contains(&plan.to_string()));

        // Removing a delivered draft must not hide its receipt in a second session.
        let (status, hidden) = request(
            &app,
            Method::PUT,
            &format!("/api/insights/writing-plans/{plan}/visibility"),
            Some(cookie),
            Some(json!({"domain_ref":domain,"removed":true})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{hidden}");
        assert_eq!(hidden, json!({"plan_ref":plan,"removed":true}));

        // Even when the writing plan changes, replaying a successful delivery returns its original work.
        sqlx::query("UPDATE insights_personal_writing_plan SET revision=2 WHERE plan_ref=$1")
            .bind(plan)
            .execute(db.pool())
            .await
            .unwrap();
        let (status, replay) = request(
            &app,
            Method::POST,
            &create,
            Some(cookie),
            Some(command.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["workId"], work);
        let (status, _) = request(
            &app,
            Method::POST,
            route,
            Some(cookie),
            Some(command.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);

        let mut stale = command;
        stale["requestId"] = json!(Uuid::new_v4());
        let (status, _) = request(
            &app,
            Method::POST,
            &create,
            Some(cookie),
            Some(stale.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
        let (status, _) = request(
            &app,
            Method::POST,
            &format!("/api/local/ops/creation/works?{origin}"),
            Some(other),
            Some(stale),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let second_cookie = ops_auth_tests::stored_session(
            db.pool(),
            owner,
            &Uuid::new_v4().to_string(),
            "0 seconds",
            "1 hour",
        )
        .await;
        let (status, list) = request(&app, Method::GET, &path, Some(&second_cookie), None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(
            list,
            json!({"items":[{"work":work,"plan":plan,"revision":1}]})
        );
        let (status, list) = request(&app, Method::GET, &path, Some(other), None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert!(!list.to_string().contains(&plan.to_string()));
    }
    let works: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_creation_work")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(works, 2);
    sqlx::query("UPDATE linggan_cli_research SET revoked_at=scope_001_now(),revoked_by=$2 WHERE member_ref=$1")
        .bind(writer)
        .bind(admin)
        .execute(db.pool())
        .await
        .unwrap();
    assert_eq!(
        request(&app, Method::GET, &path, Some(&writer_cookie), None)
            .await
            .0,
        StatusCode::FORBIDDEN,
    );
}

mod writing_assets;
