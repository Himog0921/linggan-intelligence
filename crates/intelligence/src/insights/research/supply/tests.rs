//! Original queue and real SDK against a synthetic, loopback-only endpoint.
use crate::ai_foundation::{
    comment_understanding::comment_fixture::dossier_fixture as dossier, content_endpoint as wire,
    writing_fixture as setup,
};
#[path = "../../../../tests/support/content_understanding_fixture.rs"]
mod l1_setup;

use super::*;
use crate::{
    ai_foundation::{
        TaskKey,
        batch_store::BatchKind,
        capability::ModelLimits,
        content_understanding::{
            self as owner, GenerateDeep, Receipt, generate_deep::generate_deep_with_kind,
        },
        control::BudgetPolicy,
        control_store::ControlScope,
        executor::{ExecutorSession, service},
        prompt::{self, ActivatePrompt, SavePrompt},
        provider_store::MaterialClass,
        skill_binding::{SwitchSkill, switch_skill},
        skill_package::{Encoding, SkillPackage, UploadFile},
        skill_store::{ImportSkill, import_skill},
        task_config::{ModelSelection, SaveTaskConfig, TaskConfigReceipt, save_task_config},
    },
    model_secrets::SyntheticModelSecrets,
    model_worker_drain::ModelWorkerDrain,
    pi_adapter::PiAdapter,
};
use shared_supply::SubQuestion;
use std::{path::PathBuf, sync::Arc, time::Duration};

const BODY: &str = "合成说明🙂：先摆出材料，再按步骤核对；只用于流程测试。";

