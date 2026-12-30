use super::*;

const PATH: &str = "/api/insights/writing-assets";

async fn write(
    app: &Router,
    cookie: &str,
    domain: Uuid,
    action: &str,
    items: Value,
    expected: StatusCode,
) -> Value {
    let (status, body) = request(
        app,
        Method::POST,
        PATH,
        Some(cookie),
        Some(json!({"domain_ref":domain,"action":action,"items":items})),
    )
    .await;
    assert_eq!(status, expected);
    body["items"].clone()
}

#[tokio::test]
#[ignore = "isolated PostgreSQL; private writing asset migration and second device"]
async fn private_assets_preserve_order_ownership_and_explicit_removal() {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let db = linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &format!("writing_assets_{}", Uuid::new_v4().simple()),
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    let (admin, other) = credentials(&db, "asset-admin", "admin").await;
    let (member, cookie) = credentials(&db, "asset-writer", "operator").await;
    let second = ops_auth_tests::stored_session(
        db.pool(),
        member,
        &Uuid::new_v4().to_string(),
        "0 seconds",
        "1 hour",
    )
    .await;
    let domain = Uuid::new_v4();
    let another = Uuid::new_v4();
    for (id, name) in [(domain, "写作领域甲"), (another, "写作领域乙")] {
        sqlx::query(
            "INSERT INTO observation_domain(domain_ref,name,status) VALUES($1,$2,'active')",
        )
        .bind(id)
        .bind(name)
        .execute(db.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by)
             VALUES(gen_random_uuid(),$1,$2,$3)",
        )
        .bind(member)
        .bind(id)
        .bind(admin)
        .execute(db.pool())
        .await
        .unwrap();
    }
    let plan = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO insights_personal_writing_plan(plan_ref,owner_member_ref,domain_ref,title,document)
         VALUES($1,$2,$3,'私人写案','{}'::jsonb)",
    ).bind(plan).bind(member).bind(domain).execute(db.pool()).await.unwrap();
    let app = app_with_database(db.clone());
    let path = format!("{PATH}?domain_ref={domain}");
    let note_key = format!("note:{}", Uuid::new_v4());
    let date = "2026-12-30T18:09:20.004Z";
    let note =
        json!({"kind":"note","key":note_key,"value":{"text":"字".repeat(20_000),"date":date}});
    let name = "写法".repeat(20);
    let method = json!({"kind":"method","key":name,"value":{"name":name,"steps":vec!["scene";64]}});
    let guide = json!({"kind":"guide","key":plan,"value":{"name":"样板".repeat(60),
        "steps":["opening","scene","experience","feeling","reflection","action","ending"]}});
    let mut old = vec![note.clone(), method.clone(), guide.clone()];
    let id = Uuid::new_v4();
    for key in [
        format!("draft:{id}:{}:{}", Uuid::new_v4(), Uuid::new_v4()),
        format!("work:{id}:{}:0", Uuid::new_v4()),
        format!("published:{id}:3:1.2"),
        format!("plan:{plan}:9:{}", Uuid::new_v4()),
    ] {
        old.push(json!({"kind":"extract","key":key,"value":{}}));
    }
    let imported = write(&app, &cookie, domain, "import", json!(old), StatusCode::OK).await;
    assert_eq!(imported, json!(old));
    let (status, response) = request(&app, Method::GET, &path, Some(&second), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["items"], imported);

    // Domain access, even as an administrator, never grants access to another owner's data.
    for (actor, scope) in [(&other, domain), (&cookie, another)] {
        let url = format!("{PATH}?domain_ref={scope}");
        let (status, response) = request(&app, Method::GET, &url, Some(actor), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(response, json!({"items":[]}));
        write(
            &app,
            actor,
            scope,
            "put",
            json!([method, guide]),
            StatusCode::NOT_FOUND,
        )
        .await;
        assert_eq!(
            request(&app, Method::GET, &url, Some(actor), None).await.1,
            response
        );
    }

    let changed = json!({"kind":"method","key":name,"value":{"name":name,"steps":["ending"]}});
    let latest = write(
        &app,
        &second,
        domain,
        "put",
        json!([changed]),
        StatusCode::OK,
    )
    .await;
    assert_eq!(latest[0], changed);
    let removed = write(
        &app,
        &cookie,
        domain,
        "remove",
        json!([{"kind":"note","key":note_key}]),
        StatusCode::OK,
    )
    .await;
    let after_retry = write(&app, &second, domain, "import", json!(old), StatusCode::OK).await;
    assert_eq!(removed, after_retry);
    assert_eq!(after_retry[0], changed);
    assert_eq!(after_retry.as_array().unwrap().len(), old.len() - 1);
    let erased: bool = sqlx::query_scalar(
        "SELECT value IS NULL FROM insights_writing_asset WHERE owner_member_ref=$1 AND domain_ref=$2 AND asset_key=$3",
    ).bind(member).bind(domain).bind(&note_key).fetch_one(db.pool()).await.unwrap();
    assert!(erased);

    for bad in [
        json!({"kind":"note","key":note_key,"value":{"text":"字".repeat(20_001),"date":date}}),
        json!({"kind":"method","key":name,"value":{"name":name,"steps":["invented"]}}),
        json!({"kind":"extract","key":old[3]["key"],"value":{"text":"不保存外部原文"}}),
        json!({"kind":"extract","key":format!("published:{id}:1:不接受原文"),"value":{}}),
    ] {
        write(
            &app,
            &cookie,
            domain,
            "put",
            json!([bad]),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    }
    let restored = write(&app, &cookie, domain, "put", json!([note]), StatusCode::OK).await;
    assert_eq!(restored[0], note);
    sqlx::query("UPDATE linggan_cli_research SET revoked_at=scope_001_now(),revoked_by=$2 WHERE member_ref=$1")
        .bind(member).bind(admin).execute(db.pool()).await.unwrap();
    assert_eq!(
        request(&app, Method::GET, &path, Some(&second), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    write(
        &app,
        &cookie,
        domain,
        "remove",
        json!([{"kind":"note","key":note_key}]),
        StatusCode::FORBIDDEN,
    )
    .await;
}
