use super::*;
use crate::local_web::{LocalDatabaseState, full_schema_fixture::FULL_MIGRATIONS, opportunity_api};
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use linggan_storage_postgres::{Database, testing::isolated_proof_schema};
use std::collections::BTreeSet;
use tower::ServiceExt;

#[allow(
    dead_code,
    reason = "the A5 proof reuses the shared synthetic catalog seed"
)]
#[path = "../../../../../../crates/intelligence/tests/support/opportunity_dataset.rs"]
mod fixture;

const BASE: &str = "/api/local/opportunity/v2";
const DOMAIN: &str = "00000000-0000-4000-8000-000000000001";
const WHEN: &str = "2026-11-10T00:00:00Z";
const PAST: &str = "2026-11-09";

fn app(enabled: bool, db: Option<&Database>) -> Router {
    opportunity_api::routes(enabled).with_state(LocalWebState {
        database: db.map_or(LocalDatabaseState::NotConfigured, |db| {
            LocalDatabaseState::Ready(Arc::new(db.clone()))
        }),
        active_media_sessions: Arc::new(tokio::sync::Mutex::new(BTreeSet::new())),
        account_digest_key: None,
    })
}

async fn get_json(app: &Router, uri: &str) -> (StatusCode, Value) {
    let result = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header("Host", "127.0.0.1:3001")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = result.status();
    let data = to_bytes(result.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&data).unwrap())
}

async fn ok(app: &Router, uri: &str) -> Value {
    let (status, data) = get_json(app, uri).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {data}");
    data
}

async fn error(app: &Router, uri: &str, status: StatusCode, code: &str) {
    let (actual, data) = get_json(app, uri).await;
    assert_eq!(actual, status, "{uri}: {data}");
    assert_eq!(data["code"], code, "{uri}: {data}");
    assert!(data.get("operation").is_some() && data.get("outcome").is_some());
}

#[tokio::test]
async fn feature_flag_gates_v2_routes_and_status() {
    for (enabled, status, code) in [
        (false, StatusCode::NOT_FOUND, "opportunity_card_disabled"),
        (
            true,
            StatusCode::SERVICE_UNAVAILABLE,
            "read_model_not_connected",
        ),
    ] {
        let app = app(enabled, None);
        assert_eq!(
            ok(&app, &format!("{BASE}/status")).await,
            json!({"enabled": enabled})
        );
        assert_eq!(
            ok(&app, "/api/local/opportunity/status").await,
            json!({"enabled": enabled})
        );
        error(
            &app,
            &format!("{BASE}/domains/{DOMAIN}/weeks/current"),
            status,
            code,
        )
        .await;
        error(&app, &format!("{BASE}/domains"), status, code).await;
    }
}