#[tokio::test]
#[ignore = "owned PostgreSQL and synthetic loopback SDK"]
async fn automatic_deep_uses_the_original_admission_and_reuses_a_published_subset() {
    let db =
        dossier::fixture::proof_database(&format!("p13_deep_{}", Uuid::new_v4().simple())).await;
    crate::insights::advance(&db, None).await.unwrap();
    let endpoint = wire::Endpoint::start().await;
    let adapter = PiAdapter::configured_with_test_command(
        std::env::var_os("AI_FOUNDATION_PROOF_NODE")
            .expect("owned Node")
            .into(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/pi-adapter/src/adapter.mjs"),
    );
    let mut session = ExecutorSession::acquire(&db, "p13-deep-probe", 4)
        .await
        .unwrap();
    let model = setup::prepare_with_actual_probe(&db, &endpoint.url, &session, &adapter).await;
    let l1_config = l1_setup::configure_high(&db, &model).await;
    bind_candidate(&db, &adapter, "construction").await;
    let capability: Uuid = sqlx::query_scalar(
        "SELECT m.capability_ref FROM linggan_ai_task_config c JOIN linggan_model_config m
         ON m.config_ref=c.model_config_ref WHERE c.task_config_ref=$1",
    )
    .bind(l1_config)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let deep = configure(&db, model.model, capability, "high", 28_672).await;
    setup::enable(&db, ControlScope::Task(TaskKey::ContentUnderstandingDeep)).await;
    setup::allow(
        &db,
        model.endpoint,
        TaskKey::ContentUnderstandingDeep,
        MaterialClass::NoteMaterial,
    )
    .await;
    session.request_drain().await.unwrap();
    session.complete_drain().await.unwrap();
    drop(session);
    let drain = ModelWorkerDrain::new();
    let service = tokio::spawn(service::run(
        db.clone(),
        "p13-deep-loopback",
        4,
        Arc::new(SyntheticModelSecrets),
        adapter.clone(),
        drain.clone(),
    ));

    let (work, core) = start_core_fixture(&db, l1_config).await;
    assert_eq!(settled(&db, &core).await.0, "succeeded");

    let (questions, body_deep) =
        prove_deep_admission(&db, work, &core, &deep, model.model, capability, &adapter).await;
    {
        let requests = endpoint.requests.lock().unwrap();
        let calls: Vec<_> = requests
            .iter()
            .filter_map(|request| {
                let prompt = wire::text(request, "user");
                prompt.contains("\"subQuestions\"").then_some(prompt)
            })
            .collect();
        assert_eq!(calls.len(), 3);
        assert!(calls[0].find("resultSchema") < calls[0].find("materials"));
        assert!(calls[0].find("materials") < calls[0].find("subQuestions"));
    }
    let cover = reviewed_core_and_late_media(&db, work, &core, &questions[1]).await;
    finish_late_cover(
        &db,
        work,
        (cover, body_deep),
        &model,
        capability,
        &adapter,
        &endpoint,
    )
    .await;
    drain.request();
    service.await.unwrap().unwrap();
    endpoint.finish().await;
}

async fn start_core_fixture(db: &Database, l1_config: Uuid) -> (Uuid, Receipt) {
    let package = dossier::fixture::submit_package(db, "content_detail",
        json!({"contentExternalId":"dossier-note"}), json!({
            "kind":"content_detail",
            "sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},
            "payload":{"title":"合成底稿验收","bodyText":BODY,"authorId":"synthetic-author","likedCount":0}
        }),
    ).await;
    let work = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id='dossier-note'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    dossier::register_research_use(db, work, package).await;
    let preview = owner::preview(db, dossier::DOMAIN, work).await.unwrap();
    let core = owner::start(
        db,
        &owner::Start {
            command_ref: Uuid::new_v4(),
            domain_ref: dossier::DOMAIN,
            work_ref: work,
            knowledge_cutoff: preview["knowledgeCutoff"].as_str().unwrap().into(),
            input_hash: preview["inputHash"].as_str().unwrap().into(),
            task_config_ref: l1_config,
            task_revision: preview["taskRevision"].as_i64().unwrap(),
        },
    )
    .await
    .unwrap();
    (work, core)
}

async fn prove_deep_admission(
    db: &Database,
    work: Uuid,
    core: &Receipt,
    deep: &TaskConfigReceipt,
    model: Uuid,
    capability: Uuid,
    adapter: &PiAdapter,
) -> (Vec<SubQuestion>, Uuid) {
    let questions = shared_supply::default_sub_questions("content_design").unwrap();
    let build = |config: &TaskConfigReceipt, mode: &str, choice: Vec<SubQuestion>| GenerateDeep {
        command_ref: Uuid::new_v4(),
        domain_ref: dossier::DOMAIN,
        work_ref: work,
        core_ref: core.request_ref,
        research_mode: mode.into(),
        base_mode: None,
        sub_questions: choice,
        task_config_ref: config.task_config_ref,
        task_revision: config.revision,
    };
    let large = build(deep, "content_design", questions[1..].to_vec());
    let started = generate_deep_with_kind(db, &large, BatchKind::Automatic)
        .await
        .unwrap();
    assert!(!started.reused);
    let kind: String = sqlx::query_scalar("SELECT kind FROM linggan_ai_batch WHERE batch_ref=$1")
        .bind(started.batch_ref)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(kind, "automatic");
    assert_eq!(settled(db, &started).await.0, "succeeded");
    let statuses: Value = sqlx::query_scalar(
        "SELECT sub_question_status FROM linggan_content_understanding_deep WHERE analysis_ref=$1",
    )
    .bind(started.request_ref)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(statuses[0]["status"], "answered");
    assert_ne!(statuses[1]["status"], "answered");
    let replay = generate_deep_with_kind(db, &large, BatchKind::Automatic)
        .await
        .unwrap();
    assert_eq!(replay.request_ref, started.request_ref);

    // The model settings can change without changing the accepted answer or its original invocation.
    let adjusted = configure(db, model, capability, "high", 27_000).await;
    let reused = generate_deep_with_kind(
        db,
        &build(&adjusted, "content_design", vec![questions[1].clone()]),
        BatchKind::Automatic,
    )
    .await
    .unwrap();
    assert!(reused.reused);
    assert_eq!(reused.request_ref, started.request_ref);
    assert!(matches!(generate_deep_with_kind(
        db, &build(&adjusted, "content_design", vec![questions[2].clone()]), BatchKind::Automatic,
    ).await, Err(FoundationError::AdmissionDenied(reasons))
        if reasons == ["automatic_deep_questions_already_attempted"]));

    assert_distinct_deep_inputs(
        db, adapter, &build, &questions, &adjusted, model, capability,
    )
    .await;
    let source_compatible = configure(db, model, capability, "high", 26_000).await;
    let still_reused = generate_deep_with_kind(
        db,
        &build(
            &source_compatible,
            "content_design",
            vec![questions[1].clone()],
        ),
        BatchKind::Automatic,
    )
    .await
    .unwrap();
    assert_eq!(still_reused.request_ref, started.request_ref);
    let off = configure(db, model, capability, "off", 27_000).await;
    assert!(matches!(generate_deep_with_kind(
        db, &build(&off, "content_design", vec![questions[0].clone()]), BatchKind::Automatic,
    ).await, Err(FoundationError::AdmissionDenied(reasons))
        if reasons == ["content_understanding_requires_high"]));
    assert_eq!(sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM linggan_model_invocation WHERE task_key='content_understanding_deep'",
    ).fetch_one(db.pool()).await.unwrap(), 3);

    (questions, started.request_ref)
}

async fn assert_distinct_deep_inputs(
    db: &Database,
    adapter: &PiAdapter,
    build: impl Fn(&TaskConfigReceipt, &str, Vec<SubQuestion>) -> GenerateDeep,
    questions: &[SubQuestion],
    adjusted: &TaskConfigReceipt,
    model: Uuid,
    capability: Uuid,
) {
    // An equal identifier with different question text and a different mode are distinct.
    for (mode, question) in [
        (
            "content_design",
            SubQuestion {
                id: questions[1].id.clone(),
                text: "合成无效引用".into(),
            },
        ),
        ("content_value", questions[1].clone()),
    ] {
        let mode_config = if mode == "content_value" {
            bind_candidate(db, adapter, "value").await;
            Some(configure(db, model, capability, "high", 27_000).await)
        } else {
            None
        };
        let sent = generate_deep_with_kind(
            db,
            &build(
                mode_config.as_ref().unwrap_or(adjusted),
                mode,
                vec![question],
            ),
            BatchKind::Automatic,
        )
        .await
        .unwrap();
        assert!(!sent.reused);
        let (state, failure) = settled(db, &sent).await;
        if mode == "content_design" {
            assert_eq!(state, "failed");
            assert!(failure.is_some());
            assert!(!sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM linggan_content_understanding_deep WHERE analysis_ref=$1)",
            ).bind(sent.request_ref).fetch_one(db.pool()).await.unwrap());
        } else {
            assert_eq!(state, "succeeded");
        }
    }
}

