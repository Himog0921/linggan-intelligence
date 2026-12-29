//! Historical supply reuse with synthetic PostgreSQL records and locally retained material.
use crate::ai_foundation::comment_understanding::comment_fixture::dossier_fixture as dossier;
#[path = "../../../../tests/support/saved_insights_supply.rs"]
mod saved;

use super::*;
use crate::ai_foundation::{
    batch_store::InputRef,
    content_understanding::{self as owner, Packet, accept_test_deep, build_test_deep_manifest},
};
use shared_supply::SubQuestion;
use std::path::PathBuf;

const BODY: &str = "合成说明🙂：先摆出材料，再按步骤核对；只用于流程测试。";

#[tokio::test]
#[ignore = "isolated PostgreSQL, synthetic saved Core receipt and local media root"]
async fn explicitly_approved_core_reuse_survives_addition_without_new_demand_or_dispatch() {
    use crate::insights::research::schedule;
    let (db, work, requests, invocation) = historical_reuse_fixture(true, true).await;
    let preview = schedule::preview_historical_work_supply(&db, dossier::DOMAIN, &[work])
        .await
        .unwrap();
    assert_eq!(preview[0]["core"]["snapshot_changed"], true);
    let approvals: Vec<_> = preview[0]["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| {
            Some(schedule::HistoricalWorkReuseApproval {
                work_ref: work,
                slot: c["slot"].as_str()?.to_owned(),
                version: c["historical_reuse"]["version"].as_str()?.to_owned(),
            })
        })
        .collect();
    assert_eq!(approvals.len(), 2);
    verify_explicit_batch_stops(&db, work, requests.profile).await;
    let counts = "SELECT (SELECT count(*) FROM insights_research_need),
        (SELECT count(*) FROM insights_research_demand),
        (SELECT count(*) FROM linggan_model_invocation),
        (SELECT count(*) FROM insights_research_dispatch_job),
        (SELECT count(*) FROM collection_work_order)";
    let before: (i64, i64, i64, i64, i64) =
        sqlx::query_as(counts).fetch_one(db.pool()).await.unwrap();
    let rejected = [schedule::HistoricalWorkReuseApproval {
        work_ref: work,
        slot: approvals[0].slot.clone(),
        version: "0".repeat(64),
    }];
    assert!(
        schedule::intake_historical_work_reuse(
            &db,
            dossier::DOMAIN,
            requests.viewer.member,
            &rejected,
        )
        .await
        .is_err()
    );
    let run = schedule::intake_historical_work_reuse(
        &db,
        dossier::DOMAIN,
        requests.viewer.member,
        &approvals,
    )
    .await
    .unwrap();
    assert_eq!(run["applied"], 2);
    let actors: Vec<Uuid> = sqlx::query_scalar(
        "SELECT actor_ref FROM insights_research_event WHERE profile_ref=$1 AND event_kind='historical_core_reuse_approved'",
    ).bind(requests.profile).fetch_all(db.pool()).await.unwrap();
    assert_eq!(actors, vec![requests.viewer.member; 2]);
    let rerun = schedule::intake_historical_work_reuse(
        &db,
        dossier::DOMAIN,
        requests.viewer.member,
        &approvals,
    )
    .await
    .unwrap();
    assert_eq!(rerun["new_changes"], 0);
    assert_eq!(rerun["applied"], 0);
    let after: (i64, i64, i64, i64, i64) =
        sqlx::query_as(counts).fetch_one(db.pool()).await.unwrap();
    assert_eq!(after, before);
    let sources: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT pr.invocation_ref FROM insights_research_brief_item b
         JOIN insights_research_provenance pr USING(revision_ref) WHERE b.profile_ref=$1",
    )
    .bind(requests.profile)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(sources, [invocation]);
    let readback = schedule::preview_historical_work_supply(&db, dossier::DOMAIN, &[work])
        .await
        .unwrap();
    assert_eq!(readback[0]["components"][0]["prior_satisfies"], true);
    assert_eq!(readback[0]["components"][1]["prior_satisfies"], true);

    verify_replaced_material_is_incompatible(&db, work).await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL, synthetic same-snapshot Core and local media root"]
