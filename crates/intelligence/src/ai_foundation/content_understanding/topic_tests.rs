//! Saved L1 → real topic queue → accepted synthetic resolution → production read.
//! Provider output is explicitly seeded; no model network request is made.
use super::*;
use crate::ai_foundation::{TaskKey, batch_store::InputRef, store::Command};
const TASK: TaskKey = TaskKey::ContentUnderstanding;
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
        ControlScope::Task(TaskKey::TopicResearch),
    ]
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
    let batch = Uuid::new_v4();
    let item = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
         VALUES($1,'content_understanding',$2,'interactive',$3,1,$4)",
    ).bind(batch).bind(task_config).bind(packet.hash()).bind(reference).execute(&mut *command.tx).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
         VALUES($1,$2,0,$3,$4)",
    ).bind(item).bind(batch).bind(reference.to_string())
        .bind(json!(InputRef::ContentUnderstanding { request_ref: reference, collection_run_ref: None }))
        .execute(&mut *command.tx).await.unwrap();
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