#[tokio::test]
#[ignore = "owned isolated opportunity proof database"]
async fn postgres_read_routes() {
    let db = isolated_proof_schema(
        &std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").unwrap(),
        "opportunity_v2_http",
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
    let (problem, alias): (Uuid, Uuid) =
        sqlx::query_as("SELECT md5('v2-problem:1')::uuid,md5('v2-problem:2')::uuid")
            .fetch_one(db.pool())
            .await
            .unwrap();
    let app = app(true, Some(&db));
    let domains_payload = ok(&app, &format!("{BASE}/domains?domain={DOMAIN}")).await;
    assert_eq!(domains_payload["selectedDomain"], json!(DOMAIN));
    assert!(
        domains_payload["domains"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["domainRef"] == json!(DOMAIN))
    );
    let domain_path = format!("{BASE}/domains/{DOMAIN}");
    let path = format!("{domain_path}/problems/{problem}");
    let current = format!("{domain_path}/weeks/current");
    let empty = ok(&app, &current).await;
    assert_eq!(empty["picks"], json!([]));
    assert!(empty["week"]["pickedAt"].is_null());
    assert_eq!(empty["data"]["reason"], "生成中");
    assert!(empty["performance"]["opportunity"]["published"].is_null());
    error(
        &app,
        &path,
        StatusCode::SERVICE_UNAVAILABLE,
        "opportunity_snapshot_unavailable",
    )
    .await;
    error_cases(&app, &domain_path, &path).await;
    publish_snapshot(&db, problem).await;
    let detail = assert_detail_and_paging(&app, &db, &path).await;
    assert_current_picked(&app, &db, &current).await;
    assert_merge_and_withdrawal(&app, &db, &domain_path, &path, problem, alias).await;
    let current = ok(&app, &current).await;
    assert_eq!(current["weekStats"]["validPicks"], 1);
    assert_eq!(current["picks"][0]["problem"], "来源已撤回");
    let historical = ok(&app, &format!("{domain_path}/weeks/{PAST}")).await;
    assert_eq!(historical["data"]["asOf"], Value::Null);
    assert_eq!(historical["picks"][0]["problem"], "来源已撤回");
    assert_eq!(historical["weekStats"]["validPicks"], 1);
    assert_eq!(
        historical["autoProtection"]["reason"],
        "waiting_for_second_week"
    );
    assert!(historical["picks"][0]["rank"].is_null());
    assert!(historical["picks"][0]["owner"].is_null());
    assert_eq!(historical["picks"][0]["actions"], json!([]));
    eprintln!("A5 synthetic WeekPage: {historical}");
    eprintln!("A5 synthetic OpportunityDetail: {detail}");
    assert_withdrawn_merge_source_cannot_open_target(&app, &db, &domain_path).await;
}

async fn assert_current_picked(app: &Router, db: &Database, uri: &str) {
    let mut tx = db.pool().begin().await.unwrap();
    let idea = Uuid::new_v4();
    use linggan_intelligence::content_workbench::{CreateRequest, WorkDocument, create_work_as_in};
    create_work_as_in(
        &mut tx,
        &CreateRequest {
            request_id: Uuid::new_v4(),
            domain_ref: DOMAIN.parse().unwrap(),
            document: WorkDocument {
                idea_ref: Some(idea),
                idea_name: Some("Synthetic opportunity".into()),
                ..WorkDocument::default()
            },
        },
        None,
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_selection_week
         SELECT domain_ref,date_trunc('week',now() AT TIME ZONE 'Asia/Shanghai')::date,
                snapshot_ref,policy_version,quota,now(),report
         FROM linggan_opportunity_v2_selection_week",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
           (decision_ref,request_ref,domain_ref,problem_ref,week,result,pick_status,matched_rule,
            policy_version,actor_type,rank_position,works,why_facts,creation_idea_ref)
         SELECT gen_random_uuid(),gen_random_uuid(),domain_ref,problem_ref,
                date_trunc('week',now() AT TIME ZONE 'Asia/Shanghai')::date,result,pick_status,matched_rule,
                policy_version,actor_type,rank_position,works,why_facts,$1
         FROM linggan_opportunity_v2_decision",
    ).bind(idea).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let page = ok(app, uri).await;
    assert_eq!(page["weekStats"]["validPicks"], 1);
    assert!(page["picks"][0]["rank"].is_null());
    assert!(page["picks"][0]["why"]["demand"]["total"].is_null());
    assert_eq!(page["picks"][0]["works"], 2);
}

async fn error_cases(app: &Router, domain: &str, problem: &str) {
    for path in [
        format!("{domain}/weeks/2026-11-10"),
        format!("{domain}/weeks/2026-02-31"),
        format!("{problem}?week=2026-11-10"),
    ] {
        error(app, &path, StatusCode::BAD_REQUEST, "week_invalid").await;
    }
    for query in [
        "sort=recent",
        "scope=known",
        "limit=0",
        "limit=51",
        "extra=1",
        "limit=10&limit=11",
    ] {
        error(
            app,
            &format!("{problem}/comments?{query}"),
            StatusCode::BAD_REQUEST,
            "query_invalid",
        )
        .await;
    }
    error(
        app,
        &format!("{problem}/comments?cursor=corrupted"),
        StatusCode::BAD_REQUEST,
        "invalid_cursor",
    )
    .await;
    error(
        app,
        &format!("{domain}/problems/00000000-0000-4000-8000-000000000005"),
        StatusCode::NOT_FOUND,
        "problem_not_found",
    )
    .await;
    let secondary = ok(
        app,
        &format!("{BASE}/domains/00000000-0000-4000-8000-000000000002/weeks/current"),
    )
    .await;
    assert_eq!(
        secondary["domain"]["domainRef"],
        json!("00000000-0000-4000-8000-000000000002")
    );
    error(
        app,
        &format!("{BASE}/domains/00000000-0000-4000-8000-000000000099/weeks/current"),
        StatusCode::NOT_FOUND,
        "domain_not_found",
    )
    .await;
}

async fn publish_snapshot(db: &Database, problem: Uuid) {
    let domain = Uuid::parse_str(DOMAIN).unwrap();
    let snapshot = Uuid::new_v4();
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("INSERT INTO linggan_opportunity_v2_page_generation VALUES($1,$2,$3::timestamptz)")
        .bind(domain)
        .bind(snapshot)
        .bind(WHEN)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_snapshot
         (problem_ref,domain_ref,snapshot_ref,computed_at,rank_position,works,voice_material_refs)
         SELECT $1,$2,$3,$4::timestamptz,NULL,2,array_agg(material_ref ORDER BY comment_external_id)
         FROM linggan_material_comment WHERE comment_external_id IN ('c-work-0-201','c-work-0-202')",
    ).bind(problem).bind(domain).bind(snapshot).bind(WHEN).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_page_comment
         SELECT $1,$2,content_public_ref,comment_external_id,material_ref,$3,$4::timestamptz,'first_observed',
             CASE WHEN comment_external_id='c-work-0-202' THEN 50 ELSE 15 END,comment_external_id='c-work-0-201'
         FROM linggan_material_comment WHERE comment_external_id IN ('c-work-0-201','c-work-0-202','c-work-1-201')",
    ).bind(domain).bind(problem).bind(snapshot).bind(WHEN).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_page_work
         SELECT $1,$2,content_public_ref,$3,'synthetic-creator',
             CASE WHEN comment_external_id='c-work-0-201' THEN 1 END
         FROM linggan_material_comment WHERE comment_external_id IN ('c-work-0-201','c-work-1-201')",
    ).bind(domain).bind(problem).bind(snapshot).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_selection_week VALUES
         ($1,$2::date,$3,'synthetic-policy',8,$4::timestamptz,$5)",
    )
    .bind(domain)
    .bind(PAST)
    .bind(snapshot)
    .bind(WHEN)
    .bind(json!({"picked":1,"protection":{"state":"waiting_for_second_week"}}))
    .execute(&mut *tx)
    .await
    .unwrap();
    let why = json!({
        "demand":{"total":2,"recentNew":1,"commenterHash":"synthetic-must-stay-private"},
        "gap":{"kind":null,"externalCount":null,"externalTopLikes":null,"ownCount":null,"ownTopReads":null},
        "feasible":{"validAngles":null,"anglesPending":true,"draft":"not_generated"},
        "rank":{"position":1,"quota":8,"inQueue":false},"backfill":null
    });
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
          (decision_ref,request_ref,domain_ref,problem_ref,week,result,pick_status,matched_rule,
           policy_version,actor_type,rank_position,works,why_facts)
         VALUES (gen_random_uuid(),gen_random_uuid(),$1,$2,$3::date,'picked','awaiting_claim','fixture','synthetic-policy','system',1,2,$4)",
    ).bind(domain).bind(problem).bind(PAST).bind(why).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

