//! Verify that legacy research writes are retired while historical readers still resolve.
use super::*;
use axum::{body::Body, http::{Request, StatusCode}};
use linggan_intelligence::ai_foundation as ai;
use tower::ServiceExt;
use uuid::Uuid;

#[allow(dead_code)]
#[path = "../../../../crates/evidence/tests/support/research_dossier_fixture.rs"]
mod dossier;

#[tokio::test]
async fn legacy_research_writes_are_unroutable() {
    let app = app();
    for path in [
        "/api/local/content-understanding",
        "/api/local/content-understanding/automation",
        "/api/local/content-understanding/deep",
        "/api/local/content-understanding/deep/generate",
        "/api/local/comment-research/v2/preview",
        "/api/local/comment-research/v2/automation",
        "/api/local/comment-research/v2/runs",
        "/api/local/comment-research/v2/cancel",
        "/api/local/comment-research/v2/consolidation",
        "/api/local/comment-research/v2/redirects/approve",
        "/api/local/comment-research/v2/redirects/revoke",
        "/api/local/topic-research",
        "/api/local/topic-research/automation",
        "/api/local/topic-research/cancel",
        "/api/local/topic-map/comment-assignments/retry",
    ] {
        let reply = app.clone().oneshot(Request::builder().method("POST").uri(path)
            .header("Host","127.0.0.1:3000").header("Content-Type","application/json")
            .body(Body::from("{}")).unwrap()).await.unwrap();
        assert!(matches!(reply.status(), StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED), "{path}: {}", reply.status());
    }
    let domain = Uuid::new_v4();
    for path in [
        "/api/local/comment-research/v2/overview",
        "/api/local/comment-research/v2/runs",
    ] {
        let reply = app.clone().oneshot(Request::builder().uri(format!("{path}?domainRef={domain}"))
            .header("Host","127.0.0.1:3000").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(reply.status(), StatusCode::SERVICE_UNAVAILABLE, "{path}");
    }
    let retired_topic_runs = app.clone().oneshot(Request::builder().uri(format!("/api/local/topic-research/runs?domainRef={domain}"))
        .header("Host","127.0.0.1:3000").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(retired_topic_runs.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[ignore = "owned PostgreSQL only; no model, patrol or collection process"]
async fn comment_overview_recovery_keeps_sources_and_rebuilds_only_the_index() {
    let db = dossier::fixture::proof_database("comment_overview_recovery").await;
    dossier::work(&db).await;
    for (id, author) in [("voice-a", "author-a"), ("voice-b", "author-b")] {
        dossier::fixture::submit_package(&db,"comments",json!({"contentExternalId":"dossier-note"}),json!({"kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},"payload":{"commentId":id,"noteId":"dossier-note","text":"我的孩子需要每天有人提醒。","authorId":author}})).await;
    }
    let before = ai::comment_research_overview::read(&db, dossier::DOMAIN)
        .await
        .unwrap();
    assert_eq!(before["corpusSummary"]["rawReadableCommentCount"], 2);
    assert_eq!(before["indexCoverage"]["pendingCount"], 2);
    assert_eq!(before["knowledgeSummary"]["problemCount"], 0);
    assert_eq!(
        before["observationSeries"]["points"]
            .as_array()
            .unwrap()
            .len(),
        56
    );
    let final_day = before["observationSeries"]["points"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert_eq!(final_day["newObservedCommentCount"], 2);
    assert_eq!(final_day["acceptedSignalCount"], 0);
    let source_before:(i64,String)=sqlx::query_as("SELECT count(*),sum(hashtextextended(to_jsonb(t)::text,0)::numeric)::text FROM linggan_material_comment t").fetch_one(db.pool()).await.unwrap();
    let rebuilt =
        linggan_intelligence::comment_study_catalog::refresh_clean_cache(&db, dossier::DOMAIN, 200)
            .await
            .unwrap();
    assert_eq!(rebuilt.inserted_count, 2);
    assert_eq!(
        linggan_intelligence::comment_study_catalog::refresh_clean_cache(&db, dossier::DOMAIN, 200)
            .await
            .unwrap()
            .inserted_count,
        0
    );
    let after = ai::comment_research_overview::read(&db, dossier::DOMAIN)
        .await
        .unwrap();
    assert_eq!(after["indexCoverage"]["pendingCount"], 0);
    assert_eq!(after["corpusSummary"]["eligibleCommentCount"], 2);
    assert_eq!(after["researchSummary"]["studiedCommentCount"], 0);
    let source_after:(i64,String)=sqlx::query_as("SELECT count(*),sum(hashtextextended(to_jsonb(t)::text,0)::numeric)::text FROM linggan_material_comment t").fetch_one(db.pool()).await.unwrap();
    assert_eq!(source_before, source_after);
    let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(calls, 0);
    let legacy: bool =
        sqlx::query_scalar("SELECT to_regclass('linggan_comment_study_run') IS NOT NULL")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(!legacy);
    assert!(matches!(
        ai::comment_research_overview::read(&db, Uuid::new_v4()).await,
        Err(ai::store::FoundationError::NotFound)
    ));
}

#[tokio::test]
#[ignore = "owned PostgreSQL only; domain-scoped deterministic cleaning, no model"]
async fn comment_catalog_refresh_rejects_missing_domain_and_preserves_other_domains() {
    let db = dossier::fixture::proof_database("comment_catalog_domain").await;
    let first = dossier::work(&db).await;
    let second = Uuid::new_v4();
    sqlx::query("INSERT INTO observation_domain(domain_ref,name) VALUES($1,'synthetic second index domain')").bind(second).execute(db.pool()).await.unwrap();
    let package=dossier::fixture::submit_package(&db,"content_detail",json!({"contentExternalId":"other-note"}),json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":"other-note"},"payload":{"title":"另一个合成作品","bodyText":"仅供第二领域测试。","authorId":"other-creator"}})).await;
    let other: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id='other-note'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) VALUES($1,$2,$3,'primary','legacy_domain_migration',$4)").bind(Uuid::new_v4()).bind(other).bind(second).bind(package).execute(db.pool()).await.unwrap();
    for note in ["dossier-note", "other-note"] {
        dossier::fixture::submit_package(&db,"comments",json!({"contentExternalId":note}),json!({"kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":note},"payload":{"commentId":format!("{note}-comment"),"noteId":note,"text":"我需要明确的执行步骤。","authorId":"independent-reader"}})).await;
    }
    use linggan_intelligence::comment_study_catalog::{StudyCatalogError, refresh_clean_cache};
    assert!(matches!(
        refresh_clean_cache(&db, Uuid::new_v4(), 200).await,
        Err(StudyCatalogError::UnsupportedDomain)
    ));
    let empty: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_comment_clean_cache")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(empty, 0);
    assert_eq!(
        refresh_clean_cache(&db, dossier::DOMAIN, 200)
            .await
            .unwrap()
            .inserted_count,
        1
    );
    let refs:Vec<Uuid>=sqlx::query_scalar("SELECT source.content_public_ref FROM linggan_comment_clean_cache cache JOIN linggan_material_comment source ON source.material_ref=cache.source_ref").fetch_all(db.pool()).await.unwrap();
    assert_eq!(refs, vec![first]);
    assert_eq!(
        refresh_clean_cache(&db, second, 200)
            .await
            .unwrap()
            .inserted_count,
        1
    );
    assert_eq!(
        refresh_clean_cache(&db, dossier::DOMAIN, 200)
            .await
            .unwrap()
            .inserted_count,
        0
    );
}