async fn reviewed_core_and_late_media(
    db: &Database,
    work: Uuid,
    base: &Receipt,
    query: &SubQuestion,
) -> Uuid {
    let mut tx = db.pool().begin().await.unwrap();
    let packet = shared_supply::packet(&mut tx, dossier::DOMAIN, work)
        .await
        .unwrap()
        .unwrap();
    let CoreLookup::Published(saved) = shared_supply::core(&mut tx, dossier::DOMAIN, &packet)
        .await
        .unwrap()
    else {
        panic!("fixture publishes the original Core");
    };
    assert_eq!(saved.result(), base.request_ref);
    assert_eq!(saved.basis, json!({"kind":"base"}));
    let (historical, _) = shared_supply::historical_deep(
        &mut tx,
        dossier::DOMAIN,
        work,
        Some(&saved),
        &DeepRequest {
            mode: "content_design",
            base_mode: None,
            questions: std::slice::from_ref(query),
        },
        false,
    )
    .await
    .unwrap();
    let [compatible] = historical.as_slice() else {
        panic!("reuse the earlier matching answer despite newer results for other questions");
    };
    assert!(compatible.exact_basis);
    assert_eq!(compatible.core_result, saved.result());
    assert_eq!(compatible.supply.status(query), Some("answered"));

    tx.commit().await.unwrap();

    let review = publish_fixture_core_review(db, base.request_ref, packet.snapshot).await;

    let mut tx = db.pool().begin().await.unwrap();
    let packet = shared_supply::packet(&mut tx, dossier::DOMAIN, work)
        .await
        .unwrap()
        .unwrap();
    let CoreLookup::Published(saved) = shared_supply::core(&mut tx, dossier::DOMAIN, &packet)
        .await
        .unwrap()
    else {
        panic!("authorized current Core remains available");
    };
    assert_eq!(saved.result(), review);
    assert_eq!(saved.attempt.request, base.request_ref);
    let (_, old_deep) = shared_supply::deep_results(
        &mut tx,
        dossier::DOMAIN,
        &packet,
        &saved,
        &DeepRequest {
            mode: "content_design",
            base_mode: None,
            questions: std::slice::from_ref(query),
        },
    )
    .await
    .unwrap();
    assert!(
        old_deep.is_empty(),
        "an earlier Core judgment is a different basis"
    );
    tx.commit().await.unwrap();

    let cover = acquire_cover(db).await;
    let mut tx = db.pool().begin().await.unwrap();
    let with_image = shared_supply::packet(&mut tx, dossier::DOMAIN, work)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(
        with_image.snapshot.material_snapshot_identity,
        packet.snapshot.material_snapshot_identity
    );
    assert!(matches!(
        shared_supply::core(&mut tx, dossier::DOMAIN, &with_image)
            .await
            .unwrap(),
        CoreLookup::Missing {
            snapshot_changed: true
        }
    ));
    cover
}

