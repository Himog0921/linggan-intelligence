//! Deterministic saved material, not a provider call or a live filesystem.
use super::*;
use crate::ai_foundation::{TaskKey, batch_store::InputRef, store::Command};
use linggan_evidence::creator_discovery::{
    TopicPageMaterials, TopicPageUsage, load_topic_materials_with_dossiers_in,
};
#[allow(dead_code)]
#[path = "../../../tests/support/saved_source_fixture.rs"]
mod support;

async fn configure_tasks_for_test(db: &Database, model_config: Uuid) {
    let settings: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT task_key,current_config_ref FROM linggan_ai_task_setting WHERE task_key LIKE 'topic_research%' OR task_key='content_understanding'",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    for (task, previous) in settings {
        let config = Uuid::new_v4();
        sqlx::query("INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,execution_contract,material_columns,budget_mode,origin,prompt_version_ref) SELECT $1,task_key,$2,execution_contract,material_columns,'unlimited','seed',prompt_version_ref FROM linggan_ai_task_config WHERE task_config_ref=$3")
            .bind(config).bind(model_config).bind(previous).execute(db.pool()).await.unwrap();
        sqlx::query("UPDATE linggan_ai_task_setting SET current_config_ref=$1,revision=revision+1 WHERE task_key=$2")
            .bind(config).bind(task).execute(db.pool()).await.unwrap();
    }
    use crate::ai_foundation::control_store::{Actor, ChangeControl, ControlScope, change_control};
    for scope in [
        ControlScope::Global,
        ControlScope::Executor,
        ControlScope::Task(TaskKey::TopicResearch),
    ] {
        let revision =
            sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
                .bind(scope.key())
                .fetch_one(db.pool())
                .await
                .unwrap();
        change_control(
            db,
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

async fn seed_core(db: &Database, work: Uuid, model_config: Uuid) -> Uuid {
    let reference = Uuid::new_v4();
    let mut command = Command::begin(
        db,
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
    let text = packet
        .snapshot
        .texts
        .iter()
        .find(|text| text.kind == "body")
        .unwrap();
    let draft = json!({"core":{"summary":{"text":"合成任务拆解方法","unitIds":["u1"]},"contentType":"practical_guide","mainTopicUnitId":"u1","knowledgeUnits":[{"id":"u1","unitType":"discussion","statement":"用短步骤组织作业","assertionKind":"author_claim","speakerRole":"author","evidenceRefs":["e1"]}],"candidateLabels":[]},"imageContributions":[],"evidenceCandidates":{"text":[{"id":"e1","inputCitationId":text.citation_id,"quote":text.text}],"vision":[]}});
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
    )
    .bind(batch)
    .bind(task_config)
    .bind(packet.hash())
    .bind(reference)
    .execute(&mut *command.tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
         VALUES($1,$2,0,$3,$4)",
    )
    .bind(item)
    .bind(batch)
    .bind(reference.to_string())
    .bind(json!(InputRef::ContentUnderstanding {
        request_ref: reference,
        collection_run_ref: None,
    }))
    .execute(&mut *command.tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_content_understanding_request(request_ref,command_ref,domain_ref,work_ref,material_snapshot_identity,method_version,knowledge_cutoff,input_hash,input_manifest,task_config_ref,batch_ref,item_ref) VALUES($1,$1,$2,$3,$4,$5,$6::timestamptz,$7,$8,$9,$10,$11)")
        .bind(reference).bind(support::D).bind(work).bind(&packet.snapshot.material_snapshot_identity).bind(METHOD).bind(&cutoff).bind(packet.hash()).bind(json!(packet)).bind(task_config).bind(batch).bind(item).execute(&mut *command.tx).await.unwrap();
    let invocation = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,model_ref,config_ref,operation,request_hash,state,reserved_tokens,charged_tokens,result,finished_at) SELECT $1,m.connection_version_ref,m.model_ref,$2,'analyze',$3,'succeeded',0,0,'{\"synthetic\":true}',scope_001_now() FROM linggan_model_config c JOIN linggan_model_entry m USING(model_ref) WHERE c.config_ref=$2")
        .bind(invocation).bind(model_config).bind(linggan_evidence::creator_discovery::hash(&reference.to_string())).execute(&mut *command.tx).await.unwrap();
    sqlx::query("INSERT INTO linggan_content_understanding_result(request_ref,work_ref,material_snapshot_identity,method_version,invocation_ref,result,created_at) VALUES($1,$2,$3,$4,$5,$6,scope_001_now())")
        .bind(reference).bind(work).bind(&packet.snapshot.material_snapshot_identity).bind(METHOD).bind(invocation).bind(accepted).execute(&mut *command.tx).await.unwrap();
    command.finish(json!({"seeded":reference})).await.unwrap();
    reference
}

#[tokio::test]
#[ignore = "requires disposable synthetic PostgreSQL and owned local media directory"]
async fn topic_core_reuse_respects_material_source_and_cutoff() {
    let (db, model) = support::setup("topic_core_reuse").await;
    let work = support::work(&db, "dossier-note", "合成正文，历史材料资格验证。").await;
    let (_, original, _) =
        support::dossier_fixture::acquired_image_source_with_bytes(&db, Some(vec![b'a'; 12])).await;
    configure_tasks_for_test(&db, model).await;
    let request = seed_core(&db, work, model).await;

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
