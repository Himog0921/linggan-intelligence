//! OPS-TEAM-ADMIN-002 isolated PostgreSQL + Axum proof: password reset links, audited role
//! changes, group management and failed-login throttling.  Only synthetic identities appear here.
use super::*;

async fn database(prefix: &str) -> linggan_storage_postgres::Database {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
    let schema = format!("{prefix}_{}", Uuid::new_v4().simple());
    linggan_storage_postgres::testing::isolated_proof_schema(
        &url,
        &schema,
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .unwrap()
}

fn unique_email(label: &str) -> String {
    format!("{label}-{}@example.test", Uuid::new_v4().simple())
}

async fn post(app: &Router, path: &str, body: String, cookie: &str) -> (StatusCode, Value) {
    json_response(
        app.clone()
            .oneshot(authenticated_json_request(path, body, cookie))
            .await
            .unwrap(),
    )
    .await
}

async fn get(app: &Router, path: &str, cookie: &str) -> (StatusCode, Value) {
    json_response(
        app.clone()
            .oneshot(session_request(path, cookie, "GET"))
            .await
            .unwrap(),
    )
    .await
}

async fn login(app: &Router, email: &str, password: &str) -> Response {
    app.clone()
        .oneshot(json_request(
            "/api/local/auth/login",
            format!(r#"{{"email":"{email}","password":"{password}"}}"#),
        ))
        .await
        .unwrap()
}

async fn member_version(pool: &sqlx::PgPool, member_ref: Uuid) -> i64 {
    sqlx::query_scalar("SELECT version FROM linggan_ops_member WHERE member_ref=$1")
        .bind(member_ref)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; set LOCAL_001_PROOF_DATABASE_URL"]
async fn admin_reset_link_replaces_password_once_and_signs_out_old_sessions() {
    let database = database("tadm_reset").await;
    let pool = database.pool().clone();
    let admin_email = unique_email("admin");
    let operator_email = unique_email("operator");
    let admin = active_member(&pool, &admin_email, "admin").await;
    let operator = active_member(&pool, &operator_email, "operator").await;
    let invited = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_ops_member (member_ref,email_normalized,display_name,role,state) VALUES($1,$2,'待签收','operator','invited')")
        .bind(invited).bind(unique_email("invited")).execute(&pool).await.unwrap();
    let app = app_with_database(database.clone());
    let admin_cookie = login_cookie(app.clone(), &admin_email).await;
    let operator_cookie = login_cookie(app.clone(), &operator_email).await;

    let path = |member: Uuid| format!("/api/local/auth/members/{member}/password-reset");
    assert_eq!(post(&app, &path(admin), String::new(), &operator_cookie).await.0, StatusCode::FORBIDDEN);
    let (status, body) = post(&app, &path(admin), String::new(), &admin_cookie).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("ops_password_reset_self")));
    let (status, body) = post(&app, &path(invited), String::new(), &admin_cookie).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("ops_password_reset_member_not_active")));
    assert_eq!(post(&app, &path(Uuid::new_v4()), String::new(), &admin_cookie).await.0, StatusCode::NOT_FOUND);

    let (status, first) = post(&app, &path(operator), String::new(), &admin_cookie).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(first["reset"]["expiresInSeconds"], 3_600);
    assert!(first["reset"]["publicOrigin"].is_null(), "no public origin is configured in this proof");
    let first_token = first["reset"]["token"].as_str().unwrap().to_owned();
    let (status, second) = post(&app, &path(operator), String::new(), &admin_cookie).await;
    assert_eq!(status, StatusCode::CREATED);
    let second_token = second["reset"]["token"].as_str().unwrap().to_owned();
    let digest: [u8; 32] = Sha256::digest(second_token.as_bytes()).into();
    let (issuer, pending): (Option<Uuid>, i64) = sqlx::query_as(
        "SELECT (SELECT issued_by_member_ref FROM linggan_ops_password_reset WHERE token_sha256=$1),
                (SELECT count(*) FROM linggan_ops_password_reset WHERE member_ref=$2 AND consumed_at IS NULL AND revoked_at IS NULL)",
    ).bind(digest.as_slice()).bind(operator).fetch_one(&pool).await.unwrap();
    assert_eq!(issuer, Some(admin));
    assert_eq!(pending, 1, "issuing a new link supersedes the previous one");
    // The raw token never becomes a stored value.
    let raw_stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_ops_password_reset WHERE encode(token_sha256,'escape') LIKE '%' || $1 || '%'",
    ).bind(&second_token).fetch_one(&pool).await.unwrap();
    assert_eq!(raw_stored, 0);

    let accept = |token: &str, password: &str| {
        json_request(
            "/api/local/auth/password-reset/accept",
            format!(r#"{{"token":"{token}","password":"{password}"}}"#),
        )
    };
    let (status, body) = json_response(app.clone().oneshot(accept(&first_token, "replaced-secret-1")).await.unwrap()).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::GONE, Some("ops_password_reset_invalid_or_expired")));
    assert_eq!(
        app.clone().oneshot(accept(&second_token, "")).await.unwrap().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let version_before = member_version(&pool, operator).await;
    let accepted = app.clone().oneshot(accept(&second_token, "replaced-secret-1")).await.unwrap();
    assert_eq!(accepted.status(), StatusCode::OK);
    let new_cookie = accepted.headers()["set-cookie"].to_str().unwrap().to_owned();
    assert!(new_cookie.contains("HttpOnly"));
    assert_eq!(member_version(&pool, operator).await, version_before + 1);
    assert_eq!(get(&app, "/api/local/auth/session", &operator_cookie).await.0, StatusCode::UNAUTHORIZED, "old sessions are revoked");
    let (status, me) = get(&app, "/api/local/auth/session", &new_cookie).await;
    assert_eq!((status, me["member"]["ref"].as_str()), (StatusCode::OK, Some(operator.to_string().as_str())));
    assert_eq!(app.clone().oneshot(accept(&second_token, "replaced-secret-2")).await.unwrap().status(), StatusCode::GONE, "single use");
    assert_eq!(login(&app, &operator_email, "synthetic-password-only").await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(login(&app, &operator_email, "replaced-secret-1").await.status(), StatusCode::OK);

    // Expired and member-disabled links are unusable.
    let (_, third) = post(&app, &path(operator), String::new(), &admin_cookie).await;
    let third_token = third["reset"]["token"].as_str().unwrap().to_owned();
    sqlx::query("UPDATE linggan_ops_password_reset SET issued_at=scope_001_now()-interval '2 hours', expires_at=scope_001_now()-interval '1 hour' WHERE member_ref=$1 AND consumed_at IS NULL AND revoked_at IS NULL")
        .bind(operator).execute(&pool).await.unwrap();
    assert_eq!(app.clone().oneshot(accept(&third_token, "replaced-secret-3")).await.unwrap().status(), StatusCode::GONE);
    let (_, fourth) = post(&app, &path(operator), String::new(), &admin_cookie).await;
    let fourth_token = fourth["reset"]["token"].as_str().unwrap().to_owned();
    sqlx::query("UPDATE linggan_ops_member SET state='disabled', disabled_at=scope_001_now() WHERE member_ref=$1")
        .bind(operator).execute(&pool).await.unwrap();
    assert_eq!(app.clone().oneshot(accept(&fourth_token, "replaced-secret-4")).await.unwrap().status(), StatusCode::GONE);
    assert_eq!(login(&app, &operator_email, "replaced-secret-4").await.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; set LOCAL_001_PROOF_DATABASE_URL"]
async fn role_changes_are_versioned_audited_and_immediately_effective() {
    let database = database("tadm_role").await;
    let pool = database.pool().clone();
    let admin_email = unique_email("admin");
    let operator_email = unique_email("operator");
    let admin = active_member(&pool, &admin_email, "admin").await;
    let operator = active_member(&pool, &operator_email, "operator").await;
    let app = app_with_database(database.clone());
    let admin_cookie = login_cookie(app.clone(), &admin_email).await;
    let operator_cookie = login_cookie(app.clone(), &operator_email).await;
    let path = |member: Uuid| format!("/api/local/auth/members/{member}/role");
    let body = |request: Uuid, version: i64, role: &str| {
        format!(r#"{{"requestId":"{request}","expectedVersion":{version},"role":"{role}","reason":"合成调整"}}"#)
    };
    let version = member_version(&pool, operator).await;

    assert_eq!(post(&app, &path(operator), body(Uuid::new_v4(), version, "lead"), &operator_cookie).await.0, StatusCode::FORBIDDEN);
    let (status, denied) = post(&app, &path(admin), body(Uuid::new_v4(), 1, "operator"), &admin_cookie).await;
    assert_eq!((status, denied["code"].as_str()), (StatusCode::CONFLICT, Some("ops_member_role_self")));
    assert_eq!(post(&app, &path(operator), body(Uuid::new_v4(), version, "owner"), &admin_cookie).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, stale) = post(&app, &path(operator), body(Uuid::new_v4(), version + 5, "lead"), &admin_cookie).await;
    assert_eq!((status, stale["code"].as_str()), (StatusCode::CONFLICT, Some("ops_member_version_changed")));
    let (status, same) = post(&app, &path(operator), body(Uuid::new_v4(), version, "operator"), &admin_cookie).await;
    assert_eq!((status, same["outcome"].as_str()), (StatusCode::OK, Some("unchanged")));

    let request = Uuid::new_v4();
    let (status, changed) = post(&app, &path(operator), body(request, version, "lead"), &admin_cookie).await;
    assert_eq!((status, changed["outcome"].as_str()), (StatusCode::OK, Some("accepted")));
    assert_eq!(changed["resultingVersion"], version + 1);
    let (status, replay) = post(&app, &path(operator), body(request, version, "lead"), &admin_cookie).await;
    assert_eq!((status, replay["replayed"].as_bool()), (StatusCode::OK, Some(true)));
    let (status, reused) = post(&app, &path(operator), body(request, version + 1, "admin"), &admin_cookie).await;
    assert_eq!((status, reused["code"].as_str()), (StatusCode::CONFLICT, Some("ops_request_id_reused")));

    let (_, me) = get(&app, "/api/local/auth/session", &operator_cookie).await;
    assert_eq!(me["member"]["role"], "lead", "the existing session sees the new role at once");
    let audit: (String, String, Uuid, i64) = sqlx::query_as(
        "SELECT previous_role,next_role,changed_by_member_ref,resulting_version FROM linggan_ops_member_role_change WHERE request_ref=$1",
    ).bind(request).fetch_one(&pool).await.unwrap();
    assert_eq!(audit, ("operator".into(), "lead".into(), admin, version + 1));
    assert!(sqlx::query("UPDATE linggan_ops_member_role_change SET reason='rewritten'").execute(&pool).await.is_err(), "audit is append-only");

    // Demoting the member back removes management access just as quickly.
    let (status, _) = post(&app, &path(operator), body(Uuid::new_v4(), version + 1, "operator"), &admin_cookie).await;
    assert_eq!(status, StatusCode::OK);
    let (_, me) = get(&app, "/api/local/auth/session", &operator_cookie).await;
    assert_eq!(me["member"]["role"], "operator");
    sqlx::query("UPDATE linggan_ops_member SET state='disabled', disabled_at=scope_001_now() WHERE member_ref=$1")
        .bind(operator).execute(&pool).await.unwrap();
    let (status, disabled) = post(&app, &path(operator), body(Uuid::new_v4(), version + 2, "lead"), &admin_cookie).await;
    assert_eq!((status, disabled["code"].as_str()), (StatusCode::CONFLICT, Some("ops_member_disabled")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; set LOCAL_001_PROOF_DATABASE_URL"]
async fn groups_are_created_once_and_membership_moves_drive_lead_visibility() {
    let database = database("tadm_group").await;
    let pool = database.pool().clone();
    let admin_email = unique_email("admin");
    let lead_email = unique_email("lead");
    let second_admin_email = unique_email("admin");
    active_member(&pool, &second_admin_email, "admin").await;
    let admin = active_member(&pool, &admin_email, "admin").await;
    let lead = active_member(&pool, &lead_email, "lead").await;
    let operator = active_member(&pool, &unique_email("operator"), "operator").await;
    let app = app_with_database(database.clone());
    let admin_cookie = login_cookie(app.clone(), &admin_email).await;
    let lead_cookie = login_cookie(app.clone(), &lead_email).await;
    let second_admin_cookie = login_cookie(app.clone(), &second_admin_email).await;

    let create = |request: Uuid, name: &str| format!(r#"{{"requestId":"{request}","displayName":"{name}"}}"#);
    assert_eq!(post(&app, "/api/local/auth/groups", create(Uuid::new_v4(), "一组"), &lead_cookie).await.0, StatusCode::FORBIDDEN);
    assert_eq!(get(&app, "/api/local/auth/groups", &lead_cookie).await.0, StatusCode::FORBIDDEN);
    assert_eq!(post(&app, "/api/local/auth/groups", create(Uuid::new_v4(), "  "), &admin_cookie).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let request = Uuid::new_v4();
    let (status, first) = post(&app, "/api/local/auth/groups", create(request, "一组"), &admin_cookie).await;
    assert_eq!(status, StatusCode::CREATED);
    let group_one: Uuid = first["groupRef"].as_str().unwrap().parse().unwrap();
    let (status, replay) = post(&app, "/api/local/auth/groups", create(request, "一组"), &admin_cookie).await;
    assert_eq!((status, replay["groupRef"].as_str()), (StatusCode::OK, first["groupRef"].as_str()));
    let (status, taken) = post(&app, "/api/local/auth/groups", create(Uuid::new_v4(), "一组"), &admin_cookie).await;
    assert_eq!((status, taken["code"].as_str()), (StatusCode::CONFLICT, Some("ops_group_name_taken")));
    let (_, second) = post(&app, "/api/local/auth/groups", create(Uuid::new_v4(), "二组"), &admin_cookie).await;
    let group_two: Uuid = second["groupRef"].as_str().unwrap().parse().unwrap();
    let creator: Option<Uuid> = sqlx::query_scalar("SELECT created_by_member_ref FROM linggan_ops_group WHERE group_ref=$1")
        .bind(group_one).fetch_one(&pool).await.unwrap();
    assert_eq!(creator, Some(admin));

    let assign_path = |member: Uuid| format!("/api/local/auth/members/{member}/group");
    let assign = |request: Uuid, group: Option<Uuid>| {
        let group = group.map_or("null".to_owned(), |group| format!("\"{group}\""));
        format!(r#"{{"requestId":"{request}","groupRef":{group},"reason":"合成分组"}}"#)
    };
    assert_eq!(post(&app, &assign_path(operator), assign(Uuid::new_v4(), Some(group_one)), &lead_cookie).await.0, StatusCode::FORBIDDEN);
    let (status, unknown) = post(&app, &assign_path(operator), assign(Uuid::new_v4(), Some(Uuid::new_v4())), &admin_cookie).await;
    assert_eq!((status, unknown["code"].as_str()), (StatusCode::CONFLICT, Some("ops_group_unavailable")));
    assert_eq!(post(&app, &assign_path(lead), assign(Uuid::new_v4(), Some(group_one)), &admin_cookie).await.0, StatusCode::OK);
    let operator_request = Uuid::new_v4();
    let (status, joined) = post(&app, &assign_path(operator), assign(operator_request, Some(group_one)), &admin_cookie).await;
    assert_eq!((status, joined["outcome"].as_str()), (StatusCode::OK, Some("accepted")));
    let (_, replay) = post(&app, &assign_path(operator), assign(operator_request, Some(group_one)), &admin_cookie).await;
    assert_eq!(replay["replayed"], true);
    let unchanged_request = Uuid::new_v4();
    let (_, unchanged) = post(&app, &assign_path(operator), assign(unchanged_request, Some(group_one)), &admin_cookie).await;
    assert_eq!(unchanged["outcome"], "unchanged");

    // The lead's visible members, as the Operations ledgers compute them for that session.
    let scope = |app: Router, cookie: String| async move {
        let (status, body) = get(&app, "/api/local/ops/members", &cookie).await;
        assert_eq!(status, StatusCode::OK);
        let mut scope = body.as_array().unwrap().iter()
            .map(|member| member["memberRef"].as_str().unwrap().parse::<Uuid>().unwrap())
            .collect::<Vec<_>>();
        scope.sort();
        scope
    };
    let mut expected = vec![lead, operator];
    expected.sort();
    assert_eq!(scope(app.clone(), lead_cookie.clone()).await, expected, "the lead now sees the grouped operator");
    let (_, groups) = get(&app, "/api/local/auth/groups", &admin_cookie).await;
    let one = groups["groups"].as_array().unwrap().iter().find(|g| g["displayName"] == "一组").unwrap();
    assert_eq!(one["memberCount"], 2);
    assert_eq!(one["leadNames"].as_array().unwrap().len(), 1);
    let (_, roster) = get(&app, "/api/local/auth/members", &admin_cookie).await;
    let row = roster["members"].as_array().unwrap().iter().find(|m| m["memberRef"] == operator.to_string()).unwrap();
    assert_eq!(row["groupName"], "一组");

    // Moving is one `joined` event; the old group's lead loses visibility immediately.
    assert_eq!(post(&app, &assign_path(operator), assign(Uuid::new_v4(), Some(group_two)), &second_admin_cookie).await.0, StatusCode::OK);
    assert_eq!(scope(app.clone(), lead_cookie.clone()).await, vec![lead]);
    // A lost response to an earlier no-op must not undo the second administrator's move.
    let (status, replay) = post(&app, &assign_path(operator), assign(unchanged_request, Some(group_one)), &admin_cookie).await;
    assert_eq!((status, replay["outcome"].as_str(), replay["replayed"].as_bool()), (StatusCode::OK, Some("unchanged"), Some(true)));
    assert_eq!(scope(app.clone(), lead_cookie.clone()).await, vec![lead]);
    let (status, conflict) = post(&app, &assign_path(operator), assign(unchanged_request, Some(group_two)), &admin_cookie).await;
    assert_eq!((status, conflict["code"].as_str()), (StatusCode::CONFLICT, Some("ops_request_id_reused")));

    let removal = Uuid::new_v4();
    let (_, removed) = post(&app, &assign_path(operator), assign(removal, None), &admin_cookie).await;
    assert_eq!(removed["outcome"], "accepted");
    let left: (Uuid, String) = sqlx::query_as("SELECT group_ref, action FROM linggan_ops_group_membership_event WHERE request_ref=$1")
        .bind(removal).fetch_one(&pool).await.unwrap();
    assert_eq!(left, (group_two, "left".to_owned()));
    let (_, roster) = get(&app, "/api/local/auth/members", &admin_cookie).await;
    let row = roster["members"].as_array().unwrap().iter().find(|m| m["memberRef"] == operator.to_string()).unwrap();
    assert!(row["groupName"].is_null());
    let (_, none) = post(&app, &assign_path(operator), assign(Uuid::new_v4(), None), &admin_cookie).await;
    assert_eq!(none["outcome"], "unchanged");

    sqlx::query("UPDATE linggan_ops_member SET state='disabled', disabled_at=scope_001_now() WHERE member_ref=$1")
        .bind(operator).execute(&pool).await.unwrap();
    let (status, disabled) = post(&app, &assign_path(operator), assign(Uuid::new_v4(), Some(group_one)), &admin_cookie).await;
    assert_eq!((status, disabled["code"].as_str()), (StatusCode::CONFLICT, Some("ops_member_disabled")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; set LOCAL_001_PROOF_DATABASE_URL"]
async fn combined_access_change_never_grants_lead_access_to_the_old_group() {
    let database = database("tadm_access").await;
    let pool = database.pool().clone();
    let admin_email = unique_email("admin");
    let member_email = unique_email("operator");
    active_member(&pool, &admin_email, "admin").await;
    let member = active_member(&pool, &member_email, "operator").await;
    let old_colleague = active_member(&pool, &unique_email("old"), "operator").await;
    let new_colleague = active_member(&pool, &unique_email("new"), "operator").await;
    let app = app_with_database(database);
    let admin_cookie = login_cookie(app.clone(), &admin_email).await;
    let member_cookie = login_cookie(app.clone(), &member_email).await;

    async fn create_group(app: &Router, admin: &str, name: &str) -> Uuid {
        let request = json!({"requestId": Uuid::new_v4(), "displayName": name});
        let (status, body) = post(app, "/api/local/auth/groups", request.to_string(), admin).await;
        assert_eq!(status, StatusCode::CREATED);
        body["groupRef"].as_str().unwrap().parse().unwrap()
    }

    let old_group = create_group(&app, &admin_cookie, "原分组").await;
    let new_group = create_group(&app, &admin_cookie, "目标分组").await;
    for (target, group) in [(member, old_group), (old_colleague, old_group), (new_colleague, new_group)] {
        let path = format!("/api/local/auth/members/{target}/group");
        let request = json!({"requestId": Uuid::new_v4(), "groupRef": group, "reason": "准备合成分组"});
        assert_eq!(post(&app, &path, request.to_string(), &admin_cookie).await.0, StatusCode::OK);
    }

    let visible = |body: Value| {
        body.as_array().unwrap().iter().map(|row| row["memberRef"].as_str().unwrap().parse::<Uuid>().unwrap()).collect::<std::collections::BTreeSet<_>>()
    };
    let path = format!("/api/local/auth/members/{member}/access");
    let version = member_version(&pool, member).await;
    let request = |request_id, group: Uuid| json!({
        "requestId": request_id, "expectedVersion": version, "role": "lead",
        "group": {"groupRef": group}, "reason": "转任新组组长",
    });

    let (status, body) = post(&app, &path, request(Uuid::new_v4(), Uuid::new_v4()).to_string(), &admin_cookie).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("ops_group_unavailable")));
    assert_eq!(member_version(&pool, member).await, version);
    let (_, session) = get(&app, "/api/local/auth/session", &member_cookie).await;
    assert_eq!(session["member"]["role"], "operator");
    let (status, members) = get(&app, "/api/local/ops/members", &member_cookie).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(visible(members), [member].into());

    let request_id = Uuid::new_v4();
    let command = request(request_id, new_group).to_string();
    let (status, body) = post(&app, &path, command.clone(), &admin_cookie).await;
    assert_eq!((status, body["outcome"].as_str()), (StatusCode::OK, Some("accepted")));
    assert_eq!(body["resultingVersion"], version + 1);
    assert_eq!(body["role"], "lead");
    assert_eq!(body["groupRef"], new_group.to_string());
    let (status, members) = get(&app, "/api/local/ops/members", &member_cookie).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(visible(members), [member, new_colleague].into());
    let (status, replay) = post(&app, &path, command, &admin_cookie).await;
    assert_eq!((status, replay["replayed"].as_bool()), (StatusCode::OK, Some(true)));

    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_ops_member_role_change WHERE request_ref=$1),
                (SELECT count(*) FROM linggan_ops_group_membership_event WHERE request_ref=$1)",
    ).bind(request_id).fetch_one(&pool).await.unwrap();
    assert_eq!(counts, (1, 1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; set LOCAL_001_PROOF_DATABASE_URL"]
async fn repeated_failed_logins_are_throttled_before_password_checks() {
    let database = database("tadm_thr").await;
    let email = unique_email("throttled");
    active_member(database.pool(), &email, "operator").await;
    let app = app_with_database(database.clone());
    for _ in 0..10 {
        assert_eq!(login(&app, &email, "wrong-password").await.status(), StatusCode::UNAUTHORIZED);
    }
    let limited = login(&app, &email, "synthetic-password-only").await;
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS, "even the right password waits out the window");
    let retry: u64 = limited.headers()[header::RETRY_AFTER].to_str().unwrap().parse().unwrap();
    assert!(retry > 0 && retry <= 900);
    let (_, body) = json_response(limited).await;
    assert_eq!(body["code"], "ops_auth_rate_limited");
    // A different colleague on the same (local, address-less) connection is unaffected.
    let other = unique_email("other");
    active_member(database.pool(), &other, "operator").await;
    assert_eq!(login(&app, &other, "synthetic-password-only").await.status(), StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; set LOCAL_001_PROOF_DATABASE_URL"]
async fn public_host_serves_reset_acceptance_anonymously_but_keeps_admin_tools_private() {
    let database = database("tadm_pub").await;
    let operator_email = unique_email("operator");
    let operator = active_member(database.pool(), &operator_email, "operator").await;
    let app = router_with_public_access(
        LocalWebState {
            database: LocalDatabaseState::Ready(Arc::new(database.clone())),
            active_media_sessions: Arc::new(tokio::sync::Mutex::new(BTreeSet::new())),
            account_digest_key: None,
        },
        public_access::PublicAccess::parse("https://intelligence.example.com").unwrap(),
    );
    let request = |method: &str, path: String, cookie: Option<&str>, body: String| {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "intelligence.example.com")
            .header("x-forwarded-proto", "https")
            .header(header::ORIGIN, "https://intelligence.example.com")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie.split(';').next().unwrap());
        }
        builder.body(Body::from(body)).unwrap()
    };
    let bogus = format!(r#"{{"token":"{}","password":"new-secret"}}"#, "0".repeat(64));
    let response = app.clone().oneshot(request("POST", "/api/local/auth/password-reset/accept".into(), None, bogus)).await.unwrap();
    assert_eq!(response.status(), StatusCode::GONE, "anonymous reaches the handler, which rejects the token");
    let login = app.clone().oneshot(request("POST", "/api/local/auth/login".into(), None,
        format!(r#"{{"email":"{operator_email}","password":"synthetic-password-only"}}"#))).await.unwrap();
    let cookie = login.headers()[header::SET_COOKIE].to_str().unwrap().to_owned();
    for (method, path) in [
        ("GET", "/api/local/auth/groups".to_owned()),
        ("POST", format!("/api/local/auth/members/{operator}/password-reset")),
        ("POST", format!("/api/local/auth/members/{operator}/role")),
    ] {
        let response = app.clone().oneshot(request(method, path.clone(), Some(&cookie), "{}".into())).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {path}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "isolated PostgreSQL; set LOCAL_001_PROOF_DATABASE_URL"]
async fn mutual_demotion_never_deadlocks_or_removes_every_admin() {
    let database = database("tadm_mutual").await;
    let pool = database.pool().clone();
    let app = app_with_database(database.clone());
    for _ in 0..5 {
        let (a_email, b_email) = (unique_email("a"), unique_email("b"));
        let a = active_member(&pool, &a_email, "admin").await;
        let b = active_member(&pool, &b_email, "admin").await;
        let a_cookie = login_cookie(app.clone(), &a_email).await;
        let b_cookie = login_cookie(app.clone(), &b_email).await;
        let demote = |_target: Uuid, version: i64| format!(
            r#"{{"requestId":"{}","expectedVersion":{version},"role":"operator","reason":"并发降级"}}"#, Uuid::new_v4());
        let (va, vb) = (member_version(&pool, a).await, member_version(&pool, b).await);
        let (path_b, path_a) = (format!("/api/local/auth/members/{b}/role"), format!("/api/local/auth/members/{a}/role"));
        let (left, right) = tokio::join!(
            post(&app, &path_b, demote(b, vb), &a_cookie),
            post(&app, &path_a, demote(a, va), &b_cookie),
        );
        let statuses = [left.0, right.0];
        assert!(!statuses.contains(&StatusCode::SERVICE_UNAVAILABLE), "no deadlock abort: {statuses:?}");
        assert_eq!(statuses.iter().filter(|s| **s == StatusCode::OK).count(), 1, "{statuses:?}");
        let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_ops_member WHERE member_ref IN ($1,$2) AND role='admin'")
            .bind(a).bind(b).fetch_one(&pool).await.unwrap();
        assert_eq!(admins, 1);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "isolated PostgreSQL; set LOCAL_001_PROOF_DATABASE_URL"]
async fn own_password_change_voids_reset_links_and_reset_lifts_a_lockout() {
    let database = database("tadm_void").await;
    let pool = database.pool().clone();
    let admin_email = unique_email("admin");
    let member_email = unique_email("member");
    active_member(&pool, &admin_email, "admin").await;
    let member = active_member(&pool, &member_email, "operator").await;
    let app = app_with_database(database.clone());
    let admin_cookie = login_cookie(app.clone(), &admin_email).await;
    let member_cookie = login_cookie(app.clone(), &member_email).await;
    let path = format!("/api/local/auth/members/{member}/password-reset");
    let accept = |token: &str, password: &str| json_request(
        "/api/local/auth/password-reset/accept",
        format!(r#"{{"token":"{token}","password":"{password}"}}"#),
    );

    let (_, issued) = post(&app, &path, String::new(), &admin_cookie).await;
    let stale = issued["reset"]["token"].as_str().unwrap().to_owned();
    let (status, _) = post(&app, "/api/local/auth/password/change",
        r#"{"currentPassword":"synthetic-password-only","newPassword":"self-chosen-1"}"#.into(), &member_cookie).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(app.clone().oneshot(accept(&stale, "attacker-chosen")).await.unwrap().status(), StatusCode::GONE);
    assert_eq!(login(&app, &member_email, "self-chosen-1").await.status(), StatusCode::OK);

    for _ in 0..10 {
        login(&app, &member_email, "wrong").await;
    }
    assert_eq!(login(&app, &member_email, "self-chosen-1").await.status(), StatusCode::TOO_MANY_REQUESTS);
    let (_, issued) = post(&app, &path, String::new(), &admin_cookie).await;
    let fresh = issued["reset"]["token"].as_str().unwrap().to_owned();
    assert_eq!(app.clone().oneshot(accept(&fresh, "after-lockout-1")).await.unwrap().status(), StatusCode::OK);
    assert_eq!(login(&app, &member_email, "after-lockout-1").await.status(), StatusCode::OK, "reset lifts the lockout");
}