async fn publish_fixture_core_review(
    db: &Database,
    base: Uuid,
    snapshot: crate::content_understanding::Snapshot,
) -> Uuid {
    use crate::content_understanding::{Generation, model_draft};
    let material = model_draft::material(&snapshot);
    let text = material["texts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|text| text["kind"] == "body")
        .unwrap();
    let reviewed = json!({
        "core":{
            "summary":{"text":"审校保留原作核对步骤。","unitIds":["u2","u3"]},
            "contentType":"practical_guide","mainTopicUnitId":"u2",
            "knowledgeUnits":[
                {"id":"u2","unitType":"discussion","statement":"原作讨论核对步骤。","assertionKind":"observation","speakerRole":"author","evidenceRefs":["ev1"]},
                {"id":"u3","unitType":"provision","statement":"先摆出材料，再按步骤核对。","assertionKind":"author_claim","speakerRole":"author","evidenceRefs":["ev1"]}
            ],"candidateLabels":[]
        },"imageContributions":[],
        "evidenceCandidates":{"text":[{"id":"ev1","inputCitationId":text["citationId"],"quote":"先摆出材料，再按步骤核对"}],"vision":[]}
    });
    let invalid = json!({});
    let validation = model_draft::accept_model_draft(
        invalid.clone(),
        &snapshot,
        &Generation {
            analysis_ref: base,
            skill_version_ref: "none".into(),
            prompt_version_ref: "offline-reviewed".into(),
            model_config_ref: "offline-reviewed".into(),
            provider_returned_model: "synthetic-writing".into(),
            created_at: snapshot.material_as_of.clone(),
        },
    )
    .unwrap_err();
    let rejected = Uuid::new_v4();
    let review = owner::publish_reviewed_core(db, &owner::ReviewedCore {
        base_request_ref: base,
        source_request_ref: rejected,
        source_snapshot: snapshot,
        source_raw_output: invalid.to_string(),
        source_failure: json!({
            "requestRef":rejected,"requestReceipt":{"requestRef":rejected},
            "state":"failed","failureCode":"ai_output_invalid","draftProtocol":model_draft::PROTOCOL,
            "validationCode":validation,
            "diagnostic":{"requestSent":true,"terminalReceived":true,"finishReason":"stop",
                           "providerReturnedModel":"synthetic-writing"}
        }),
        reviewed_draft: reviewed.to_string(),
        validator_revision: "a".repeat(40),
    }, true).await.unwrap();

    review.revision_ref
}

async fn acquire_cover(db: &Database) -> Uuid {
    use base64::Engine as _;
    let observation = Uuid::new_v4();
    dossier::fixture::submit_custom_package(db, "xhs", &["media_slots"],
        json!({"contentExternalId":"dossier-note"}), "media_slots", "xhs",
        json!({"target":{"contentExternalId":"dossier-note"},"layers":[dossier::fixture::coverage_layer("media_slots",1)]}),
        vec![json!({
            "kind":"media_slot","slotKey":"xhs:dossier-note:cover:1","observationRef":observation,
            "slot":{"role":"cover","ordinal":1},
            "observation":{"externalUri":"https://media.example/p13-cover.png",
                "candidateUris":["https://media.example/p13-cover.png"],"observedAt":"2026-10-14T00:00:00Z"},
            "sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"}
        })],
    ).await;
    let mut png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap();
    png.extend_from_slice(b"isolated-p13-cover");
    let hash = linggan_evidence::ocr_source::content_hash(&png);
    let key = format!("blobs/{hash}.png");
    let root =
        PathBuf::from(std::env::var_os("LINGGAN_LOCAL_MEDIA_ROOT").expect("owned media root"));
    let path = root.join(&key);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, &png).unwrap();
    linggan_evidence::admit_media_blob(db, observation, &hash, "image/png", png.len() as i64, &key)
        .await
        .unwrap();
    sqlx::query_scalar(
        "SELECT m.materialization_ref FROM linggan_media_materialization m
         JOIN linggan_media_download_attempt a USING(download_attempt_ref) WHERE a.media_observation_ref=$1",
    ).bind(observation).fetch_one(db.pool()).await.unwrap()
}

async fn finish_late_cover(
    db: &Database,
    work: Uuid,
    (cover, body_deep): (Uuid, Uuid),
    model: &setup::Configured,
    capability: Uuid,
    adapter: &PiAdapter,
    endpoint: &wire::Endpoint,
) {
    use std::sync::atomic::Ordering;

    let preview = owner::preview(db, dossier::DOMAIN, work).await.unwrap();
    assert_eq!(preview["imageCount"], 1);
    let rebased = owner::Start {
        command_ref: Uuid::new_v4(),
        domain_ref: dossier::DOMAIN,
        work_ref: work,
        knowledge_cutoff: preview["knowledgeCutoff"].as_str().unwrap().into(),
        input_hash: preview["inputHash"].as_str().unwrap().into(),
        task_config_ref: serde_json::from_value(preview["taskConfigRef"].clone()).unwrap(),
        task_revision: preview["taskRevision"].as_i64().unwrap(),
    };
    endpoint.hold_response.store(true, Ordering::SeqCst);
    let current_core = owner::start(db, &rebased).await.unwrap();
    assert!(!current_core.reused);
    let subscribed = owner::start(
        db,
        &owner::Start {
            command_ref: Uuid::new_v4(),
            ..rebased
        },
    )
    .await
    .unwrap();
    assert!(subscribed.reused);
    assert_eq!(subscribed.request_ref, current_core.request_ref);
    let requests = check_cover_subscriptions(db, work, &current_core, endpoint).await;

    bind_candidate(db, adapter, "construction").await;
    let cfg = configure(db, model.model, capability, "high", 27_000).await;
    let question = recipe::cover_question();
    let result = generate_deep_with_kind(
        db,
        &GenerateDeep {
            command_ref: Uuid::new_v4(),
            domain_ref: dossier::DOMAIN,
            work_ref: work,
            core_ref: current_core.request_ref,
            research_mode: question.mode.into(),
            base_mode: None,
            sub_questions: vec![question.value],
            task_config_ref: cfg.task_config_ref,
            task_revision: cfg.revision,
        },
        BatchKind::Automatic,
    )
    .await
    .unwrap();
    assert_eq!(settled(db, &result).await.0, "succeeded");

    let proof = check_cover_projection(db, &requests, cover, body_deep, result.request_ref).await;
    check_cover_withdrawal(db, &requests, cover, current_core.request_ref, proof).await;
}

struct CoverRequests {
    viewer: crate::insights::discovery::Viewer,
    profile: Uuid,
    nomination: Uuid,
    cancelled: Uuid,
}

