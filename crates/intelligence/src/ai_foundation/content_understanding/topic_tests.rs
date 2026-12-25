//! Saved L1 → real topic queue → accepted synthetic resolution → production read.
//! Provider output is explicitly seeded; no model network request is made.
use super::*;
#[allow(dead_code)]
#[path = "../../topic_map_research/tests/saved_source_fixture.rs"]
mod support;

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, synthetic saved Core; no provider"]
async fn pending_image_update_keeps_the_same_partial_core_available() {
    let (db, model_config) = support::setup("pending_partial_core").await;
    let work = support::work(&db, "dossier-note", "合成正文，用于已有内容理解。").await;
    support::dossier_fixture::acquired_image_source_with_bytes(&db, Some(vec![b'a'; 12])).await;
    let cover = Uuid::new_v4();
    let cover_uri = "https://media.example/synthetic-cover.jpg";
    support::fixture::submit_package(&db, "media_slots", json!({"contentExternalId":"dossier-note"}),
        json!({"kind":"media_slot","slotKey":"xhs:dossier-note:cover:1","observationRef":cover,
            "slot":{"role":"cover","ordinal":1},"observation":{"externalUri":cover_uri,"candidateUris":[cover_uri],"observedAt":"2026-10-14T00:00:00Z"},
            "sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"}})).await;
    let hash = "b".repeat(64);
    linggan_evidence::admit_media_blob(
        &db,
        cover,
        &hash,
        "image/jpeg",
        12,
        &format!("blobs/{hash}.jpg"),
    )
    .await
    .unwrap();
    let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let before = source::load(&mut tx, support::D, work, &cutoff)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(before.snapshot.coverage_mode, "partial");
    assert_eq!(before.coverage["materialReadiness"]["state"], "ready");
    configure_tasks_for_test(&db, model_config).await;
    seed_core(&db, work, model_config, false).await;
    let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(
        core_cards_at(&db, support::D, work, &cutoff)
            .await
            .unwrap()
            .len(),
        1
    );

    let records: Vec<_> = (1..=2).map(|page| {
        let uri = format!("https://media.example/pending-{page}.jpg");
        json!({"kind":"media_slot","slotKey":format!("xhs:dossier-note:image:{page}"),"observationRef":Uuid::new_v4(),
            "slot":{"role":"image","ordinal":page,"displayOrdinal":page,"displayOrderBasis":"platform_explicit"},
            "observation":{"externalUri":uri,"candidateUris":[uri],"observedAt":"2026-10-14T00:00:00Z"},
            "sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"}})
    }).collect();
    let target = json!({"contentExternalId":"dossier-note","imageInventory":{"state":"complete","source":"platform_image_list","expectedPages":2}});
    support::fixture::submit_custom_package(
        &db,
        "xhs",
        &["media_slots"],
        json!({"contentExternalId":"dossier-note"}),
        "media_slots",
        "xhs",
        json!({"target":target,"layers":[support::fixture::coverage_layer("media_slots",2)]}),
        records,
    )
    .await;
    let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let pending = source::load(&mut tx, support::D, work, &cutoff)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(pending.snapshot.coverage_mode, "partial");
    assert_eq!(
        pending.snapshot.material_snapshot_identity,
        before.snapshot.material_snapshot_identity
    );
    assert_eq!(pending.coverage["materialReadiness"]["state"], "ready");
    assert_eq!(
        scope_coverage(&db, &[work], &cutoff).await.unwrap()["available"],
        1
    );
    assert!(
        core_cards_at(&db, support::D, work, &cutoff)
            .await
            .unwrap()
            .len()
            == 1
    );
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, synthetic saved Core; no provider"]
async fn topic_pages_keep_qualified_snapshot_during_l1_and_unselected_ocr_writes() {
    use crate::topic_map::{TopicMapQuery, read_model::TopicMapReadModel};
    use std::sync::Arc;

    let (db, model_config) = support::setup("topic_map_live_ai_writes").await;
    let work = support::work(&db, "dossier-note", "合成正文，用于快照并发回归。").await;
    let (_, version, _) =
        support::dossier_fixture::acquired_image_source_with_bytes(&db, Some(vec![b'a'; 12])).await;
    configure_tasks_for_test(&db, model_config).await;

    let mut tx = db.pool().begin().await.unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_material_unit(unit_ref,content_public_ref,unit_key,kind,slot_key,page_ordinal,source_version,source_state)
         SELECT gen_random_uuid(),$1,'image:'||slot_key,'image',slot_key,1,$2,'present'
         FROM linggan_media_slot WHERE content_external_id='dossier-note' AND role='image' LIMIT 1 RETURNING unit_ref",
    ).bind(work).bind(version.to_string()).fetch_one(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_reading_selection(selection_ref,unit_ref,revision,event,source_version,source_state,page_ordinal,adoption,verification)
         VALUES(gen_random_uuid(),$1,0,'initialization',$2,'present',1,'automatic','unchecked')",
    ).bind(unit).bind(version.to_string()).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();

    sqlx::query("CREATE TABLE unrelated_projection (payload text)")
        .execute(db.pool())
        .await
        .unwrap();
    let model = Arc::new(TopicMapReadModel::default());
    let query = TopicMapQuery { domain_ref: Some(support::D), ..Default::default() };
    let before = model.read_page(&db, &query).await.unwrap();
    assert_eq!(before.scope["progress"]["understanding"]["missing"], 1);

    sqlx::query("INSERT INTO unrelated_projection VALUES ('SYNTHETIC unrelated projection refresh')")
        .execute(db.pool())
        .await
        .unwrap();
    let unchanged = model.read(&db, &query).await.unwrap();
    assert!(Arc::ptr_eq(&before, &unchanged));

    seed_core(&db, work, model_config, false).await;
    let reading: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_material_reading(reading_ref,unit_ref,content_public_ref,source_version,source_state,page_ordinal,
             producer_kind,rule_version,blocks,issues,source_location,publication)
         VALUES(gen_random_uuid(),$1,$2,$3,'present',1,'cloud_vision','synthetic','[]','[]','{}','automatic') RETURNING reading_ref",
    ).bind(unit).bind(work).bind(version.to_string()).fetch_one(db.pool()).await.unwrap();

    let while_refreshing = model.read_page(&db, &query).await.unwrap();
    assert!(Arc::ptr_eq(&before, &while_refreshing), "appended Core and unselected OCR preserve the prior page");
    let refreshed = model.read(&db, &query).await.unwrap();
    assert!(!Arc::ptr_eq(&before, &refreshed), "strict reads requalify the new source revision");
    assert_eq!(refreshed.scope["progress"]["understanding"]["available"], 1);

    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("UPDATE linggan_material_unit SET current_reading_ref=$2,revision=1 WHERE unit_ref=$1")
        .bind(unit).bind(reading).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_reading_selection(selection_ref,unit_ref,revision,event,source_version,source_state,reading_ref,page_ordinal,adoption,verification)
         VALUES(gen_random_uuid(),$1,1,'automatic',$2,'present',$3,1,'automatic','unchecked')",
    ).bind(unit).bind(version.to_string()).bind(reading).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let adopted = model.read_page(&db, &query).await.unwrap();
    assert!(!Arc::ptr_eq(&refreshed, &adopted), "selecting a reading invalidates the old source authority");

    sqlx::query(
        "INSERT INTO linggan_material_media_disposition_event(event_ref,slot_key,state,authority_ref,reason,effective_at)
         SELECT gen_random_uuid(),slot_key,'WITHDRAWN_OR_RESTRICTED','synthetic','synthetic restriction',scope_001_now()
         FROM linggan_material_unit WHERE unit_ref=$1",
    )
    .bind(unit)
    .execute(db.pool())
    .await
    .unwrap();
    let restricted = model.read_page(&db, &query).await.unwrap();
    assert!(adopted.works.iter().any(|item| item.work_ref == work));
    assert!(restricted.works.iter().all(|item| item.work_ref != work));
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, synthetic saved Core; no provider"]
async fn saved_core_drives_topic_queue_and_persisted_membership() {
    roundtrip(false).await;
    roundtrip(true).await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, frozen pre-upgrade queue fixture; no provider"]
async fn old_oversized_unsent_core_is_requeued_once_with_current_packet() {
    use super::super::topic_research_automation as topics;
    let (db, config) = support::setup("topic_old_packet_retry").await;
    configure_tasks_for_test(&db, config).await;
    topics::change(
        &db,
        &topics::Change {
            command_ref: Uuid::new_v4(),
            domain_ref: support::D,
            expected_revision: 0,
            enabled: true,
        },
    )
    .await
    .unwrap();
    async fn cores(db: &Database, config: Uuid, prefix: &str, count: usize) -> Vec<Uuid> {
        let mut works = Vec::new();
        for index in 0..count {
            let work = support::work(db, &format!("{prefix}-{index}"), "合成正文材料").await;
            seed_core(db, work, config, false).await;
            works.push(work);
        }
        works
    }
    async fn skip(db: &Database, count: i64) {
        sqlx::query("UPDATE linggan_ai_batch_item_control SET state='skipped',usable=false,
            failure_code='ai_input_limit_before_dispatch',finished_at=scope_001_now()-interval '2 minutes'
            WHERE item_ref IN (SELECT item_ref FROM linggan_ai_batch_item_control JOIN linggan_topic_research_stage USING(item_ref) JOIN linggan_topic_research_window USING(window_ref) JOIN linggan_topic_research_run USING(run_ref) WHERE state='pending' AND domain_ref=$2 ORDER BY item_ref LIMIT $1)")
            .bind(count).bind(support::D).execute(db.pool()).await.unwrap();
    }
    async fn windows(db: &Database, works: &[Uuid]) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM linggan_topic_research_window JOIN linggan_topic_research_run USING(run_ref) WHERE work_ref=ANY($1) AND domain_ref=$2",
        )
        .bind(works)
        .bind(support::D)
        .fetch_one(db.pool())
        .await
        .unwrap()
    }
    let old = cores(&db, config, "old-packet", 1).await;
    let mut cursor = None;
    assert_eq!(topics::tick(&db, &mut cursor).await.unwrap(), 1);
    skip(&db, 1).await;
    assert_eq!(topics::tick(&db, &mut cursor).await.unwrap(), 0,
        "the current packet was already tried");
    emulate_old_packet_format(&db, support::D).await;
    assert_eq!(topics::tick(&db, &mut cursor).await.unwrap(), 1);
    assert_eq!(windows(&db, &old).await, 2, "the prior packet gets one replacement");
    skip(&db, 1).await;
    assert_eq!(topics::tick(&db, &mut cursor).await.unwrap(), 0);

    // Fill all eight call slots with separate eligible cohorts before checking
    // recovery in the neighboring domain.
    let pending = cores(&db, config, "full-domain", 8).await;
    for work in pending {
        let core = sqlx::query_scalar(
            "SELECT request_ref FROM linggan_content_understanding_saved_core WHERE work_ref=$1",
        ).bind(work).fetch_one(db.pool()).await.unwrap();
        super::super::topic_research::start_with_kind(
            &db,
            &super::super::topic_research::Start {
                command_ref: Uuid::new_v4(), domain_ref: support::D, work_refs: vec![work],
            },
            super::super::batch_store::BatchKind::Automatic,
            Some(core),
        ).await.unwrap();
    }
    assert_open_domain_retries_with_full_neighbor(&db, old[0]).await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no provider"]
async fn automatic_author_retry_never_replaces_an_unavailable_core_with_an_older_one() {
    use super::super::topic_research_automation as topics;

    let (db, model) = support::setup("author_retry_exact_core").await;
    configure_tasks_for_test(&db, model).await;
    let work = support::work(&db, "exact-core-retry", "合成正文材料").await;
    let older = seed_core(&db, work, model, false).await;
    support::work_at(&db, "exact-core-retry", "新增合成标题", "合成正文材料", 10,
        "2026-11-11T00:00:00Z").await;
    let latest = seed_core(&db, work, model, false).await;
    topics::change(&db, &topics::Change {
        command_ref: Uuid::new_v4(), domain_ref: support::D, expected_revision: 0, enabled: true,
    }).await.unwrap();
    assert_eq!(topics::tick(&db, &mut None).await.unwrap(), 1);
    let (window, core): (Uuid, String) = sqlx::query_as(
        "SELECT window_ref,input_refs#>>'{coverage,coreRef}' FROM linggan_topic_research_window",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(core, latest.to_string());
    emulate_old_packet_format(&db, support::D).await;

    // Keep the saved identity visible to the SQL candidate scan while withholding
    // its source. The older Core still qualifies against the unchanged body.
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica").execute(&mut *tx).await.unwrap();
    sqlx::query(
        "UPDATE linggan_content_understanding_request
         SET input_manifest='{}',material_snapshot_identity=repeat('f',64) WHERE request_ref=$1",
    ).bind(latest).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "UPDATE linggan_content_understanding_result SET material_snapshot_identity=repeat('f',64)
         WHERE request_ref=$1",
    ).bind(latest).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "UPDATE linggan_ai_batch_item_control c SET state='skipped',usable=false,
           failure_code='ai_input_limit_before_dispatch',finished_at=scope_001_now()-interval '2 minutes'
         FROM linggan_topic_research_stage s WHERE s.item_ref=c.item_ref AND s.window_ref=$1",
    ).bind(window).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();

    let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(db.pool()).await.unwrap();
    let cards = core_cards_at(&db, support::D, work, &cutoff).await.unwrap();
    assert_eq!(cards.iter().map(|card| &card["analysisRef"]).collect::<Vec<_>>(), [&json!(older)]);
    let candidates: Vec<(Uuid, Uuid, Uuid, Uuid, Uuid)> = sqlx::query_as(topics::RETRY_CANDIDATES)
        .bind(window).bind(crate::topic_map_research_analysis::AUTHOR_ASSIGNMENT_METHOD)
        .bind(None::<Uuid>).bind(None::<Uuid>).bind(Some(support::D)).bind([work].as_slice())
        .fetch_all(db.pool()).await.unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(topics::tick(&db, &mut None).await.unwrap(), 0);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_topic_research_window")
        .fetch_one(db.pool()).await.unwrap();
    assert_eq!(count, 1);
}