async fn exact_core_reuse_requires_proven_egress_and_replays_with_no_new_changes() {
    use crate::insights::research::schedule;
    let (unverified, work, requests, _) = historical_reuse_fixture(false, false).await;
    let preview = schedule::preview_historical_work_supply(&unverified, dossier::DOMAIN, &[work])
        .await
        .unwrap();
    assert_eq!(preview[0]["core"]["disposition"], "existing");
    assert!(preview[0]["components"][0]["historical_reuse"].is_null());
    assert!(preview[0]["components"][1]["historical_reuse"].is_null());
    let forged = schedule::HistoricalWorkReuseApproval {
        work_ref: work,
        slot: "conclusion".into(),
        version: "0".repeat(64),
    };
    assert!(
        schedule::intake_historical_work_reuse(
            &unverified,
            dossier::DOMAIN,
            requests.viewer.member,
            &[forged]
        )
        .await
        .is_err()
    );

    let (db, work, requests, invocation) = historical_reuse_fixture(false, true).await;
    let preview = schedule::preview_historical_work_supply(&db, dossier::DOMAIN, &[work])
        .await
        .unwrap();
    assert_eq!(preview[0]["core"]["disposition"], "existing");
    let approval = schedule::HistoricalWorkReuseApproval {
        work_ref: work,
        slot: "conclusion".into(),
        version: preview[0]["components"][0]["historical_reuse"]["version"]
            .as_str()
            .unwrap()
            .to_string(),
    };
    let summary = &preview[0]["components"][0]["historical_reuse"];
    assert_eq!(summary["request_ref"], summary["result_ref"]);
    assert_eq!(summary["invocation_ref"], json!(invocation));
    assert_eq!(summary["fragments"].as_array().unwrap().len(), 2);
    let counts = "SELECT (SELECT count(*) FROM linggan_model_invocation),
         (SELECT count(*) FROM insights_research_dispatch_job),
         (SELECT count(*) FROM insights_research_need)";
    let before: (i64, i64, i64) = sqlx::query_as(counts).fetch_one(db.pool()).await.unwrap();
    let first = schedule::intake_historical_work_reuse(
        &db,
        dossier::DOMAIN,
        requests.viewer.member,
        std::slice::from_ref(&approval),
    )
    .await
    .unwrap();
    assert_eq!(first["applied"], 1);
    let replay = schedule::intake_historical_work_reuse(
        &db,
        dossier::DOMAIN,
        requests.viewer.member,
        &[approval],
    )
    .await
    .unwrap();
    assert_eq!(replay["new_changes"], 0);
    assert_eq!(replay["applied"], 0);
    assert_eq!(replay["items"], first["items"]);
    let after: (i64, i64, i64) = sqlx::query_as(counts).fetch_one(db.pool()).await.unwrap();
    assert_eq!(before, after);
}

async fn historical_reuse_fixture(
    add_cover: bool,
    with_egress: bool,
) -> (Database, Uuid, CoverRequests, Uuid) {
    use crate::insights::{advance, research::schedule};
    let db =
        dossier::fixture::proof_database(&format!("a_reuse_{}", Uuid::new_v4().simple())).await;
    advance(&db, None).await.unwrap();
    let model = saved::model(&db).await;
    let package = dossier::fixture::submit_package(
        &db, "content_detail", json!({"contentExternalId":"dossier-note"}), json!({
        "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},
        "payload":{"title":"合成底稿验收","bodyText":BODY,"authorId":"synthetic-author",
                   "likeCount":390,"collectCount":31,"commentCount":0}}),
    ).await;
    let work = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id='dossier-note'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    dossier::register_research_use(&db, work, package).await;
    let (requests, _) = open_cover_requests(&db, work).await;
    if !add_cover {
        for _ in 0..3 {
            schedule::tick(&db, Some(dossier::DOMAIN)).await.unwrap();
        }
    }
    let packet = fixture_packet(&db, work).await;
    let core = saved::seed_core(
        &db,
        dossier::DOMAIN,
        model,
        &packet.snapshot,
        &json!(packet),
    )
    .await;
    let invocation = if with_egress {
        saved::publish_core_with_egress(&db, dossier::DOMAIN, &core, &packet.snapshot).await
    } else {
        saved::publish_core(&db, dossier::DOMAIN, &core, &packet.snapshot).await
    };
    if add_cover {
        acquire_cover(&db).await;
        for _ in 0..3 {
            schedule::tick(&db, Some(dossier::DOMAIN)).await.unwrap();
        }
    }
    (db, work, requests, invocation)
}

