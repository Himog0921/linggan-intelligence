//! Same authorized operating domain. An old quote from another work becomes stale.
use super::*;

#[tokio::test]
#[ignore = "B47; isolated two-work PostgreSQL fixture"]
async fn replacing_a_different_works_comment_retracts_only_its_statement() {
    let t = Proof::new("research_separate_quotes").await;
    t.policy(t.domain, "operating", None).await;
    let local = t.evidence("comment", "a", COMMENT_A).await;
    let native = "00000000000000000000b047";
    detail_for(&t.db, native, "2026-10-22T13:00:00Z").await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(native)
    .fetch_one(t.db.pool())
    .await
    .unwrap();
    grant_usage(&t.db, work, t.domain, "primary").await;
    let observe = |text: &'static str, when: &'static str| {
        fixture::submit_package_at(
            &t.db,
            "comments",
            json!({"contentExternalId":native}),
            json!({"kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":native},
                "payload":{"commentId":"other","noteId":native,"text":text,"authorId":"other-reader",
                    "authorName":"同一个昵称"}}),
            when,
        )
    };
    observe(COMMENT_B, "2026-10-22T14:00:00Z").await;
    advance(&t.db, None).await.unwrap();
    let other = Proof {
        db: t.db.clone(),
        actor: t.actor,
        domain: t.domain,
        work,
        profile: profile(&t.db, t.domain, work).await,
    };
    let remote = other.evidence("comment", "other", COMMENT_B).await;
    let separate = t.block(
        "two-works",
        "readers",
        json!([fragment("local", COMMENT_A), fragment("remote", COMMENT_B)]),
        vec![
            edge("local", "house-one", local),
            edge("remote", "house-two", remote),
        ],
    );
    let original = t.accept(&separate).await;
    observe("更新后的说法不再含有原句。", "2026-10-22T15:00:00Z").await;
    let changed = other.source_change("other-updated", remote, SourceChangeKind::Inspect);
    let checked = recheck_source(&t.db, &changed).await.unwrap();
    let (new, state, payload) = t.current(separate.object_ref).await;
    assert!(checked.pending.contains(&new));
    assert_ne!(new, original);
    assert_eq!(state, "partial");
    assert_eq!(payload["fragments"], json!([fragment("local", COMMENT_A)]));
}
