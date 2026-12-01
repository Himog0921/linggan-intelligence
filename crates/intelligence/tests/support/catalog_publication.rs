use super::{domain, fixture_database};
use linggan_intelligence::{
    research_text::content_hash,
    topic_catalog::{publish_catalog, read_catalog},
};
use serde_json::{Value, json};
use uuid::Uuid;

fn synthetic(label: &str) -> Value {
    json!({"topicRef":Uuid::new_v4(),"definitionRef":Uuid::new_v4(),"label":label,
      "definition":"Reviewed synthetic definition","inclusionCriteria":["include evidence"],
      "exclusionCriteria":["exclude unrelated evidence"],"conceptRole":"topic","qualityState":"current"})
}

#[tokio::test]
#[ignore = "isolated PostgreSQL"]
async fn reviewed_catalog_preserves_history_and_reads_exact_frozen_definitions() {
    let db = fixture_database("reviewed_catalog_release").await;
    let old = synthetic("historical topic");
    let file = json!([old]).to_string();
    publish_catalog(&db, domain(), &file, &content_hash(&file))
        .await
        .unwrap();
    let (frozen, expected_hash) = match std::env::var("TOPIC_CATALOG_PROOF_FILE") {
        Ok(path) => (
            std::fs::read_to_string(path).unwrap(),
            std::env::var("TOPIC_CATALOG_PROOF_SHA256").unwrap(),
        ),
        Err(_) => {
            let sample = json!([synthetic("first topic"), synthetic("second topic")]).to_string();
            let hash = content_hash(&sample);
            (sample, hash)
        }
    };
    let mut rows: Vec<Value> = serde_json::from_str(&frozen).unwrap();
    assert!(
        publish_catalog(&db, domain(), &frozen, &"0".repeat(64))
            .await
            .is_err()
    );
    let receipt = publish_catalog(&db, domain(), &frozen, &expected_hash)
        .await
        .unwrap();
    assert_eq!(receipt["supersededCount"], 1);
    assert_eq!(receipt["definitionCount"], rows.len());
    assert_eq!(
        publish_catalog(&db, domain(), &frozen, &expected_hash)
            .await
            .unwrap(),
        receipt
    );
    rows.sort_by_key(|r| r["topicRef"].as_str().unwrap().to_owned());
    let actual = read_catalog(&db, domain()).await.unwrap();
    assert_eq!(actual.as_array().unwrap().len(), rows.len());
    for (r, stored) in rows.iter().zip(actual.as_array().unwrap()) {
        for (key, val) in r.as_object().unwrap() {
            assert_eq!(stored.get(key), Some(val));
        }
    }
    if let Ok(output) = std::env::var("TOPIC_CATALOG_PROOF_READBACK") {
        let export = json!({"receipt":receipt,"qualifiedCatalog":actual});
        std::fs::write(output, serde_json::to_vec_pretty(&export).unwrap()).unwrap();
    }
    println!(
        "qualified_catalog readback: {} reviewed definitions, sha256={}, all eight frozen fields matched",
        rows.len(),
        expected_hash
    );
    let audit: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_topic_definition WHERE definition_ref=$1),
        (SELECT count(*) FROM linggan_topic_map_structure_source WHERE definition_ref=$1)",
    )
    .bind(
        old["definitionRef"]
            .as_str()
            .unwrap()
            .parse::<Uuid>()
            .unwrap(),
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(audit, (1, 1));

    let mut conflicting = rows.clone();
    conflicting[0]["label"] = json!("edited without new version");
    let file = json!(conflicting).to_string();
    assert!(
        publish_catalog(&db, domain(), &file, &content_hash(&file))
            .await
            .is_err()
    );
    let old_ref = rows[0]["definitionRef"].clone();
    rows[0]["definitionRef"] = json!(Uuid::new_v4());
    rows[0]["definition"] = json!("Explicitly revised boundary");
    let file = json!(rows).to_string();
    let revised = publish_catalog(&db, domain(), &file, &content_hash(&file))
        .await
        .unwrap();
    assert_eq!(revised["supersededCount"], 0);
    let current = read_catalog(&db, domain()).await.unwrap();
    assert_eq!(current[0]["topicRef"], rows[0]["topicRef"]);
    assert_eq!(current[0]["version"], 2);
    assert_ne!(current[0]["definitionRef"], old_ref);
    assert!(
        publish_catalog(&db, domain(), &frozen, &expected_hash)
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL"]
async fn assignment_cutover_blocks_only_unsettled_v1_dispatches() {
    let db = fixture_database("topic_catalog_cutover").await;
    let mut conn = db.pool().acquire().await.unwrap();
    sqlx::raw_sql("CREATE TEMP TABLE linggan_topic_research_dispatch(item_ref int,invocation_ref int,context jsonb);
        CREATE TEMP TABLE linggan_ai_batch_item_control(item_ref int,invocation_ref int,state text,failure_code text);
        CREATE TEMP TABLE linggan_ai_returned_response(item_ref int,invocation_ref int,local_state text);
        INSERT INTO linggan_ai_batch_item_control VALUES (1,1,'running',NULL);")
        .execute(&mut *conn).await.unwrap();
    let (guard, _) =
        include_str!("../../../../database/migrations/0251_topic_assignment_catalog.sql")
            .split_once("-- A catalog publication")
            .unwrap();
    // LOCK TABLE runs within the same transaction as the guard in the migration runner.
    async fn apply_guard(
        conn: &mut sqlx::PgConnection,
        guard: &'static str,
    ) -> Result<(), sqlx::Error> {
        use sqlx::Connection;
        let mut tx = conn.begin().await?;
        sqlx::raw_sql(guard).execute(&mut *tx).await?;
        tx.commit().await
    }
    apply_guard(&mut conn, guard).await.unwrap(); // leased but no provider dispatch
    sqlx::query("INSERT INTO linggan_topic_research_dispatch VALUES (1,1,'{\"contract\":\"topic-map.single-pass.v1\"}')")
        .execute(&mut *conn).await.unwrap();
    assert!(
        apply_guard(&mut conn, guard)
            .await
            .unwrap_err()
            .to_string()
            .contains("Unsettled dispatched")
    );
    sqlx::query("UPDATE linggan_ai_batch_item_control SET state='failed',failure_code='ai_dispatch_unknown'")
        .execute(&mut *conn).await.unwrap();
    apply_guard(&mut conn, guard).await.unwrap(); // historical unknown with no returned bytes
    sqlx::query("INSERT INTO linggan_ai_returned_response VALUES(1,1,NULL)")
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(
        apply_guard(&mut conn, guard)
            .await
            .unwrap_err()
            .to_string()
            .contains("Unsettled dispatched")
    );
    sqlx::query("UPDATE linggan_ai_returned_response SET local_state='succeeded'")
        .execute(&mut *conn)
        .await
        .unwrap();
    apply_guard(&mut conn, guard).await.unwrap();
}