async fn check_cover_subscriptions(
    db: &Database,
    work: Uuid,
    current_core: &Receipt,
    endpoint: &wire::Endpoint,
) -> CoverRequests {
    use crate::insights::research::schedule;
    use std::sync::atomic::Ordering;
    let (requests, other) = open_cover_requests(db, work).await;
    let (nomination, cancelled) = (requests.nomination, requests.cancelled);
    dossier::fixture::submit_package(db, "comments", json!({"contentExternalId":"dossier-note"}),
        json!({"kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},
        "payload":{"commentId":"b62-independent","noteId":"dossier-note",
            "text":"口述到第三步，写作业时连第一行都没落笔","authorId":"synthetic-reader"}}),
    ).await;
    for _ in 0..3 {
        schedule::tick(db, Some(dossier::DOMAIN)).await.unwrap();
    }
    let joined: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT b.item_ref FROM insights_research_binding b
         JOIN insights_research_demand d USING(need_ref)
         WHERE d.request_ref=ANY($1) AND d.state='active' AND b.producer_kind='core' AND b.disposition='shared'
           AND b.supplier_request_ref=$2",
    ).bind([nomination, cancelled]).bind(current_core.request_ref).fetch_all(db.pool()).await.unwrap();
    assert_eq!(joined, [current_core.item_ref]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM insights_research_need
         WHERE lane='B' AND target_key='b62-independent' AND state='handed_off'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_model_invocation WHERE task_key='comment_understanding'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap(),
        0
    );
    assert_eq!(sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM insights_research_request WHERE request_ref=ANY($1) AND status='pending'",
    ).bind([nomination, cancelled]).fetch_one(db.pool()).await.unwrap(), 2);
    assert!(other.cancel(cancelled).await.unwrap().is_some());
    endpoint.hold_response.store(false, Ordering::SeqCst);
    assert_eq!(settled(db, current_core).await.0, "succeeded");
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_model_invocation WHERE task_key='content_understanding'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap(),
        2
    );

    requests
}

async fn open_cover_requests(
    db: &Database,
    work: Uuid,
) -> (CoverRequests, crate::insights::discovery::Viewer) {
    use crate::insights::{
        advance,
        discovery::Viewer,
        research::write::{self, PolicyCommand, WriteOutcome},
    };
    let member = sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'p13-visual@example.invalid','合成编辑','admin','active','fixture',scope_001_now())
         RETURNING member_ref",
    ).fetch_one(db.pool()).await.unwrap();
    let departing = sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'p13-departing@example.invalid','合成编辑','admin','active','fixture',scope_001_now())
         RETURNING member_ref",
    ).fetch_one(db.pool()).await.unwrap();
    advance(db, None).await.unwrap();
    let (profile, evaluation) = sqlx::query_as(
        "SELECT profile_ref,evaluation_ref FROM insights_note_semantic_profile
         WHERE subject_ref=$1 AND domain_ref=$2 AND visible",
    )
    .bind(work)
    .bind(dossier::DOMAIN)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let policy = write::record_policy(
        db,
        &PolicyCommand {
            event_key: "p13-visual-fixture".into(),
            domain_ref: dossier::DOMAIN,
            actor_ref: member,
            previous_policy_ref: None,
            purpose: "operating".into(),
            read_enabled: true,
            dispatch_enabled: false,
            reason: "隔离验证".into(),
        },
    )
    .await
    .unwrap();
    assert!(matches!(policy, WriteOutcome::Accepted(_)));
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES ($1,1,true)")
        .bind(dossier::DOMAIN).execute(db.pool()).await.unwrap();
    let viewer = Viewer::new(db.clone(), member, None).await.unwrap();
    let nomination = viewer
        .nominate(profile, evaluation, None)
        .await
        .unwrap()
        .unwrap();
    let other = Viewer::new(db.clone(), departing, None).await.unwrap();
    let cancelled = other
        .nominate(profile, evaluation, None)
        .await
        .unwrap()
        .unwrap();
    (
        CoverRequests {
            viewer,
            profile,
            nomination,
            cancelled,
        },
        other,
    )
}

struct CoverProof {
    brief: Value,
    body_evidence: Uuid,
    body_provenance: (Uuid, Uuid),
    cover_evidence: Uuid,
}

