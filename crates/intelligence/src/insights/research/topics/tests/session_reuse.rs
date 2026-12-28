use super::*;

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector; no model or transport"]
async fn independent_reviews_count_once_after_an_equivalent_recapture() {
    let proof = Proof::setup().await;
    let work = proof
        .work(DISCUSSION, "topic-author", 303, fixture::D)
        .await;
    capture(&proof, 0..2).await;
    advance(proof.db(), None).await.unwrap();
    for _ in 0..4 {
        schedule::tick(proof.db(), Some(work.domain)).await.unwrap();
    }
    use crate::insights::research::channel_b::session;
    let targets = session::export(proof.db(), work.domain, &[work.profile])
        .await
        .unwrap();
    let answers: Vec<_> = targets.iter().map(|target| json!({
        "need_ref":target.need_ref,"source_ref":target.source_ref,
        "outcome":"signals","reason":null,"reason_code":null,
        "signals":[{"kind":"experience","proposition":target.research_text,"evidence":target.research_text}],
    })).collect();
    session::import(
        proof.db(),
        work.domain,
        &[work.profile],
        "fixture",
        &json!({"targets":answers}).to_string(),
        true,
    )
    .await
    .unwrap();
    assert_eq!(independent_verified(&proof, &work).await, Some(2));

    // Before and after the scheduler records the newer physical observation.
    let first = &targets
        .iter()
        .find(|target| target.target_key == "review-0")
        .unwrap()
        .original_text;
    fixture::comments::comment_with_author(
        proof.db(),
        DISCUSSION,
        "review-0",
        first,
        Some("reader-0"),
        "2026-10-02T00:00:00Z",
    )
    .await;
    assert_eq!(independent_verified(&proof, &work).await, Some(2));
    advance(proof.db(), None).await.unwrap();
    for _ in 0..4 {
        schedule::tick(proof.db(), Some(work.domain)).await.unwrap();
    }
    assert_eq!(independent_verified(&proof, &work).await, Some(2));

    fixture::comments::comment_with_author(
        proof.db(),
        DISCUSSION,
        "review-0",
        first,
        Some("different-reader"),
        "2026-10-03T00:00:00Z",
    )
    .await;
    assert_eq!(independent_verified(&proof, &work).await, Some(1));
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
                 VALUES($1,'review-1','隔离撤证')")
        .bind(work.id).execute(proof.db().pool()).await.unwrap();
    assert_eq!(independent_verified(&proof, &work).await, None);
}

async fn independent_verified(proof: &Proof, work: &Work) -> Option<usize> {
    let mut conn = proof.db().pool().acquire().await.unwrap();
    promotion::works(&mut conn, &[work.profile]).await.unwrap()[&work.profile].verified
}