async fn verify_explicit_batch_stops(db: &Database, work: Uuid, profile: Uuid) {
    use crate::insights::research::schedule;
    let unapproved: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,
           work_ref,profile_ref,target_key,received_at)
         SELECT 'history_work_reuse',$2::uuid::text,'unapproved', $1,$2,$3, s.slot,
          scope_001_now() + s.ord * interval '1 second'
         FROM unnest(array['conclusion','construction']) WITH ORDINALITY s(slot,ord)
         RETURNING change_ref",
    )
    .bind(dossier::DOMAIN)
    .bind(work)
    .bind(profile)
    .fetch_all(db.pool())
    .await
    .unwrap();
    schedule::tick(db, Some(dossier::DOMAIN)).await.unwrap();
    let states =
        "SELECT state FROM insights_research_change WHERE change_ref=ANY($1) ORDER BY received_at";
    assert_eq!(
        sqlx::query_scalar::<_, String>(states)
            .bind(&unapproved)
            .fetch_all(db.pool())
            .await
            .unwrap(),
        ["received", "received"]
    );
    assert_eq!(
        schedule::tick_changes(db, dossier::DOMAIN, &unapproved)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(states)
            .bind(&unapproved)
            .fetch_all(db.pool())
            .await
            .unwrap(),
        ["blocked", "received"]
    );
}

async fn verify_replaced_material_is_incompatible(db: &Database, work: Uuid) {
    dossier::fixture::submit_package(
        db, "content_detail", json!({"contentExternalId":"dossier-note"}), json!({
        "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},
        "payload":{"title":"合成底稿验收","bodyText":"正文有实质改动，只核对合成日期。",
                   "authorId":"synthetic-author","likeCount":390,"collectCount":31,"commentCount":0}}),
    ).await;
    let changed = fixture_packet(db, work).await;
    let mut tx = db.pool().begin().await.unwrap();
    assert!(
        shared_supply::compatible_saved_cores(&mut tx, dossier::DOMAIN, &changed)
            .await
            .unwrap()
            .is_empty()
    );
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "isolated PostgreSQL, synthetic saved Core and L2 records, and local media root"]
async fn historical_deep_reuses_published_subset_and_independent_cover_evidence() {
    let db =
        dossier::fixture::proof_database(&format!("p13_deep_{}", Uuid::new_v4().simple())).await;
    crate::insights::advance(&db, None).await.unwrap();
    let model = saved::model(&db).await;
    let package = dossier::fixture::submit_package(&db, "content_detail",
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
    dossier::register_research_use(&db, work, package).await;
    let packet = fixture_packet(&db, work).await;
    let core = saved::seed_core(
        &db,
        dossier::DOMAIN,
        model,
        &packet.snapshot,
        &json!(packet),
    )
    .await;
    saved::publish_core(&db, dossier::DOMAIN, &core, &packet.snapshot).await;

    let questions = shared_supply::default_sub_questions("content_design").unwrap();
    let body = seed_deep(
        &db,
        model,
        &packet,
        "content_design",
        &questions[1..],
        false,
    )
    .await;
    let different = SubQuestion {
        id: questions[1].id.clone(),
        text: "原作者如何界定合成案例时长？".into(),
    };
    seed_deep(&db, model, &packet, "content_design", &[different], false).await;
    let cover = reviewed_core_and_late_media(&db, work, &core, &questions[1]).await;
    let packet = fixture_packet(&db, work).await;
    assert_eq!(packet.snapshot.images.len(), 1);
    let current_core = saved::seed_core(
        &db,
        dossier::DOMAIN,
        model,
        &packet.snapshot,
        &json!(packet),
    )
    .await;
    let requests = check_cover_subscriptions(&db, work, &current_core).await;
    saved::publish_core(&db, dossier::DOMAIN, &current_core, &packet.snapshot).await;
    let question = recipe::cover_question();
    let visual = seed_deep(&db, model, &packet, question.mode, &[question.value], true).await;
    let mut preview_tx = db.pool().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *preview_tx)
        .await
        .unwrap();
    let current_scope = scope::source_scope(&mut preview_tx, dossier::DOMAIN, work)
        .await
        .unwrap()
        .unwrap();
    let read_only = preview_work(
        &mut preview_tx,
        dossier::DOMAIN,
        requests.profile,
        work,
        &current_scope,
    )
    .await
    .unwrap();
    let construction = read_only["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["slot"] == "construction")
        .unwrap();
    assert!(
        construction["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| {
                item["producer"] == "deep"
                    && item["request_ref"] == json!(visual)
                    && item["verified"] == true
            })
    );
    assert!(!read_only.to_string().contains(BODY));
    preview_tx.rollback().await.unwrap();

    let proof = check_cover_projection(&db, &requests, cover, body, visual).await;
    check_cover_withdrawal(&db, &requests, cover, current_core.reference, proof).await;
}