async fn check_cover_projection(
    db: &Database,
    requests: &CoverRequests,
    cover: Uuid,
    body_deep: Uuid,
    deep: Uuid,
) -> CoverProof {
    use crate::insights::research::{read, schedule};
    let CoverRequests {
        viewer,
        profile,
        nomination,
        ..
    } = requests;
    let (profile, nomination) = (*profile, *nomination);
    for _ in 0..3 {
        schedule::tick(db, Some(dossier::DOMAIN)).await.unwrap();
    }
    let brief = read::brief(viewer, profile, None).await.unwrap();
    let (status,): (String,) =
        sqlx::query_as("SELECT status FROM insights_research_request WHERE request_ref=$1")
            .bind(nomination)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(status, "fulfilled");
    let claims = &brief["blocks"][1]["fragments"];
    assert!(claims.as_array().unwrap().iter().any(|claim| {
        claim["text"]
            .as_str()
            .is_some_and(|text| text.contains("封面呈现单像素合成图"))
    }));
    let edges: Vec<(Uuid, String, Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT s.evidence_ref,s.kind,s.source_ref,p.result_ref,p.invocation_ref FROM insights_research_brief_item b
         JOIN insights_research_dependency d USING(revision_ref)
         JOIN insights_research_source_version s USING(evidence_ref)
         JOIN insights_research_provenance p ON p.revision_ref=b.revision_ref AND p.fragment_key=d.fragment_key
         WHERE b.profile_ref=$1 AND b.slot='construction'
            AND d.fragment_key IN ('deep:content_design:Q2:F1','deep:content_design:cover_title:F1')
            AND p.invocation_ref IS NOT NULL
         ORDER BY s.kind",
    ).bind(profile).fetch_all(db.pool()).await.unwrap();
    assert_eq!(edges.len(), 3);
    let [body, cover_edge, title_edge] = edges.as_slice() else {
        unreachable!()
    };
    assert_eq!(body.1, "body");
    // The older text answer still has exact proof after a new cover arrives.
    // Preserve its original producer alongside the separate visual answer.
    assert_eq!(body.3, body_deep);
    assert_eq!(cover_edge.1, "image");
    assert_eq!(cover_edge.2, cover);
    assert_eq!(title_edge.1, "title");
    assert_eq!(cover_edge.3, deep);
    assert_eq!(title_edge.3, deep);
    assert_eq!(cover_edge.4, title_edge.4);
    assert_ne!(body.4, cover_edge.4);
    eprintln!(
        "P13 mixed revision body_invocation={} visual_invocation={} cover={cover}",
        body.4, cover_edge.4
    );
    let revision = brief["brief_revision"].as_str().unwrap();
    let visual = read::evidence(viewer, profile, cover_edge.0, revision)
        .await
        .unwrap();
    assert_eq!(
        visual["image_location"]["materialization_ref"],
        json!(cover)
    );
    let title = read::evidence(viewer, profile, title_edge.0, revision)
        .await
        .unwrap();
    assert_eq!(title["text_location"]["quote"], "合成底稿验收");
    CoverProof {
        brief,
        body_evidence: body.0,
        body_provenance: (body.3, body.4),
        cover_evidence: cover_edge.0,
    }
}

async fn check_cover_withdrawal(
    db: &Database,
    requests: &CoverRequests,
    cover: Uuid,
    core: Uuid,
    proof: CoverProof,
) {
    use crate::insights::research::{read, schedule};
    let CoverRequests {
        viewer,
        profile,
        nomination,
        cancelled,
    } = requests;
    let (profile, nomination, cancelled) = (*profile, *nomination, *cancelled);
    let CoverProof {
        brief,
        body_evidence,
        body_provenance,
        cover_evidence,
    } = proof;
    let revision = brief["brief_revision"].as_str().unwrap();
    let old_block = brief["blocks"][1]["revision_ref"].clone();
    let attempts_before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_model_invocation WHERE task_key IN ('content_understanding','content_understanding_deep')",
    ).fetch_one(db.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_media_disposition_event
         (event_ref,materialization_ref,state,authority_ref,reason,effective_at)
         VALUES(gen_random_uuid(),$1,'WITHDRAWN_OR_RESTRICTED','p13-isolated-proof','合成撤图',scope_001_now())",
    ).bind(cover).execute(db.pool()).await.unwrap();
    assert!(matches!(
        read::evidence(viewer, profile, cover_evidence, revision).await,
        Err(read::ReadError::NotVisible),
    ));
    for _ in 0..3 {
        schedule::tick(db, Some(dossier::DOMAIN)).await.unwrap();
    }
    let after = read::brief(viewer, profile, None).await.unwrap();
    assert_ne!(
        old_block, after["blocks"][1]["revision_ref"],
        "scheduler must persist the cover withdrawal"
    );
    assert_eq!(after["blocks"][1]["fragments"].as_array().unwrap().len(), 1);
    assert!(after["blocks"][1]["fragments"][0]["text"] == "作者用材料示范核对步骤。");
    let newer_revision = after["brief_revision"].as_str().unwrap();
    let body_copy = read::evidence(viewer, profile, body_evidence, newer_revision)
        .await
        .unwrap();
    assert!(
        body_copy["text_location"]["quote"]
            .as_str()
            .unwrap()
            .contains("先摆出材料，再按步骤核对")
    );
    let copied: (Uuid, Uuid) = sqlx::query_as(
        "SELECT p.result_ref,p.invocation_ref FROM insights_research_brief_item b
         JOIN insights_research_provenance p USING(revision_ref)
         WHERE b.profile_ref=$1 AND b.slot='construction' AND p.fragment_key='deep:content_design:Q2:F1'",
    )
    .bind(profile)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(copied, body_provenance);
    let states: (String, String, i64) = sqlx::query_as(
        "SELECT a.status,b.status,(SELECT count(*) FROM insights_research_fulfillment WHERE request_ref=b.request_ref)
         FROM insights_research_request a CROSS JOIN insights_research_request b
         WHERE a.request_ref=$1 AND b.request_ref=$2",
    ).bind(nomination).bind(cancelled).fetch_one(db.pool()).await.unwrap();
    assert_eq!(states, ("fulfilled".into(), "cancelled".into(), 0));
    assert_eq!(sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM linggan_model_invocation WHERE task_key IN ('content_understanding','content_understanding_deep')",
    ).fetch_one(db.pool()).await.unwrap(), attempts_before);
    eprintln!(
        "P13 B62 shared_core={} surviving_request=fulfilled withdrawn_request=cancelled reader=handed_off retained_invocation={} attempts={attempts_before}",
        core, copied.1
    );
}