async fn assert_detail_and_paging(app: &Router, db: &Database, path: &str) -> Value {
    let detail = ok(app, path).await;
    assert!(detail["readouts"]["total"].is_null());
    assert!(detail["why"]["rank"]["position"].is_null());
    assert!(detail["pick"].is_null());
    let paged = ok(app, &format!("{path}/comments?sort=likes&limit=1")).await;
    assert_eq!(paged["items"][0]["likes"], 50);
    assert_eq!(paged["total"], 3);
    let cursor = paged["page"]["nextCursor"].as_str().unwrap();
    error(
        app,
        &format!("{path}/comments?scope=recent&cursor={cursor}"),
        StatusCode::BAD_REQUEST,
        "invalid_cursor",
    )
    .await;
    let more = ok(app, &format!("{path}/comments?cursor={cursor}&limit=1")).await;
    assert_ne!(
        more["items"][0]["commentRef"],
        paged["items"][0]["commentRef"]
    );
    assert_eq!(
        ok(app, &format!("{path}/comments?scope=recent&sort=newest")).await["total"],
        1
    );
    let works = ok(app, &format!("{path}/works")).await;
    assert_eq!(works["items"][0]["mentioners"], 1);
    assert!(works["items"][1]["mentioners"].is_null());
    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
         SELECT content_public_ref,comment_external_id,'synthetic' FROM linggan_material_comment
         WHERE comment_external_id='c-work-0-202'",
    ).execute(db.pool()).await.unwrap();
    let tombstone = ok(app, &format!("{path}/comments?sort=likes&limit=1")).await;
    assert_eq!(tombstone["items"][0]["tombstone"], true);
    assert!(tombstone["items"][0]["text"].is_null() && tombstone["items"][0]["likes"].is_null());
    let redacted = ok(app, path).await;
    assert!(
        redacted["voices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["tombstone"] == true && v["text"].is_null() && v["likes"].is_null())
    );
    assert!(!format!("{redacted}{tombstone}").contains("commenter-work"));
    let next = Uuid::new_v4();
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("UPDATE linggan_opportunity_v2_page_generation SET snapshot_ref=$1")
        .bind(next)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE linggan_opportunity_v2_snapshot SET snapshot_ref=$1")
        .bind(next)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE linggan_opportunity_v2_page_comment SET snapshot_ref=$1")
        .bind(next)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE linggan_opportunity_v2_page_work SET snapshot_ref=$1")
        .bind(next)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let restarted = ok(app, &format!("{path}/comments?cursor={cursor}&limit=1")).await;
    assert_eq!(restarted["page"]["restarted"], true);
    assert_eq!(restarted["items"], tombstone["items"]);
    detail
}

