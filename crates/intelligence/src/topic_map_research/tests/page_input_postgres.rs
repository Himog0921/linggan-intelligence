//! Compare opt-in batches to the single-scope reader in one real exported snapshot.
use super::support::{D, setup, work};
use crate::{
    topic_map::page_snapshot::PageSnapshot,
    topic_map_core::load_page_inputs,
    topic_map_research::{ResearchInput, reference_manifest},
};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;

fn source(input: &ResearchInput) -> Value {
    json!([
        input.hash,
        input.topics,
        input.role_metadata,
        reference_manifest(input)
    ])
}

#[tokio::test]
#[ignore = "requires disposable synthetic PostgreSQL proof"]
async fn page_input_batches_retain_cutoffs_and_share_only_snapshot_definitions() {
    let (db, config) = setup("topic_batched_inputs").await;
    let primary = work(&db, "batch-a", "合成验证作品第一篇，保留历史时点。").await;
    let partner = work(&db, "batch-b", "合成验证作品第二篇，保留比较参与者。").await;
    let topic = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_topic_workspace(topic_ref,domain_key,canonical_key) VALUES($1,'domain-synthetic','batch-test')")
        .bind(topic).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_definition(definition_ref,topic_ref,version,display_name,definition_text,lifecycle_state) VALUES(gen_random_uuid(),$1,1,'合成主题','原始定义','candidate')")
        .bind(topic).execute(db.pool()).await.unwrap();
    let old: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let receipt: Uuid = sqlx::query_scalar("INSERT INTO linggan_topic_map_receipt(receipt_ref,idempotency_key,request_sha256,action) VALUES(gen_random_uuid(),'batch-test','synthetic','synthetic') RETURNING receipt_ref")
        .fetch_one(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_map_binding(binding_ref,topic_ref,domain_ref,version,receipt_ref) VALUES(gen_random_uuid(),$1,$2,1,$3)")
        .bind(topic).bind(D).bind(receipt).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_map_breakout(marking_ref,domain_ref,work_public_ref,marked,receipt_ref) VALUES(gen_random_uuid(),$1,$2,true,$3)")
        .bind(D).bind(primary).bind(receipt).execute(db.pool()).await.unwrap();
    let mut frozen =
        HashMap::from([((D, config, old.clone()), BTreeSet::from([primary, partner]))]);
    for _ in 0..16 {
        let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
            .fetch_one(db.pool())
            .await
            .unwrap();
        frozen.insert((D, config, cutoff), BTreeSet::from([primary]));
    }
    let current = HashMap::from([((D, config), BTreeSet::from([primary, partner]))]);
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .unwrap();
    let readers = db.dedicated(7, std::time::Duration::from_secs(5));
    let snapshot = PageSnapshot::export(&mut tx, &readers).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_definition(definition_ref,topic_ref,version,display_name,definition_text,lifecycle_state) VALUES(gen_random_uuid(),$1,2,'合成主题','后发布的定义','candidate')")
        .bind(topic).execute(db.pool()).await.unwrap();
    let mut baseline = None;
    for (batch_size, groups) in [
        (1, None),
        (8, None),
        (16, None),
        (32, None),
        (8, Some(8)),
        (8, Some(16)),
        (8, Some(32)),
    ] {
        let inputs = load_page_inputs(
            &mut tx,
            &snapshot,
            frozen.clone(),
            current.clone(),
            batch_size,
            groups,
        )
        .await
        .unwrap();
        assert_eq!(inputs.frozen.len(), 17);
        assert_eq!(inputs.current[&(D, config)].len(), 2);
        let mut rows = HashMap::new();
        for (key, values) in &inputs.frozen {
            let first = values.iter().find(|v| v.work.work_ref == primary).unwrap();
            assert_eq!(first.topics[0]["definition"], "原始定义");
            assert_eq!(first.role_metadata["manualOwnBreakout"], key.2 != old);
            assert_eq!(values.len(), if key.2 == old { 2 } else { 1 });
            rows.insert(key.clone(), values.iter().map(source).collect::<Vec<_>>());
        }
        if let Some(expected) = &baseline {
            assert_eq!(&rows, expected);
        } else {
            baseline = Some(rows);
        }
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable synthetic PostgreSQL proof"]
async fn page_input_batches_fall_back_for_account_scoped_projections() {
    let (db, config) = setup("topic_account_inputs").await;
    let id = work(&db, "account", "合成作品，保留人工账号判断的作用范围。").await;
    sqlx::query("INSERT INTO linggan_creator_author_override(domain_ref,platform,author_external_id) VALUES($1,'xhs','synthetic-creator')")
        .bind(D).execute(db.pool()).await.unwrap();
    let cutoffs: Vec<String> = sqlx::query_scalar(
        "SELECT (scope_001_now() - k*interval '1 microsecond')::text FROM generate_series(1,2) k",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    let frozen = cutoffs
        .into_iter()
        .map(|c| ((D, config, c), BTreeSet::from([id])))
        .collect();
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .unwrap();
    let readers = db.dedicated(7, std::time::Duration::from_secs(5));
    let snapshot = PageSnapshot::export(&mut tx, &readers).await.unwrap();
    let inputs = load_page_inputs(&mut tx, &snapshot, frozen, HashMap::new(), 8, Some(32))
        .await
        .unwrap();
    assert_eq!(inputs.frozen.len(), 2);
    assert!(inputs.frozen.values().all(|values| values.len() == 1));
    tx.commit().await.unwrap();
}