async fn settled(db: &Database, receipt: &Receipt) -> (String, Option<String>) {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let result: (String, Option<String>) = sqlx::query_as(
                "SELECT state,coalesce(failure_code,wait_reason) FROM linggan_ai_batch_item_control WHERE item_ref=$1",
            ).bind(receipt.item_ref).fetch_one(db.pool()).await.unwrap();
            if !matches!(result.0.as_str(), "pending" | "running") {
                return result;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }).await.expect("synthetic research settles")
}

async fn configure(
    db: &Database,
    model: Uuid,
    capability: Uuid,
    thinking: &str,
    input_tokens: u64,
) -> TaskConfigReceipt {
    let task = TaskKey::ContentUnderstandingDeep;
    let (revision, skill): (i64, Option<Uuid>) = sqlx::query_as(
        "SELECT s.revision,b.current_version_ref FROM linggan_ai_task_setting s
         JOIN linggan_skill_binding b USING(task_key) WHERE s.task_key=$1",
    )
    .bind(task.as_str())
    .fetch_one(db.pool())
    .await
    .unwrap();
    save_task_config(
        db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: task,
            expected_revision: revision,
            model: Some(ModelSelection {
                model_ref: model,
                capability_ref: capability,
                limits: ModelLimits {
                    input_tokens,
                    output_tokens: 4096,
                    timeout_seconds: 30,
                    attempts: 1,
                    thinking_level: thinking.into(),
                },
            }),
            skill_version_ref: skill,
            material_columns: Default::default(),
            budget: BudgetPolicy::Unlimited,
        },
    )
    .await
    .unwrap()
}