async fn fixture_packet(db: &Database, work: Uuid) -> Packet {
    let mut tx = db.pool().begin().await.unwrap();
    let packet = shared_supply::packet(&mut tx, dossier::DOMAIN, work)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    packet
}

async fn seed_deep(
    db: &Database,
    model: Uuid,
    packet: &Packet,
    mode: &str,
    questions: &[SubQuestion],
    cover: bool,
) -> Uuid {
    let mut tx = db.pool().begin().await.unwrap();
    let CoreLookup::Published(core) = shared_supply::core(&mut tx, dossier::DOMAIN, packet)
        .await
        .unwrap()
    else {
        panic!("saved Core is available");
    };
    let (manifest, fingerprint) = build_test_deep_manifest(
        packet,
        &core.card,
        mode,
        None,
        questions,
        shared_supply::DEEP_METHOD,
        &core.basis,
    )
    .unwrap();
    let materials = manifest.as_array().unwrap();
    let material = |kind: &str| {
        materials
            .iter()
            .find(|entry| entry["materialKind"] == kind)
            .unwrap()
    };
    let (statement, supports, basis) = if cover {
        let title = material("title");
        let image = material("cover");
        (
            "封面呈现单像素合成图，标题写明底稿验收。",
            json!([{"materialRef":title["id"],"excerpt":title["text"]},
                {"materialRef":image["id"],"observation":"一张单像素合成图。"}]),
            json!([]),
        )
    } else {
        let body = material("body");
        (
            "作者用材料示范核对步骤。",
            json!([{"materialRef":body["id"],"excerpt":body["text"]}]),
            json!(["u3"]),
        )
    };
    let question = &questions[0];
    let draft = json!({
        "subQuestionStatus":[{"id":question.id,"status":"answered"}],
        "findings":[{"id":"F1","answers":[question.id],"findingType":"structure",
            "assertionKind":"observation","statement":statement,"support":supports,
            "basisUnitIds":basis,"basisFindingIds":[]}]
    });
    let (findings, rejected, statuses) =
        accept_test_deep(&draft.to_string(), &core.card, &manifest, questions).unwrap();
    assert_eq!(statuses[0]["status"], "answered");
    assert!(
        statuses
            .as_array()
            .unwrap()
            .iter()
            .skip(1)
            .all(|status| status["status"] == "insufficient")
    );
    let id = Uuid::new_v4();
    let batch = saved::Batch::seed(
        &mut tx,
        model,
        "content_understanding_deep",
        id,
        InputRef::ContentUnderstandingDeep { request_ref: id },
        &fingerprint,
    )
    .await;
    sqlx::query("INSERT INTO linggan_content_understanding_deep_request(request_ref,domain_ref,core_ref,
        question,task_config_ref,batch_ref,item_ref,research_mode,sub_questions,core_basis,input_manifest,input_fingerprint)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
        .bind(id).bind(dossier::DOMAIN).bind(core.attempt.request).bind(&question.text)
        .bind(batch.task_config).bind(batch.batch).bind(batch.item).bind(mode)
        .bind(json!(questions)).bind(&core.basis).bind(manifest).bind(fingerprint)
        .execute(&mut *tx).await.unwrap();
    let invocation = batch.settle(&mut tx, dossier::DOMAIN).await;
    sqlx::query(
        "INSERT INTO linggan_content_understanding_deep(analysis_ref,core_ref,domain_ref,
        method_version,question,findings,invocation_ref,research_mode,sub_question_status,rejected)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(id)
    .bind(core.attempt.request)
    .bind(dossier::DOMAIN)
    .bind(shared_supply::DEEP_METHOD)
    .bind(&question.text)
    .bind(findings)
    .bind(invocation)
    .bind(mode)
    .bind(statuses)
    .bind(rejected)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn reviewed_core_and_late_media(
    db: &Database,
    work: Uuid,
    base: &saved::Batch,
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
    assert_eq!(saved.result(), base.reference);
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

    let review = publish_fixture_core_review(db, base.reference, packet.snapshot).await;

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
    assert_eq!(saved.attempt.request, base.reference);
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

struct CoverRequests {
    viewer: crate::insights::discovery::Viewer,
    profile: Uuid,
    nomination: Uuid,
    cancelled: Uuid,
}

async fn check_cover_subscriptions(
    db: &Database,
    work: Uuid,
    current_core: &saved::Batch,
) -> CoverRequests {
    use crate::insights::research::schedule;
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
    ).bind([nomination, cancelled]).bind(current_core.reference).fetch_all(db.pool()).await.unwrap();
    assert_eq!(joined, [current_core.item]);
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
