//! Deterministic saved material, not a provider call or a live filesystem.
use super::*;
use linggan_evidence::creator_discovery::{
    TopicPageMaterials, TopicPageUsage, load_topic_materials_with_dossiers_in,
};
#[allow(dead_code)]
#[path = "../../topic_map_research/tests/saved_source_fixture.rs"]
mod support;

#[tokio::test]
#[ignore = "requires disposable synthetic PostgreSQL and owned local media directory"]
async fn topic_core_reuse_respects_material_source_and_cutoff() {
    let (db, model) = support::setup("topic_core_reuse").await;
    let work = support::work(&db, "dossier-note", "合成正文，历史材料资格验证。").await;
    let (_, original, _) =
        support::dossier_fixture::acquired_image_source_with_bytes(&db, Some(vec![b'a'; 12])).await;
    topic_tests::configure_tasks_for_test(&db, model).await;
    let request = topic_tests::seed_core(&db, work, model, false).await;

    let domain = support::D;
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .unwrap();
    let usage = TopicPageUsage::preload(&mut tx, domain, &[work])
        .await
        .unwrap();
    let (before, at): (String,String) = sqlx::query_as("SELECT (min(created_at)-interval '1 microsecond')::text,min(created_at)::text FROM insights_research_usage WHERE domain_ref=$1 AND content_public_ref=$2")
        .bind(domain).bind(work).fetch_one(&mut *tx).await.unwrap();
    assert!(
        usage
            .allowed_at_in(&mut tx, domain, &[work], &before)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        usage
            .allowed_at_in(&mut tx, domain, &[work, work, Uuid::new_v4()], &at)
            .await
            .unwrap(),
        vec![work]
    );
    assert!(
        usage
            .allowed_at_in(&mut tx, Uuid::new_v4(), &[work], &at)
            .await
            .is_err()
    );

    let mut page = TopicPageMaterials {
        usage: &usage,
        dossiers: CoreDossiers::new(),
    };
    let material = load_topic_materials_with_dossiers_in(&mut tx, domain, &[work], None, &mut page)
        .await
        .unwrap();
    let cutoff = &material.as_of;
    let baseline = core_cards_for_works_in(&mut tx, domain, &[work], cutoff)
        .await
        .unwrap();
    assert_eq!(baseline[&work].len(), 1);
    let (earlier,exact): (String,String)=sqlx::query_as(
        "SELECT (created_at-interval '1 microsecond')::text,created_at::text FROM linggan_content_understanding_saved_core WHERE request_ref=$1")
        .bind(request).fetch_one(&mut *tx).await.unwrap();
    let groups = [
        (exact.as_str(), vec![]),
        (earlier.as_str(), vec![work]),
        (exact.as_str(), vec![work]),
        (cutoff.as_str(), vec![work]),
    ];
    let mut groups = prefetch_cards(&mut tx, &groups).await.unwrap().into_iter();
    assert!(groups.next().unwrap().rows.is_empty());
    assert!(groups.next().unwrap().rows.is_empty());
    let at_creation = groups.next().unwrap();
    assert_eq!(at_creation.rows.len(), 1);
    assert_eq!(at_creation.rows[0].get::<Uuid, _>("request_ref"), request);
    // Even a prefetched result cannot qualify a work excluded by the reader.
    assert!(
        core_cards_with_dossiers_in(&mut tx, domain, &[], &exact, None, Some(at_creation))
            .await
            .unwrap()
            .is_empty()
    );
    let history = CoreHistory::default();
    let cards = core_cards_with_dossiers_in(
        &mut tx,
        domain,
        &[work],
        cutoff,
        Some((&history, page)),
        Some(groups.next().unwrap()),
    )
    .await
    .unwrap();
    assert_eq!(baseline, cards);

    let manifest: Value = sqlx::query_scalar(
        "SELECT input_manifest FROM linggan_content_understanding_request WHERE request_ref=$1",
    )
    .bind(request)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let saved: Packet = serde_json::from_value(manifest).unwrap();
    assert_eq!(saved.snapshot.images[0].source_ref, original);
    // Simulate replacement of the currently displayed image. Only the
    // original dossier can establish continued availability.
    let mut current = saved.clone();
    current.snapshot.images.clear();
    current.inventory = json!([]);
    let result = async {
        for _ in 0..3 {
            assert!(
                source::saved_result_available(
                    &mut tx,
                    work,
                    cutoff,
                    &saved,
                    &current,
                    Some((&history, request))
                )
                .await?
            );
        }
        assert!(
            !source::saved_result_available(
                &mut tx,
                work,
                &before,
                &saved,
                &current,
                Some((&history, request))
            )
            .await?
        );
        Ok::<_, FoundationError>(())
    }
    .await;
    result.unwrap();
    assert_eq!(history.0.lock().unwrap().len(), 1);
    let mut unreadable = current.clone();
    unreadable.inventory = saved.inventory.clone();
    unreadable.inventory[0]["available"] = json!(false);
    assert!(unreadable_original(&saved, &unreadable));
    unreadable.inventory[0]["sourceVersion"] = json!("different");
    assert!(!unreadable_original(&saved, &unreadable));
    unreadable.inventory[0]["sourceVersion"] = json!(saved.snapshot.images[0].source_version);
    unreadable.inventory[0]["available"] = Value::Null;
    assert!(!unreadable_original(&saved, &unreadable));
    tx.commit().await.unwrap();

    sqlx::query("INSERT INTO linggan_material_media_disposition_event(event_ref,materialization_ref,state,authority_ref,reason,effective_at) VALUES($1,$2,'WITHDRAWN_OR_RESTRICTED','synthetic-proof','restricted original',scope_001_now())")
        .bind(Uuid::new_v4()).bind(original).execute(db.pool()).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let next = CoreHistory::default();
    for reuse in [None, Some((&next, request))] {
        assert!(
            !source::saved_result_available(&mut tx, work, cutoff, &saved, &current, reuse)
                .await
                .unwrap()
        );
    }
    tx.commit().await.unwrap();
}