async fn assert_merge_and_withdrawal(
    app: &Router,
    db: &Database,
    domain: &str,
    path: &str,
    problem: Uuid,
    alias: Uuid,
) {
    sqlx::query(
        "INSERT INTO linggan_comment_problem_redirect(redirect_ref,from_problem_ref,to_problem_ref,decision_invocation_ref)
         VALUES(gen_random_uuid(),$1,$2,md5('v2-invocation')::uuid)",
    ).bind(alias).bind(problem).execute(db.pool()).await.unwrap();
    let redirected = ok(app, &format!("{domain}/problems/{alias}")).await;
    assert_eq!(redirected["problemRef"], json!(problem));
    assert_eq!(redirected["redirectedFrom"], json!(alias));
    let redirected_comments = ok(app, &format!("{domain}/problems/{alias}/comments")).await;
    assert_eq!(redirected_comments["redirectedFrom"], json!(alias));
    let historical = ok(app, &format!("{domain}/weeks/{PAST}")).await;
    assert_eq!(historical["picks"][0]["total"], 2);
    assert_eq!(historical["picks"][0]["rank"], 1);
    assert!(
        !historical
            .to_string()
            .contains("synthetic-must-stay-private")
    );
    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
         SELECT m.content_public_ref,m.comment_external_id,'synthetic'
         FROM linggan_comment_problem_definition p
         JOIN linggan_comment_research_request r ON r.request_ref=p.source_request_ref
         JOIN linggan_material_comment m ON m.material_ref=r.source_ref WHERE p.problem_ref=$1",
    ).bind(problem).execute(db.pool()).await.unwrap();
    for suffix in ["", "/comments", "/works"] {
        error(
            app,
            &format!("{path}{suffix}"),
            StatusCode::NOT_FOUND,
            "problem_not_found",
        )
        .await;
    }
    sqlx::raw_sql("DELETE FROM linggan_opportunity_v2_snapshot; DELETE FROM linggan_opportunity_v2_page_generation;")
        .execute(db.pool()).await.unwrap();
}

async fn assert_withdrawn_merge_source_cannot_open_target(
    app: &Router,
    db: &Database,
    route: &str,
) {
    let (source, target): (Uuid, Uuid) =
        sqlx::query_as("SELECT md5('v2-problem:3')::uuid,md5('v2-problem:4')::uuid")
            .fetch_one(db.pool())
            .await
            .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::raw_sql(include_str!("withdrawn_merge_fixture.sql"))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let week = "2026-11-16";
    let page = ok(app, &format!("{route}/weeks/{week}")).await;
    assert_eq!(page["picks"][0]["problemRef"], json!(source));
    assert_eq!(page["picks"][0]["problem"], "来源已撤回");
    assert_eq!(page["picks"][1]["problemRef"], json!(target));
    let source_path = format!("{route}/problems/{source}");
    for suffix in ["", "/comments", "/works"] {
        error(
            app,
            &format!("{source_path}{suffix}"),
            StatusCode::NOT_FOUND,
            "problem_not_found",
        )
        .await;
    }
    let detail = ok(app, &format!("{route}/problems/{target}?week={week}")).await;
    assert_eq!(detail["pick"]["pickRef"], page["picks"][1]["pickRef"]);
    assert_eq!(detail["history"].as_array().unwrap().len(), 1);
    let current = ok(app, &format!("{route}/problems/{target}")).await;
    assert_eq!(current["why"]["rank"]["inQueue"], false);
}

#[path = "commands_proof.rs"]
mod command_tests;
#[path = "topic_pool_proof.rs"]
mod topic_pool_tests;