async fn bind_candidate(db: &Database, adapter: &PiAdapter, mode: &str) {
    const BOUNDARY: &str =
        include_str!("../../../ai_foundation/content_understanding/frozen_r21/system.md");
    const METHOD: &str =
        include_str!("../../../ai_foundation/content_understanding/frozen_r21/l2.md");
    let mode_text = match mode {
        "construction" => {
            include_str!("../../../ai_foundation/content_understanding/frozen_r21/l2-design.md")
        }
        "value" => {
            include_str!("../../../ai_foundation/content_understanding/frozen_r21/l2-value.md")
        }
        _ => panic!("unsupported isolated method"),
    };
    let task = TaskKey::ContentUnderstandingDeep;
    let directory = format!("p13-visual-proof-{mode}");
    let previous: Option<Uuid> = sqlx::query_scalar(
        "SELECT version_ref FROM linggan_skill_version WHERE directory_name=$1 ORDER BY version_no DESC LIMIT 1",
    ).bind(&directory).fetch_optional(db.pool()).await.unwrap();
    let skill = import_skill(db, adapter, &ImportSkill {
        command_ref: Uuid::new_v4(),
        expected_version_ref: previous,
        package: SkillPackage {
            directory: directory.clone(),
            files: vec![UploadFile {
                path: "SKILL.md".into(), encoding: Encoding::Utf8,
                content: format!("---\nname: {directory}\ndescription: P13 isolated proof\n---\n{METHOD}\n{mode_text}"),
            }],
        },
    }).await.unwrap();
    let current = prompt::read(db, task).await.unwrap();
    let revision = current["revision"].as_i64().unwrap();
    let saved = prompt::save(
        db,
        &SavePrompt {
            command_ref: Uuid::new_v4(),
            task_key: task,
            expected_task_revision: revision,
            system_text: BOUNDARY.into(),
            instruction_text: "按提供的 resultSchema 返回结果。".into(),
        },
    )
    .await
    .unwrap();
    let activated = prompt::activate(
        db,
        &ActivatePrompt {
            command_ref: Uuid::new_v4(),
            task_key: task,
            expected_task_revision: revision,
            version_ref: saved.version_ref,
        },
    )
    .await
    .unwrap();
    let binding =
        sqlx::query_scalar("SELECT revision FROM linggan_skill_binding WHERE task_key=$1")
            .bind(task.as_str())
            .fetch_one(db.pool())
            .await
            .unwrap();
    switch_skill(
        db,
        &SwitchSkill {
            command_ref: Uuid::new_v4(),
            task_key: task,
            expected_task_revision: activated.task_revision,
            expected_binding_revision: binding,
            version_ref: skill.version_ref,
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "owned PostgreSQL and local synthetic media root"]
async fn identical_media_can_rebind_but_unreadable_or_different_media_loses_proof() {
    use crate::insights::research::source::{SourceSpec, observation_version, recheck_current};
    use base64::Engine as _;

    let db =
        dossier::fixture::proof_database(&format!("p13_visual_{}", Uuid::new_v4().simple())).await;
    let work = dossier::work(&db).await;
    let png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
        .unwrap();
    let (_, first, hash) = dossier::acquired_image_source_with_bytes(&db, Some(png.clone())).await;
    let spec = SourceSpec {
        source_domain_ref: dossier::DOMAIN,
        content_public_ref: work,
        kind: "image".into(),
        stable_key: "xhs:dossier-note:image:1".into(),
        source_ref: first,
        source_version: observation_version("image", first, &hash),
        raw_digest: hash.clone(),
        locator: json!({"require_readable":true}),
    };
    let mut conn = db.pool().acquire().await.unwrap();
    let image = recheck_current(&mut conn, &spec)
        .await
        .unwrap()
        .unwrap()
        .image
        .unwrap();
    assert_eq!(image["materialization_ref"], json!(first));
    let (_, recapture, repeated_hash) =
        dossier::acquired_image_source_with_bytes(&db, Some(png.clone())).await;
    assert_ne!(first, recapture);
    assert_eq!(hash, repeated_hash);
    let same = recheck_current(&mut conn, &spec)
        .await
        .unwrap()
        .unwrap()
        .image
        .unwrap();
    assert_eq!(same["materialization_ref"], json!(recapture));
    assert_eq!(same["position"], image["position"]);

    let media_root =
        PathBuf::from(std::env::var_os("LINGGAN_LOCAL_MEDIA_ROOT").expect("owned media root"));
    let path = media_root.join(format!("blobs/{hash}.png"));
    let held = path.with_extension("p13-held");
    std::fs::rename(&path, &held).unwrap();
    let missing = recheck_current(&mut conn, &spec).await.unwrap().is_none();
    std::fs::rename(&held, &path).unwrap();
    assert!(missing);

    let mut different = png;
    different.extend_from_slice(b"synthetic-different-blob");
    let (_, _, replacement) = dossier::acquired_image_source_with_bytes(&db, Some(different)).await;
    assert_ne!(hash, replacement);
    assert!(recheck_current(&mut conn, &spec).await.unwrap().is_none());
}

#[tokio::test]
#[ignore = "owned PostgreSQL"]
async fn local_title_quantity_reuses_the_same_revision_without_model_dispatch() {
    use crate::insights::{advance, research::schedule};
    let db = dossier::fixture::proof_database(&format!("g02_quantity_{}", Uuid::new_v4().simple()))
        .await;
    advance(&db, None).await.unwrap();
    let title = "三项合成材料";
    let body = "🙂核对清单\n1、核对待办\n2、记录缺项\n3、交付表格";
    let capture = |likes| {
        json!({
            "kind":"content_detail",
            "sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},
            "payload":{"title":title,"bodyText":body,"authorId":"synthetic-author","likedCount":likes}
        })
    };
    let work_ref = json!({"contentExternalId":"dossier-note"});
    let package =
        dossier::fixture::submit_package(&db, "content_detail", work_ref.clone(), capture(1)).await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id='dossier-note'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    dossier::register_research_use(&db, work, package).await;
    let (requests, _) = open_cover_requests(&db, work).await;
    for _ in 0..3 {
        schedule::tick(&db, Some(dossier::DOMAIN)).await.unwrap();
    }
    let projection = "SELECT r.revision_ref,r.payload FROM insights_research_brief_item b
        JOIN insights_research_revision r USING(revision_ref)
        WHERE b.profile_ref=$1 AND b.slot='expression'";
    let (revision, payload): (Uuid, Value) = sqlx::query_as(projection)
        .bind(requests.profile)
        .fetch_one(db.pool())
        .await
        .unwrap();
    let fragment = &payload["fragments"][0];
    assert_eq!(fragment["claim_kind"], "editorial_suggestion");
    assert_eq!(
        fragment["expression_asset"]["origin_kind"],
        "local_projection"
    );
    assert!(fragment["expression_asset"]["method_ref"].is_string());
    assert_eq!(sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM insights_research_dependency WHERE revision_ref=$1 AND role='expression'",
    ).bind(revision).fetch_one(db.pool()).await.unwrap(), 4);

    dossier::fixture::submit_package(&db, "content_detail", work_ref, capture(99)).await;
    advance(&db, None).await.unwrap();
    for _ in 0..3 {
        schedule::tick(&db, Some(dossier::DOMAIN)).await.unwrap();
    }
    let (same_revision, same_payload): (Uuid, Value) = sqlx::query_as(projection)
        .bind(requests.profile)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!((same_revision, same_payload), (revision, payload));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_model_invocation WHERE task_key IN ('content_understanding','content_understanding_deep')",
        ).fetch_one(db.pool()).await.unwrap(),
        0
    );
}