// The first domain is at capacity with at least a full page of unprocessed old
// skips. A new domain must still receive its independently admissible retry.
async fn assert_open_domain_retries_with_full_neighbor(db: &Database, work: Uuid) {
    use super::super::topic_research_automation as topics;
    let domain = Uuid::parse_str("00000000-0000-4000-8000-000000000002").unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref)
        SELECT gen_random_uuid(),content_public_ref,$2,'primary','legacy_domain_migration',package_ref
        FROM linggan_material_domain_usage WHERE content_public_ref=$1 AND domain_ref=$3 LIMIT 1")
        .bind(work).bind(domain).bind(support::D).execute(db.pool()).await.unwrap();
    topics::change(
        db,
        &topics::Change {
            command_ref: Uuid::new_v4(),
            domain_ref: domain,
            expected_revision: 0,
            enabled: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(topics::tick(db, &mut None).await.unwrap(), 1);
    emulate_old_packet_format(db, domain).await;
    sqlx::query("UPDATE linggan_ai_batch_item_control c SET state='skipped',usable=false,failure_code='ai_input_limit_before_dispatch',finished_at=scope_001_now()-interval '2 minutes'
        FROM linggan_topic_research_stage s JOIN linggan_topic_research_window w USING(window_ref) JOIN linggan_topic_research_run r USING(run_ref)
        WHERE c.item_ref=s.item_ref AND r.domain_ref=$1").bind(domain).execute(db.pool()).await.unwrap();
    let domains: Vec<Uuid> = sqlx::query_scalar(topics::RETRY_CANDIDATES)
        .bind(None::<Uuid>)
        .bind(crate::topic_map_research_analysis::AUTHOR_ASSIGNMENT_METHOD)
        .bind(None::<Uuid>)
        .bind(None::<Uuid>)
        .bind(None::<Uuid>)
        .bind(None::<Vec<Uuid>>)
        .fetch_all(db.pool())
        .await
        .unwrap();
    assert_eq!(domains, [domain]);
    assert_eq!(topics::tick(db, &mut None).await.unwrap(), 1);
    let pending:i64=sqlx::query_scalar("SELECT count(*) FROM linggan_topic_research_run JOIN linggan_topic_research_window USING(run_ref) JOIN linggan_topic_research_stage USING(window_ref) JOIN linggan_ai_batch_item_control USING(item_ref) WHERE domain_ref=$1 AND state='pending'")
        .bind(domain).fetch_one(db.pool()).await.unwrap();
    assert_eq!(pending, 1);
}

// Recreate immutable pre-upgrade manifests inside the disposable PostgreSQL fixture.
async fn emulate_old_packet_format(db: &Database, domain: Uuid) {
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::query(
        "ALTER TABLE linggan_topic_research_window DISABLE TRIGGER topic_research_window_immutable",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE linggan_topic_research_window w SET input_refs=w.input_refs-'singlePassPacketVersion' FROM linggan_topic_research_run r WHERE w.run_ref=r.run_ref AND r.domain_ref=$1")
        .bind(domain).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "ALTER TABLE linggan_topic_research_window ENABLE TRIGGER topic_research_window_immutable",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, synthetic Core queue; no provider"]
async fn topic_candidates_reserve_progress_for_fresh_and_historical_cores() {
    let (db, model_config) = support::setup("topic_map_core_priority").await;
    let mut clock = db.pool().begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role='replica'")
        .execute(&mut *clock).await.unwrap();
    sqlx::query("UPDATE linggan_ai_task_config SET created_at='2019-01-01T00:00:00Z'
                 WHERE task_key='topic_work_research_points' AND origin='seed'")
        .execute(&mut *clock).await.unwrap();
    clock.commit().await.unwrap();
    configure_tasks_for_test(&db, model_config).await;
    use super::super::topic_research_automation as topics;
    topics::change(
        &db,
        &topics::Change {
            command_ref: Uuid::new_v4(),
            domain_ref: support::D,
            expected_revision: 0,
            enabled: true,
        },
    )
    .await
    .unwrap();
    for i in 1..=10u128 {
        let work = support::work(&db, &format!("history-{i}"), "合成历史正文").await;
        seed_core_at(
            &db,
            work,
            model_config,
            false,
            Uuid::from_u128(i),
            Some("2020-01-01T00:00:00Z"),
            1,
        )
        .await;
    }
    for i in 1..=5u128 {
        let work = support::work(&db, &format!("recent-{i}"), "合成近期正文").await;
        seed_core_at(&db, work, model_config, false, Uuid::from_u128(100 + i), None,1).await;
    }
    async fn candidates(db: &Database, positions: Value) -> Vec<(Uuid, u128)> {
        sqlx::query_as::<_, (Uuid, Uuid, Uuid, bool)>(include_str!(
            "../topic_research_automation/candidates.sql"
        ))
        .bind(positions)
        .bind(crate::topic_map_research_analysis::AUTHOR_ASSIGNMENT_METHOD)
        .bind(None::<Uuid>)
        .bind(None::<Vec<Uuid>>)
        .bind(None::<Uuid>)
        .bind(crate::topic_map_research_analysis::METHOD_VERSION)
        .fetch_all(db.pool())
        .await
        .unwrap()
        .into_iter()
        .map(|(domain, core, _, _)| (domain, core.as_u128()))
        .collect()
    }
    let first = candidates(&db, json!({})).await;
    assert_eq!(first.iter().map(|(_,core)| *core).collect::<Vec<_>>(),
        [101, 1, 102, 2, 103, 3, 104, 4]);

    let other = Uuid::parse_str("00000000-0000-4000-8000-000000000002").unwrap();
    topics::change(&db, &topics::Change {
        command_ref: Uuid::new_v4(), domain_ref: other, expected_revision: 0, enabled: true,
    }).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref)
         SELECT DISTINCT ON(content_public_ref) gen_random_uuid(),content_public_ref,$2,'primary','legacy_domain_migration',package_ref
         FROM linggan_material_domain_usage WHERE domain_ref=$1 AND use_kind='domain_research'",
    ).bind(support::D).bind(other).execute(db.pool()).await.unwrap();

    let first = candidates(&db, json!({})).await;
    assert!(first.contains(&(support::D,2)) && first.contains(&(other,2)));
    assert!(first.contains(&(support::D,102)) && first.contains(&(other,102)));
    // Simulate unsuccessful admissions. Scanning lower IDs in the other domain
    // must not skip the first domain's later eligible IDs or restart its prefix.
    let cursor = json!({
        (support::D.to_string()):{"recent":Uuid::from_u128(102),"historical":Uuid::from_u128(2)},
        (other.to_string()):{"recent":Uuid::from_u128(102),"historical":Uuid::from_u128(2)}
    });
    let second = candidates(&db,cursor).await;
    assert!(second.contains(&(support::D,3)) && second.contains(&(other,3)));
    assert!(second.contains(&(support::D,103)) && second.contains(&(other,103)));
    assert!(!second.contains(&(support::D,1)));

}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn automatic_l1_reconsiders_changed_material_without_retrying_identical_input() {
    let (db, original_config) = support::setup("l1_automatic_material_versions").await;
    let model_config = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_config(config_ref,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts,thinking_level) SELECT $1,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts,'high' FROM linggan_model_config WHERE config_ref=$2")
        .bind(model_config).bind(original_config).execute(db.pool()).await.unwrap();
    configure_tasks_for_test(&db, model_config).await;
    let work = support::work(&db, "dossier-note", "合成旧版本正文").await;
    change_automation(
        &db,
        &automation::Change {
            command_ref: Uuid::new_v4(),
            domain_ref: support::D,
            expected_revision: 0,
            enabled: true,
        },
    )
    .await
    .unwrap();
    let plan = preview(&db, support::D, work).await.unwrap();
    assert_eq!(plan["canStart"], true, "{}", plan["reasons"]);
    assert_eq!(automation_tick(&db, &mut None).await.unwrap(), 1);
    sqlx::query("UPDATE linggan_ai_batch_item_control SET state='failed',failure_code='ai_output_invalid',usable=false,finished_at=scope_001_now() WHERE item_ref=(SELECT item_ref FROM linggan_content_understanding_request WHERE work_ref=$1)")
        .bind(work).execute(db.pool()).await.unwrap();
    assert_eq!(automation_tick(&db, &mut None).await.unwrap(), 0);
    assert_eq!(support::work_at(&db, "dossier-note", "合成新版标题", "合成新版正文", 10, "2026-11-11T00:00:00Z").await, work);
    assert_eq!(automation_tick(&db, &mut None).await.unwrap(), 1);
    assert_eq!(automation_tick(&db, &mut None).await.unwrap(), 0);
    let versions: i64 = sqlx::query_scalar("SELECT count(DISTINCT material_snapshot_identity) FROM linggan_content_understanding_request WHERE work_ref=$1")
        .bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!(versions, 2);

    let with_saved_core = support::work(&db, "other-saved-note", "合成已完成的作者正文").await;
    let saved = seed_core(&db, with_saved_core, model_config, false).await;
    assert_eq!(automation_tick(&db, &mut None).await.unwrap(), 0);
    support::work_at(
        &db, "other-saved-note", "合成更正后的标题", "合成更正后的正文", 10, "2026-11-12T00:00:00Z",
    ).await;
    assert_eq!(automation_tick(&db, &mut None).await.unwrap(), 1);
    let still_saved: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_content_understanding_saved_core WHERE request_ref=$1 AND result IS NOT NULL)")
        .bind(saved).fetch_one(db.pool()).await.unwrap();
    assert!(still_saved);
}

pub(crate) async fn configure_tasks_for_test(db: &Database, model_config: Uuid) {
    // Seed selected configurations in this isolated fixture, not live settings.
    let settings: Vec<(String,Uuid)> = sqlx::query_as("SELECT task_key,current_config_ref FROM linggan_ai_task_setting WHERE task_key LIKE 'topic_research%' OR task_key='content_understanding'").fetch_all(db.pool()).await.unwrap();
    for (task, previous) in settings {
        let config = Uuid::new_v4();
        sqlx::query("INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,execution_contract,material_columns,budget_mode,origin,prompt_version_ref) SELECT $1,task_key,$2,execution_contract,material_columns,'unlimited','seed',prompt_version_ref FROM linggan_ai_task_config WHERE task_config_ref=$3")
            .bind(config).bind(model_config).bind(previous).execute(db.pool()).await.unwrap();
        sqlx::query("UPDATE linggan_ai_task_setting SET current_config_ref=$1,revision=revision+1 WHERE task_key=$2").bind(config).bind(task).execute(db.pool()).await.unwrap();
    }
    use crate::ai_foundation::control_store::{Actor, ChangeControl, ControlScope, change_control};
    for scope in [
        ControlScope::Global,
        ControlScope::Executor,
        ControlScope::Task(TASK),
    ]
    .into_iter()
    .chain(super::super::topic_research::CURRENT_TASKS.map(ControlScope::Task))
    {
        let revision =
            sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
                .bind(scope.key())
                .fetch_one(db.pool())
                .await
                .unwrap();
        change_control(
            &db,
            &ChangeControl {
                command_ref: Uuid::new_v4(),
                scope,
                expected_revision: revision,
                enabled: true,
                reason: "SYNTHETIC isolated fixture".into(),
            },
            Actor::Human,
        )
        .await
        .unwrap();
    }
    sqlx::query("INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,model_ref,config_ref,operation,request_hash,state,reserved_tokens,charged_tokens,result,finished_at) SELECT $1,m.connection_version_ref,m.model_ref,$2,'probe',$3,'succeeded',0,0,'{\"modelCallable\":true,\"synthetic\":true}',scope_001_now() FROM linggan_model_config c JOIN linggan_model_entry m USING(model_ref) WHERE c.config_ref=$2")
        .bind(Uuid::new_v4()).bind(model_config).bind("b".repeat(64)).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_model_egress_event(event_ref,endpoint_ref,task_key,material_class,allowed,actor_kind,reason) SELECT gen_random_uuid(),cap.endpoint_ref,t.task_key,'note_material',true,'human','SYNTHETIC isolated fixture, no network' FROM linggan_ai_task t CROSS JOIN linggan_model_config c JOIN linggan_model_capability cap USING(capability_ref) WHERE c.config_ref=$1 AND (t.task_key LIKE 'topic_research%' OR t.task_key='content_understanding')")
        .bind(model_config).execute(db.pool()).await.unwrap();
}

async fn roundtrip(image_only: bool) {
    let (db, model_config) = support::setup(&format!("tm_core_{}", Uuid::new_v4().simple())).await;
    let work = support::work(
        &db,
        "dossier-note",
        if image_only {
            ""
        } else {
            "合成作者内容：先摆出材料，再把作业拆成几个短步骤。"
        },
    )
    .await;
    // A Core eligible for a new topic run needs a readable, complete image set.
    support::dossier_fixture::acquired_image_source_with_bytes(&db, Some(vec![b'a'; 12])).await;
    configure_tasks_for_test(&db, model_config).await;
    let missing = super::super::topic_research::start(
        &db,
        &super::super::topic_research::Start {
            command_ref: Uuid::new_v4(),
            domain_ref: support::D,
            work_refs: vec![work],
        },
    )
    .await;
    assert!(
        matches!(missing, Err(FoundationError::AdmissionDenied(ref reasons)) if reasons.contains(&"content_understanding_required".into()))
    );
    let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(
        scope_coverage(&db, &[work], &cutoff).await.unwrap(),
        json!({"available":0,"missing":1,"stale":0,"unknown":0})
    );
    let reference = seed_core_at(&db, work, model_config, image_only, Uuid::new_v4(), None,
        if image_only {1} else {5}).await;
    let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let packet = source::load(&mut tx, support::D, work, &cutoff)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let ready = packet.coverage["materialReadiness"]["state"] == "ready";
    let coverage = scope_coverage(&db, &[work], &cutoff).await.unwrap();
    assert_eq!(coverage["available"], json!(usize::from(ready)));
    assert_eq!(coverage["stale"], json!(usize::from(!ready)));
    assert_eq!(coverage["missing"], 0);

    use crate::ai_foundation::topic_research_automation as automation;
    let run = if image_only {
        automation::tests::assert_first_queue(&db, support::D, work, reference).await
    } else {
        let receipt = super::super::topic_research::start(
            &db,
            &super::super::topic_research::Start {
                command_ref: Uuid::new_v4(),
                domain_ref: support::D,
                work_refs: vec![work],
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt.window_count, 1);
        assert_eq!(receipt.stage_count, 1);
        automation::tests::assert_manual_not_requeued(&db, support::D).await;
        receipt.run_ref
    };
    let window: Uuid =
        sqlx::query_scalar("SELECT window_ref FROM linggan_topic_research_window WHERE run_ref=$1")
            .bind(run)
            .fetch_one(db.pool())
            .await
            .unwrap();
    let input = super::super::topic_research::frozen(&db, window)
        .await
        .unwrap();
    assert_eq!(input.coverage["coreRef"], json!(reference));
    assert_eq!(input.comment_study, json!([]));
    let window = seed_legacy_author_window(&db, window, reference).await;
    support::seed_accepted_source_task(&db, window).await;
    if !image_only {
        let historical: i32 = sqlx::query_scalar("SELECT jsonb_array_length(output_json->'discussions') FROM linggan_topic_research_result WHERE window_ref=$1").bind(window).fetch_one(db.pool()).await.unwrap();
        assert_eq!(historical,2);
        assert_eq!(input.coverage["core"]["knowledgeUnits"].as_array().unwrap().len(),5);
    }

    let projected = support::projected_research(&db, work).await;
    assert!(
        !projected["output"]["discussions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let memberships: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_topic_map_unit_assignment")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(memberships > 0);
    let catalog = crate::topic_map_core::catalog(&db, support::D)
        .await
        .unwrap();
    let example = catalog
        .as_array()
        .unwrap()
        .iter()
        .find_map(|candidate| {
            candidate["supportExamples"]
                .as_array()
                .and_then(|items| items.first())
        })
        .expect("qualified catalog has a frozen definition-creation example");
    assert_eq!(example["coreRef"], json!(reference));
    assert_eq!(example["workRef"], json!(work));
    assert_eq!(
        example["evidence"][0]["field"],
        if image_only {
            "core_image_evidence"
        } else {
            "core_text_evidence"
        }
    );
    assert!(example["evidence"][0]["knowledgeUnits"].is_array());
    let saved = support::save_task_angle(&db, window, work, "core-saved-reopen").await;
    let reopened = crate::topic_map::read_saved_alternative(&db, support::D, saved)
        .await
        .unwrap();
    assert_ne!(reopened.source_state, "source_unavailable");
    assert!(reopened.fragments.iter().any(|f| f.field
        == if image_only {
            "core_image_evidence"
        } else {
            "core_text_evidence"
        }));
    let egress: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_model_egress_event WHERE material_class='comment_material'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(egress, 0);

    if !image_only {
        automation::definition_tests::assert_definition_repair(
            &db,
            support::D,
            window,
            model_config,
            false,
        )
        .await;
    }
    if image_only {
        // The first automation helper left this domain disabled. A new saved Core
        // stays idle until explicit enable, then queues exactly once.
        support::work_at(
            &db,
            "dossier-note",
            "合成更新标题",
            "",
            10,
            "2026-11-11T00:00:00Z",
        )
        .await;
        let cutoff: String = sqlx::query_scalar("SELECT scope_001_now()::text")
            .fetch_one(db.pool())
            .await
            .unwrap();
        // A compatible old Core remains readable; the replacement still has its own identity.
        assert_eq!(
            scope_coverage(&db, &[work], &cutoff).await.unwrap()["available"],
            1
        );
        let next = seed_core(&db, work, model_config, image_only).await;
        let mut cursor = None;
        assert_eq!(automation::tick(&db, &mut cursor).await.unwrap(), 0);
        let state = automation::read(&db, support::D).await.unwrap();
        automation::change(
            &db,
            &automation::Change {
                command_ref: Uuid::new_v4(),
                domain_ref: support::D,
                expected_revision: state.revision,
                enabled: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(automation::tick(&db, &mut cursor).await.unwrap(), 1);
        let newest: Value = sqlx::query_scalar("SELECT input_refs FROM linggan_topic_research_window WHERE input_refs#>>'{coverage,coreRef}'=$1").bind(next.to_string()).fetch_one(db.pool()).await.unwrap();
        assert_eq!(newest["coverage"]["coreRef"], json!(next));
        assert_eq!(automation::tick(&db, &mut cursor).await.unwrap(), 0);
        // Freezing the newer Core must not rewrite the existing saved selection.
        let old = crate::topic_map::read_saved_alternative(&db, support::D, saved)
            .await
            .unwrap();
        assert_ne!(old.source_state, "source_unavailable");
        let latest_window:Uuid=sqlx::query_scalar("SELECT window_ref FROM linggan_topic_research_window WHERE input_refs#>>'{coverage,coreRef}'=$1").bind(next.to_string()).fetch_one(db.pool()).await.unwrap();
        let latest_window = seed_legacy_author_window(&db, latest_window, next).await;
        support::seed_accepted_source_task(&db, latest_window).await;
        automation::definition_tests::assert_definition_repair(
            &db,
            support::D,
            latest_window,
            model_config,
            true,
        )
        .await;
    }
}

// A historical machine-created definition must point to a standalone v6
// window. New assignment units can use that definition without owning it.
async fn seed_legacy_author_window(db: &Database, v7_window: Uuid, core: Uuid) -> Uuid {
    use crate::topic_map_research;
    let row: (Uuid, Uuid, String) = sqlx::query_as(
        r#"SELECT w.work_ref,(r.configurations->>0)::uuid,
                to_char(r.knowledge_cutoff AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
         FROM linggan_topic_research_window w JOIN linggan_topic_research_run r USING(run_ref)
         WHERE w.window_ref=$1"#,
    ).bind(v7_window).fetch_one(db.pool()).await.unwrap();
    let (work, config, cutoff) = row;
    let (command_ref, run_ref, window_ref) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let mut command = Command::begin(db, command_ref, "synthetic_topic_v6", &json!({"core":core}))
        .await.unwrap();
    let inputs = topic_map_research::load_core_inputs_for_works_at_in(
        &mut command.tx, support::D, config, &[work], &cutoff, Some(core),
    ).await.unwrap();
    let source = topic_map_research::research_windows(&inputs[0]).remove(0);
    let mut manifest = topic_map_research::reference_manifest(&source);
    manifest["executionMode"] = json!("single_pass");
    sqlx::query("INSERT INTO linggan_topic_research_run
        (run_ref,command_ref,domain_ref,work_refs,knowledge_cutoff,configurations)
        VALUES($1,$2,$3,$4,$5::text::timestamptz,$6)")
        .bind(run_ref).bind(command_ref).bind(support::D).bind([work].as_slice())
        .bind(cutoff).bind(json!([config])).execute(&mut *command.tx).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_research_window
        (window_ref,run_ref,work_ref,input_hash,input_refs) VALUES($1,$2,$3,$4,$5)")
        .bind(window_ref).bind(run_ref).bind(work).bind(source.hash).bind(manifest)
        .execute(&mut *command.tx).await.unwrap();
    let task = TaskKey::TopicResearch;
    let items = [BatchInput {
        item_key: window_ref.to_string(),
        input: InputRef::TopicResearch {
            window_ref,
            stage_number: 0,
            collection_run_ref: None,
        },
    }];
    let batch = batch_store::insert_batch_records(
        &mut command.tx,
        command_ref,
        task,
        config,
        BatchKind::Automatic,
        &items,
        &batch_store::input_hash(task, &items, false).unwrap(),
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_topic_research_stage(item_ref,window_ref,stage_number)
         SELECT item_ref,$2,0 FROM linggan_ai_batch_item WHERE batch_ref=$1",
    )
    .bind(batch)
    .bind(window_ref)
    .execute(&mut *command.tx)
    .await
    .unwrap();
    command.finish(json!({"windowRef":window_ref})).await.unwrap();
    window_ref
}

pub(crate) async fn seed_core(
    db: &Database,
    work: Uuid,
    model_config: Uuid,
    image_only: bool,
) -> Uuid {
    seed_core_at(db, work, model_config, image_only, Uuid::new_v4(), None, 1).await
}

async fn seed_core_at(
    db: &Database,
    work: Uuid,
    model_config: Uuid,
    image_only: bool,
    reference: Uuid,
    created_at: Option<&str>,
    point_count: usize,
) -> Uuid {
    let mut command = Command::begin(
        &db,
        reference,
        "SYNTHETIC_CORE_FIXTURE",
        &json!({"work":work}),
    )
    .await
    .unwrap();
    let cutoff = linggan_evidence::research_dossier::cutoff_in(&mut command.tx, None)
        .await
        .unwrap();
    let packet = source::load(&mut command.tx, support::D, work, &cutoff)
        .await
        .unwrap();
    let evidence = if image_only {
        assert!(
            packet
                .snapshot
                .texts
                .iter()
                .all(|source| source.kind != "body")
        );
        json!({"text":[],"vision":[{"id":"e1","inputCitationId":packet.snapshot.images[0].citation_id,"modelQuote":null,"observation":"合成图片展示按短步骤组织作业","speakerRole":"author"}]})
    } else {
        let text = packet
            .snapshot
            .texts
            .iter()
            .find(|text| text.kind == "body")
            .unwrap();
        json!({"text":[{"id":"e1","inputCitationId":text.citation_id,"quote":text.text}],"vision":[]})
    };
    let images = if image_only {
        json!([{"inputCitationId":packet.snapshot.images[0].citation_id,"status":"used","summary":"合成步骤图","unitIds":["u1"],"evidenceRefs":["e1"]}])
    } else {
        json!([])
    };
    let mut draft = json!({"core":{"summary":{"text":"合成任务拆解方法","unitIds":["u1"]},"contentType":"practical_guide","mainTopicUnitId":"u1","knowledgeUnits":[{"id":"u1","unitType":"discussion","statement":"用短步骤组织作业","assertionKind":"author_claim","speakerRole":"author","evidenceRefs":["e1"]}],"candidateLabels":[]},"imageContributions":images,"evidenceCandidates":evidence});
    for index in 2..=point_count {
        let mut point = draft["core"]["knowledgeUnits"][0].clone();
        point["id"] = json!(format!("u{index}"));
        point["statement"] = json!(format!("合成材料中已保存的要点 {index}"));
        draft["core"]["knowledgeUnits"].as_array_mut().unwrap().push(point);
    }
    let accepted = contract::accept(
        draft,
        &packet.snapshot,
        &contract::Generation {
            analysis_ref: reference,
            skill_version_ref: "synthetic".into(),
            prompt_version_ref: "synthetic".into(),
            model_config_ref: model_config.to_string(),
            provider_returned_model: "synthetic-no-network".into(),
            created_at: cutoff.clone(),
        },
    )
    .unwrap();
    let (task_config, _) = configuration(&mut command.tx).await.unwrap();
    let inputs = vec![BatchInput {
        item_key: reference.to_string(),
        input: InputRef::ContentUnderstanding {
            collection_run_ref: None,
            request_ref: reference,
        },
    }];
    let batch = batch_store::insert_batch(
        &mut command.tx,
        reference,
        TASK,
        task_config,
        BatchKind::Interactive,
        &inputs,
        &batch_store::input_hash(TASK, &inputs, false).unwrap(),
    )
    .await
    .unwrap();
    let item: Uuid =
        sqlx::query_scalar("SELECT item_ref FROM linggan_ai_batch_item WHERE batch_ref=$1")
            .bind(batch)
            .fetch_one(&mut *command.tx)
            .await
            .unwrap();
    sqlx::query("INSERT INTO linggan_content_understanding_request(request_ref,command_ref,domain_ref,work_ref,material_snapshot_identity,method_version,knowledge_cutoff,input_hash,input_manifest,task_config_ref,batch_ref,item_ref) VALUES($1,$1,$2,$3,$4,$5,$6::timestamptz,$7,$8,$9,$10,$11)")
        .bind(reference).bind(support::D).bind(work).bind(&packet.snapshot.material_snapshot_identity).bind(METHOD).bind(&cutoff).bind(packet.hash()).bind(json!(packet)).bind(task_config).bind(batch).bind(item).execute(&mut *command.tx).await.unwrap();
    let invocation = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,model_ref,config_ref,operation,request_hash,state,reserved_tokens,charged_tokens,result,finished_at) SELECT $1,m.connection_version_ref,m.model_ref,$2,'analyze',$3,'succeeded',0,0,'{\"synthetic\":true}',scope_001_now() FROM linggan_model_config c JOIN linggan_model_entry m USING(model_ref) WHERE c.config_ref=$2")
        .bind(invocation).bind(model_config).bind(linggan_evidence::creator_discovery::hash(&reference.to_string())).execute(&mut *command.tx).await.unwrap();
    sqlx::query("INSERT INTO linggan_content_understanding_result(request_ref,work_ref,material_snapshot_identity,method_version,invocation_ref,result,created_at) VALUES($1,$2,$3,$4,$5,$6,COALESCE($7::timestamptz,scope_001_now()))")
        .bind(reference).bind(work).bind(&packet.snapshot.material_snapshot_identity).bind(METHOD).bind(invocation).bind(accepted).bind(created_at).execute(&mut *command.tx).await.unwrap();
    command.finish(json!({"seeded":reference})).await.unwrap();
    reference
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, synthetic saved Core revisions; no provider"]
async fn independent_research_points_distinguish_domains_and_core_revisions() {
    use crate::ai_foundation::{control_store, topic_research_automation as topics, topic_work_research_points as points};
    use control_store::{Actor, ChangeControl, ControlScope};

    let (db, model) = support::setup("topic_work_points_core_revision").await;
    configure_tasks_for_test(&db, model).await;
    let task_config = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,
                   execution_contract,material_columns,budget_mode,origin,prompt_version_ref)
         SELECT $1, cfg.task_key,$2,cfg.execution_contract,cfg.material_columns,'unlimited','seed',cfg.prompt_version_ref
         FROM linggan_ai_task_setting s JOIN linggan_ai_task_config cfg ON cfg.task_config_ref=s.current_config_ref
         WHERE s.task_key=$3",
    )
    .bind(task_config)
    .bind(model)
    .bind(points::TASK.as_str())
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query("UPDATE linggan_ai_task_setting SET current_config_ref=$1,revision=revision+1 WHERE task_key=$2")
        .bind(task_config).bind(points::TASK.as_str()).execute(db.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_model_egress_event(event_ref,endpoint_ref,task_key,material_class,allowed,actor_kind,reason)
         SELECT gen_random_uuid(),cap.endpoint_ref,$2,'note_material',true,'human','SYNTHETIC isolated fixture, no network'
         FROM linggan_model_config c JOIN linggan_model_capability cap USING(capability_ref) WHERE c.config_ref=$1",
    ).bind(model).bind(points::TASK.as_str()).execute(db.pool()).await.unwrap();
    for (task, enabled) in [(points::TASK, true), (crate::ai_foundation::TaskKey::TopicResearch, false)] {
        let scope = ControlScope::Task(task);
        let revision = sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
            .bind(scope.key()).fetch_one(db.pool()).await.unwrap();
        control_store::change_control(&db, &ChangeControl {
            command_ref: Uuid::new_v4(), scope, expected_revision: revision, enabled,
            reason: "SYNTHETIC isolated fixture".into(),
        }, Actor::Human).await.unwrap();
    }

    let work = support::work(&db, "research-points-current-core", "合成作品按短步骤拆任务。").await;
    let core = seed_core(&db, work, model, false).await;
    let old = support::work(&db, "research-points-old-core", "合成旧作品保留为待处理。").await;
    seed_core_at(&db, old, model, false, Uuid::new_v4(), Some("2026-08-30T00:00:00Z"), 1).await;
    let other = Uuid::parse_str("00000000-0000-4000-8000-000000000002").unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref)
         SELECT gen_random_uuid(),content_public_ref,$2,'primary','legacy_domain_migration',package_ref
         FROM linggan_material_domain_usage WHERE content_public_ref=$1 AND domain_ref=$3 LIMIT 1",
    ).bind(work).bind(other).bind(support::D).execute(db.pool()).await.unwrap();
    for domain in [support::D, other] {
        topics::change(&db, &topics::Change {
            command_ref: Uuid::new_v4(), domain_ref: domain, expected_revision: 0, enabled: true,
        }).await.unwrap();
    }

    let mut cursor = None;
    assert_eq!(topics::tick(&db, &mut cursor).await.unwrap(), 2);
    assert_eq!(topics::tick(&db, &mut cursor).await.unwrap(), 0);
    let query = serde_json::from_value(json!({"domainRef":support::D})).unwrap();
    let map = crate::topic_map::read_topic_map(&db, &query).await.unwrap();
    let historical = map.works.iter().find(|work| work.work_ref == old).unwrap();
    let status = historical.author_research_status.as_ref().unwrap();
    assert!(status.assignment_pending && status.research_points_pending);
    assert!(historical.research.is_none());
    let frozen: Vec<(Uuid, Uuid, Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT domain_ref,request_ref,item_ref,batch_ref,input_hash
         FROM linggan_topic_work_research_points_request
         WHERE core_request_ref=$1 AND core_revision_ref IS NULL ORDER BY domain_ref",
    ).bind(core).fetch_all(db.pool()).await.unwrap();
    assert_eq!(frozen.len(), 2);
    assert_ne!(frozen[0].4, frozen[1].4, "the same Core uses different domain context");
    assert!(!points::enqueue(&db, Uuid::new_v4(), &points::Source {
        domain_ref: support::D, work_ref: work, core_request_ref: core, core_revision_ref: None,
    }).await.unwrap());
    let mut tx = db.pool().begin().await.unwrap();
    for (domain, request, item, batch, _) in &frozen {
        let (_, packet) = points::frozen_in(&mut tx, *request, *item, *batch, false).await.unwrap();
        assert_eq!(packet.payload["input"]["domain"]["domainRef"], json!(domain));
        assert!(packet.payload["input"].get("definitions").is_none());
        assert!(packet.payload["input"].get("assignmentCriteria").is_none());
        let reply = json!({"s":[],"j":{"m":"unclear","s":[],"o":[],"p":"unknown","r":"合成材料未说明阶段","e":[]},"rm":[],"a":[],"p":[],"l":[]});
        assert!(packet.decode(&reply.to_string()).is_ok());
    }
    tx.commit().await.unwrap();

    let revision = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_content_understanding_core_revision
         (revision_ref,base_request_ref,source_request_ref,source_raw_output,source_failure,reviewed_draft,validator_revision,result)
         SELECT $1,request_ref,gen_random_uuid(),'SYNTHETIC','{}','SYNTHETIC',repeat('a',40),
                jsonb_set(jsonb_set(result,'{card,analysisRef}',to_jsonb($1::uuid::text)),
                          '{card,core,summary,text}',to_jsonb('合成修订后的研究要点来源'::text))
         FROM linggan_content_understanding_saved_core WHERE request_ref=$2",
    ).bind(revision).bind(core).execute(db.pool()).await.unwrap();
    assert_eq!(topics::tick(&db, &mut cursor).await.unwrap(), 2);
    let revised: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT request_ref,item_ref,batch_ref FROM linggan_topic_work_research_points_request
         WHERE core_request_ref=$1 AND core_revision_ref=$2 ORDER BY domain_ref",
    ).bind(core).bind(revision).fetch_all(db.pool()).await.unwrap();
    assert_eq!(revised.len(), 2);
    let mut tx = db.pool().begin().await.unwrap();
    let (_, request, item, batch, _) = &frozen[0];
    assert!(matches!(points::frozen_in(&mut tx, *request, *item, *batch, false).await, Err(FoundationError::AdmissionDenied(_))));
    let (request, item, batch) = revised[0];
    let (_, packet) = points::frozen_in(&mut tx, request, item, batch, false).await.unwrap();
    assert_eq!(packet.payload["input"]["workSummary"], "合成修订后的研究要点来源");
    assert!(points::frozen_in(&mut tx, request, item, batch, true).await.is_ok());
    tx.commit().await.unwrap();
    assert_eq!(topics::tick(&db, &mut cursor).await.unwrap(), 0);

    // New video evidence makes the old Core incomplete for a selected collection.
    let external = "research-points-current-core";
    support::fixture::submit_package(
        &db, "media_slots", json!({"contentExternalId":external}),
        json!({"kind":"media_slot","slotKey":"xhs:research-points-current-core:video:1",
            "observationRef":Uuid::new_v4(),"slot":{"role":"video","ordinal":1},
            "observation":{"externalUri":"https://media.example/research-points.mp4",
                "candidateUris":["https://media.example/research-points.mp4"],
                "observedAt":"2026-12-01T00:00:00Z"},
            "sourceObject":{"platform":"xhs","type":"content","externalId":external}}),
    ).await;
    let mut tx = db.pool().begin().await.unwrap();
    let cutoff = linggan_evidence::research_dossier::cutoff_in(&mut tx, None).await.unwrap();
    let current = source::load(&mut tx, support::D, work, &cutoff).await.unwrap();
    assert_eq!(current.coverage["materialReadiness"]["kind"], "video");
    let rejected = points::frozen_in(&mut tx, request, item, batch, true).await.err();
    assert!(matches!(
        &rejected,
        Some(FoundationError::AdmissionDenied(reasons)) if reasons == &["ai_source_unavailable"]
    ), "{rejected:?}");
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, synthetic saved author Cores; no provider"]
async fn author_v7_uses_one_pure_assignment_unit_for_two_works() {
    use crate::ai_foundation::{topic_research, topic_research_packet::assignment_unit};
    use crate::topic_map_research_analysis::AUTHOR_ASSIGNMENT_METHOD;

    let (db, model) = support::setup("topic_v7_two_author_works").await;
    configure_tasks_for_test(&db, model).await;
    let mut works = Vec::new();
    for external_id in ["research-points-first-work", "research-points-second-work"] {
        let work = support::work(&db, external_id, "合成作者示例：用短步骤组织任务。").await;
        seed_core(&db, work, model, false).await;
        works.push(work);
    }
    let receipt = topic_research::start(&db, &topic_research::Start {
        command_ref: Uuid::new_v4(),
        domain_ref: support::D,
        work_refs: works.clone(),
    }).await.unwrap();
    assert_eq!((receipt.window_count, receipt.stage_count), (2,1));

    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT w.window_ref,w.work_ref,unit.method_version
         FROM linggan_topic_research_window w
         JOIN linggan_topic_assignment_unit_window source USING(window_ref)
         JOIN linggan_topic_assignment_unit unit USING(unit_ref)
         WHERE w.run_ref=$1 AND unit.source_kind='author' ORDER BY source.position",
    ).bind(receipt.run_ref).fetch_all(db.pool()).await.unwrap();
    assert_eq!(rows.iter().map(|(_,work,_)| *work).collect::<Vec<_>>(), works);
    let mut tx = db.pool().begin().await.unwrap();
    let mut packets = Vec::new();
    for (window, _, method) in rows {
        assert_eq!(method, AUTHOR_ASSIGNMENT_METHOD);
        let input = topic_research::frozen_in(&mut tx, window).await.unwrap();
        assert_eq!(input.coverage["assignmentMethodVersion"], AUTHOR_ASSIGNMENT_METHOD);
        let packet = assignment_unit::source_packet(&mut tx, window, &input, &json!([])).await.unwrap();
        assert_eq!(packet.context["mode"], "author_assignment");
        assert_eq!(packet.schema["properties"]["research"], json!({"type":"null"}));
        assert!(packet.payload["input"].get("researchInstructions").is_none());
        packets.push((window, packet));
    }
    let request = assignment_unit::assemble(&packets).unwrap();
    assert_eq!(request.payload["input"]["sources"].as_array().unwrap().len(), 2);
    assert!(request.schema["properties"]["sources"]["items"]["properties"].get("research").is_none());
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, synthetic saved Cores; no provider"]
async fn reference_only_domain_is_excluded_from_topic_and_research_points_candidates() {
    use crate::ai_foundation::{
        control_store, topic_research_automation as topics, topic_work_research_points as points,
    };
    use control_store::{Actor, ChangeControl, ControlScope};

    let (db, model) = support::setup("topic_reference_only_excluded").await;
    configure_tasks_for_test(&db, model).await;
    let task_config = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,
                   execution_contract,material_columns,budget_mode,origin,prompt_version_ref)
         SELECT $1, cfg.task_key,$2,cfg.execution_contract,cfg.material_columns,'unlimited','seed',cfg.prompt_version_ref
         FROM linggan_ai_task_setting s JOIN linggan_ai_task_config cfg ON cfg.task_config_ref=s.current_config_ref
         WHERE s.task_key=$3",
    )
    .bind(task_config)
    .bind(model)
    .bind(points::TASK.as_str())
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE linggan_ai_task_setting SET current_config_ref=$1,revision=revision+1 WHERE task_key=$2",
    )
    .bind(task_config)
    .bind(points::TASK.as_str())
    .execute(db.pool())
    .await
    .unwrap();
    let scope = ControlScope::Task(points::TASK);
    let revision: i64 =
        sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
            .bind(scope.key())
            .fetch_one(db.pool())
            .await
            .unwrap();
    control_store::change_control(
        &db,
        &ChangeControl {
            command_ref: Uuid::new_v4(),
            scope,
            expected_revision: revision,
            enabled: true,
            reason: "SYNTHETIC isolated fixture".into(),
        },
        Actor::Human,
    )
    .await
    .unwrap();

    let work = support::work(&db, "reference-only-exclusion-work", "合成参考领域排除校验作品。").await;
    seed_core(&db, work, model, false).await;

    let ref_domain = Uuid::parse_str("00000000-0000-4000-8000-000000000002").unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref)
         SELECT gen_random_uuid(),content_public_ref,$2,'reference','legacy_domain_migration',package_ref
         FROM linggan_material_domain_usage WHERE content_public_ref=$1 AND domain_ref=$3 LIMIT 1",
    )
    .bind(work)
    .bind(ref_domain)
    .bind(support::D)
    .execute(db.pool())
    .await
    .unwrap();
    for domain in [support::D, ref_domain] {
        topics::change(
            &db,
            &topics::Change {
                command_ref: Uuid::new_v4(),
                domain_ref: domain,
                expected_revision: 0,
                enabled: true,
            },
        )
        .await
        .unwrap();
    }

    let topic_candidates: Vec<(Uuid, Uuid, Uuid, bool)> = sqlx::query_as(include_str!(
        "../topic_research_automation/candidates.sql"
    ))
    .bind(json!({}))
    .bind(crate::topic_map_research_analysis::AUTHOR_ASSIGNMENT_METHOD)
    .bind(None::<Uuid>)
    .bind(None::<Vec<Uuid>>)
    .bind(None::<Uuid>)
    .bind(crate::topic_map_research_analysis::METHOD_VERSION)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert!(
        topic_candidates.iter().any(|(d, _, w, _)| *d == support::D && *w == work),
        "primary domain must be eligible for topic candidates"
    );
    assert!(
        !topic_candidates.iter().any(|(d, _, _, _)| *d == ref_domain),
        "reference-only domain must be excluded from topic candidates"
    );

    let rp_candidates: Vec<(Uuid, Uuid, Uuid, Option<Uuid>, Uuid)> = sqlx::query_as(include_str!(
        "../topic_research_automation/research_points_candidates.sql"
    ))
    .bind(None::<Uuid>)
    .bind(None::<Vec<Uuid>>)
    .bind(points::METHOD)
    .bind(points::QUEUE_LIMIT)
    .bind(None::<Uuid>)
    .bind(None::<Uuid>)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert!(
        rp_candidates.iter().any(|(d, w, _, _, _)| *d == support::D && *w == work),
        "primary domain must be eligible for research points candidates"
    );
    assert!(
        !rp_candidates.iter().any(|(d, _, _, _, _)| *d == ref_domain),
        "reference-only domain must be excluded from research points candidates"
    );
}
