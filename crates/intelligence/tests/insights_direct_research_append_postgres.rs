//! Direct A fragments through the existing P13 writer on disposable PostgreSQL.
//! Only synthetic accepted packages and retained receipts are seeded.
#[allow(unused_imports)]
use crate::research_dossier_fixture as dossier;
#[allow(unused_imports)]
use crate::saved_insights_supply as saved;
#[path = "insights_direct_research_append_postgres/setup.rs"]
mod setup;

use dossier::DOMAIN;
use linggan_intelligence::insights::{
    advance,
    research::{
        direct_research::{ApplyReport, Preview, apply, preview},
        write::{SourceChange, SourceChangeKind, WriteOutcome, recheck_source},
    },
};
use serde_json::{Value, json};
use setup::{
    BODY, Head, NEW_BODY, Note, Proof, citation, construction, delivery, fragment, member,
    old_subject, slot, subject,
};
use uuid::Uuid;

fn manifest(slots: &[Value]) -> String {
    json!({"slots":slots}).to_string()
}

async fn review(proof: &Proof, input: &str) -> Preview {
    preview(&proof.db, proof.actor, DOMAIN, input)
        .await
        .unwrap()
}

async fn approved(proof: &Proof, input: &str) -> ApplyReport {
    let reviewed = review(proof, input).await;
    apply(
        &proof.db,
        proof.actor,
        DOMAIN,
        input,
        &reviewed.approval_sha256,
    )
    .await
    .unwrap()
}

fn forbidden<T>(outcome: sqlx::Result<T>, reason: &str) {
    match outcome {
        Err(sqlx::Error::Protocol(message)) if message.contains(reason) => (),
        Err(error) => panic!("expected {reason}, got {error}"),
        Ok(_) => panic!("unexpectedly accepted {reason}"),
    }
}

fn keys(head: &Head) -> Vec<&str> {
    head.payload["fragments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fragment| fragment["fragment_key"].as_str().unwrap())
        .collect()
}

async fn need_state(proof: &Proof, need: Uuid) -> (String, Option<String>, Value) {
    sqlx::query_as("SELECT state,reason,detail FROM insights_research_need WHERE need_ref=$1")
        .bind(need)
        .fetch_one(proof.db.pool())
        .await
        .unwrap()
}

async fn assert_waiting_for_cover(proof: &Proof, need: Uuid) {
    let (state, reason, detail) = need_state(proof, need).await;
    assert_eq!(
        (state.as_str(), reason.as_deref()),
        ("waiting", Some("missing_image"))
    );
    assert_eq!(detail["visual_gap"], "missing_image");
    assert_eq!(detail["questions"], json!([]));
}

#[tokio::test]
#[ignore = "requires disposable isolated PostgreSQL"]
async fn direct_append_keeps_old_result_and_settles_only_satisfied_need() {
    let proof = Proof::new().await;
    let existing = proof.original("direct-existing").await;
    let fresh = proof.original("direct-fresh").await;
    let request = proof.request_construction(&fresh).await;
    let model_call = old_subject(&proof, &existing).await;
    let old = proof.head(&existing, "conclusion").await.unwrap();
    let old_trace = proof.preserved_provenance(&old, "core_subject").await;
    let old_dependencies = proof.preserved_dependencies(&old, "core_subject").await;
    assert_eq!(old.state, "partial");
    assert_eq!(keys(&old), ["core_subject"]);
    assert_eq!(old_trace.len(), 1);
    assert!(!old_dependencies.is_empty());
    assert_eq!(old_trace[0]["invocation_ref"], json!(model_call));
    assert!(proof.head(&fresh, "construction").await.is_none());
    let input = manifest(&[
        slot(
            &existing,
            "conclusion",
            Some(old.revision_ref),
            &[delivery(&existing)],
        ),
        slot(&fresh, "construction", None, &[construction(&fresh)]),
    ]);
    let counts = proof.research_rows().await;
    let watermarks = proof.watermarks().await;
    let reviewed = review(&proof, &input).await;
    assert_eq!(proof.research_rows().await, counts);
    assert_eq!(reviewed.slots[0].retained_keys, ["core_subject"]);
    assert_eq!(reviewed.slots[0].append_keys, ["core_delivery"]);
    assert!(!reviewed.slots[0].text_satisfied_before);
    assert!(reviewed.slots[0].text_satisfied_after);
    assert!(reviewed.slots[1].text_satisfied_after);
    assert_eq!(reviewed.slots[1].gap_codes, json!(["missing_image"]));

    let run = apply(
        &proof.db,
        proof.actor,
        DOMAIN,
        &input,
        &reviewed.approval_sha256,
    )
    .await
    .unwrap();
    assert_eq!((run.appended, run.replayed), (2, 0));
    let head = proof.head(&existing, "conclusion").await.unwrap();
    let built = proof.head(&fresh, "construction").await.unwrap();
    assert_eq!(head.revision_ref, run.slots[0].revision_ref);
    assert_eq!(head.object_ref, old.object_ref);
    assert_eq!(head.previous_revision_ref, Some(old.revision_ref));
    assert_eq!(keys(&head), ["core_subject", "core_delivery"]);
    assert_eq!(head.payload["fragments"][0], old.payload["fragments"][0]);
    assert_eq!(
        proof.preserved_provenance(&head, "core_subject").await,
        old_trace
    );
    assert_eq!(
        proof.preserved_dependencies(&head, "core_subject").await,
        old_dependencies
    );
    assert_direct_trace(&proof, &head, "core_delivery").await;
    assert_direct_trace(&proof, &built, "core_construction").await;
    assert_eq!(head.state, "ready");
    let (state, reason, detail) = need_state(&proof, reviewed.slots[0].need_ref).await;
    assert_eq!((state.as_str(), reason.as_deref()), ("reused", None));
    assert_eq!(detail["questions"], json!([]));
    assert_eq!(built.state, "partial");
    assert_eq!(built.payload["gap_codes"], json!(["missing_image"]));
    let construction_need = reviewed.slots[1].need_ref;
    assert_waiting_for_cover(&proof, construction_need).await;
    assert_eq!(proof.watermarks().await, watermarks);

    let counts = proof.research_rows().await;
    let replayed = apply(
        &proof.db,
        proof.actor,
        DOMAIN,
        &input,
        &reviewed.approval_sha256,
    )
    .await
    .unwrap();
    assert_eq!((replayed.appended, replayed.replayed), (0, 2));
    assert!(replayed.slots.iter().all(|row| row.replayed));
    assert_eq!(replayed.slots[0].revision_ref, head.revision_ref);
    assert_eq!(replayed.slots[1].revision_ref, built.revision_ref);
    assert_eq!(proof.research_rows().await, counts);
    assert_eq!(proof.watermarks().await, watermarks);

    assert_reconciled_construction(&proof, &fresh, &built, construction_need, request).await;
}

async fn assert_reconciled_construction(
    proof: &Proof,
    note: &Note,
    built: &Head,
    need: Uuid,
    request: Uuid,
) {
    let provenance = proof.preserved_provenance(built, "core_construction").await;
    let dependencies = proof
        .preserved_dependencies(built, "core_construction")
        .await;
    let mut watermarks = proof.watermarks().await;
    assert_eq!(watermarks["fulfillment"], 0);
    proof.reconcile(note, need).await;
    let after = proof.head(note, "construction").await.unwrap();
    assert_eq!(&after, built);
    assert_eq!(
        proof
            .preserved_provenance(&after, "core_construction")
            .await,
        provenance
    );
    assert_eq!(
        proof
            .preserved_dependencies(&after, "core_construction")
            .await,
        dependencies
    );
    assert_waiting_for_cover(proof, need).await;

    let fulfillment: (String, Uuid, Option<Uuid>, String, String) = sqlx::query_as(
        "SELECT q.status,f.revision_ref,f.invocation_ref,f.basis,f.component_key
         FROM insights_research_request q JOIN insights_research_fulfillment f USING(request_ref)
         WHERE q.request_ref=$1",
    )
    .bind(request)
    .fetch_one(proof.db.pool())
    .await
    .unwrap();
    assert_eq!(
        fulfillment,
        (
            "fulfilled".into(),
            built.revision_ref,
            None,
            "existing".into(),
            "construction".into()
        )
    );
    watermarks["fulfillment"] = json!(1);
    assert_eq!(proof.watermarks().await, watermarks);
}

async fn assert_direct_trace(proof: &Proof, head: &Head, key: &str) {
    type DirectTrace = (
        String,
        Uuid,
        Option<Uuid>,
        Option<Uuid>,
        Option<Uuid>,
        Option<Uuid>,
        Uuid,
    );
    let trace: DirectTrace = sqlx::query_as(
        "SELECT b.producer_kind,p.result_ref,p.invocation_ref,b.supplier_request_ref,
                b.batch_ref,b.item_ref,e.actor_ref
         FROM insights_research_provenance p JOIN insights_research_binding b USING(binding_ref)
         JOIN insights_research_event e ON e.event_ref=b.command_ref AND e.after_ref=p.revision_ref
         WHERE p.revision_ref=$1 AND p.fragment_key=$2",
    )
    .bind(head.revision_ref)
    .bind(key)
    .fetch_one(proof.db.pool())
    .await
    .unwrap();
    assert_eq!(
        trace,
        (
            "codex_session".into(),
            head.revision_ref,
            None,
            None,
            None,
            None,
            proof.actor
        )
    );
}

#[tokio::test]
#[ignore = "requires disposable isolated PostgreSQL"]
async fn direct_append_rejects_bad_citations_schema_and_occupied_keys() {
    let proof = Proof::new().await;
    let note = proof.original("direct-strict").await;
    let proposed = slot(&note, "conclusion", None, &[subject(&note)]);
    let input = manifest(std::slice::from_ref(&proposed));
    let reviewed = review(&proof, &input).await;
    assert!(
        !reviewed.slots[0].text_satisfied_after,
        "a subject alone is partial"
    );
    let state = proof.research_rows().await;
    let watermarks = proof.watermarks().await;
    let mut unpinned = proposed.clone();
    unpinned
        .as_object_mut()
        .unwrap()
        .remove("expected_revision_ref");
    let mut no_title = proposed.clone();
    no_title["fragments"][0]["citations"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    let mut version = proposed.clone();
    version["fragments"][0]["citations"][1]["material_version"] = json!("0".repeat(64));
    let mut moved_quote = proposed.clone();
    let citation = &mut moved_quote["fragments"][0]["citations"][1];
    citation["start"] = json!(citation["start"].as_u64().unwrap() + 1);
    citation["end"] = json!(citation["end"].as_u64().unwrap() + 1);
    let mut reordered = slot(&note, "construction", None, &[construction(&note)]);
    reordered["fragments"][0]["citations"]
        .as_array_mut()
        .unwrap()
        .reverse();
    for (rejected, reason) in [
        (manifest(&[unpinned]), "invalid direct research manifest"),
        (
            manifest(&[proposed.clone(), proposed.clone()]),
            "invalid_or_duplicate_direct_slot",
        ),
        (
            manifest(&[no_title]),
            "invalid_or_duplicate_direct_fragment",
        ),
        (manifest(&[version]), "direct_research_source_changed"),
        (manifest(&[moved_quote]), "direct_research_quote_unverified"),
        (
            manifest(&[reordered]),
            "invalid_or_duplicate_direct_fragment",
        ),
    ] {
        forbidden(
            preview(&proof.db, proof.actor, DOMAIN, &rejected).await,
            reason,
        );
    }
    forbidden(
        apply(
            &proof.db,
            proof.actor,
            DOMAIN,
            &(input.clone() + " "),
            &reviewed.approval_sha256,
        )
        .await,
        "direct_research_approval_mismatch",
    );
    assert_eq!(proof.research_rows().await, state);
    assert_eq!(proof.watermarks().await, watermarks);

    let first = approved(&proof, &input).await;
    let mut substitute = subject(&note);
    substitute["text"] = json!("这句替代同一已占用键。");
    let occupied = manifest(&[slot(
        &note,
        "conclusion",
        Some(first.slots[0].revision_ref),
        &[substitute],
    )]);
    forbidden(
        preview(&proof.db, proof.actor, DOMAIN, &occupied).await,
        "direct_research_key_already_present",
    );
    let stale_head = manifest(&[slot(&note, "conclusion", None, &[delivery(&note)])]);
    forbidden(
        preview(&proof.db, proof.actor, DOMAIN, &stale_head).await,
        "direct_research_revision_changed",
    );
    assert_eq!(
        keys(&proof.head(&note, "conclusion").await.unwrap()),
        ["core_subject"]
    );
}

#[tokio::test]
#[ignore = "requires disposable isolated PostgreSQL"]
async fn direct_append_checks_actor_first_party_scope_and_inflight_need() {
    let proof = Proof::new().await;
    let note = proof.original("direct-control").await;
    let owned = proof.original("direct-owned").await;
    let first_party_author = "0000000000000000000000f1";
    let first_party = proof
        .original_by("direct-first-party", first_party_author)
        .await;
    let input = manifest(&[slot(&note, "conclusion", None, &[subject(&note)])]);
    let valid = review(&proof, &input).await;
    let operator = member(&proof.db, "direct-operator@example.invalid", "operator").await;
    let disabled = member(&proof.db, "direct-disabled@example.invalid", "admin").await;
    sqlx::query("UPDATE linggan_ops_member SET state='disabled',disabled_at=scope_001_now() WHERE member_ref=$1")
        .bind(disabled).execute(proof.db.pool()).await.unwrap();
    let rows = proof.research_rows().await;
    let watermarks = proof.watermarks().await;
    for invalid in [operator, disabled] {
        forbidden(
            preview(&proof.db, invalid, DOMAIN, &input).await,
            "direct_research_admin_required",
        );
        forbidden(
            apply(&proof.db, invalid, DOMAIN, &input, &valid.approval_sha256).await,
            "direct_research_admin_required",
        );
    }

    sqlx::query(
        "INSERT INTO insights_ownership_history(platform,native_id,publication_ref)
        VALUES('xhs',$1,gen_random_uuid())",
    )
    .bind(owned.external)
    .execute(proof.db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ops_account(
            account_ref,source_system,source_record_id,domain_ref,ledger_state,platform,
            platform_user_id,profile_url,account_name,status,profile_link_state,
            native_record_state,current_responsible_member_ref,native_version,
            native_created_by_member_ref,native_updated_by_member_ref
        ) VALUES(
            $1,'linggan_native',$1::uuid::text,$2,'native_active','xhs',
            $3,$4,'合成自有账号','active','parsed',
            'active',$5,1,$5,$5
        )",
    )
    .bind(Uuid::new_v4())
    .bind(DOMAIN)
    .bind(first_party_author)
    .bind(format!(
        "https://example.invalid/user/profile/{first_party_author}"
    ))
    .bind(proof.actor)
    .execute(proof.db.pool())
    .await
    .unwrap();
    for blocked in [&owned, &first_party] {
        let blocked = manifest(&[slot(blocked, "conclusion", None, &[subject(blocked)])]);
        forbidden(
            preview(&proof.db, proof.actor, DOMAIN, &blocked).await,
            "direct_research_profile_unavailable",
        );
    }
    sqlx::query(
        "UPDATE insights_research_need SET reason='ai_prior_dispatch_unresolved' WHERE need_ref=$1",
    )
    .bind(valid.slots[0].need_ref)
    .execute(proof.db.pool())
    .await
    .unwrap();
    forbidden(
        apply(
            &proof.db,
            proof.actor,
            DOMAIN,
            &input,
            &valid.approval_sha256,
        )
        .await,
        "direct_research_need_unavailable",
    );
    sqlx::query("UPDATE observation_domain SET status='paused' WHERE domain_ref=$1")
        .bind(DOMAIN)
        .execute(proof.db.pool())
        .await
        .unwrap();
    forbidden(
        preview(&proof.db, proof.actor, DOMAIN, &input).await,
        "direct_research_profile_unavailable",
    );
    assert_eq!(proof.research_rows().await, rows);
    assert_eq!(proof.watermarks().await, watermarks);
}

#[tokio::test]
#[ignore = "requires disposable isolated PostgreSQL"]
async fn direct_append_rolls_back_first_slot_when_second_projection_changed() {
    let proof = Proof::new().await;
    let a = proof.original("direct-atomic-first").await;
    let b = proof.original("direct-atomic-last").await;
    let later = slot(&b, "conclusion", None, &[subject(&b)]);
    let input = manifest(&[
        slot(&a, "construction", None, &[construction(&a)]),
        later.clone(),
    ]);
    let approved_batch = review(&proof, &input).await;
    assert_eq!(approved_batch.slots[0].work_ref, a.work);
    assert_eq!(approved_batch.slots[1].work_ref, b.work);

    // A separately approved partial block wins slot two. The earlier approved slot one
    // still has the same material, so append must roll back any writes before slot two fails.
    approved(&proof, &manifest(&[later])).await;
    let winner = proof.head(&b, "conclusion").await.unwrap();
    let rows = proof.research_rows().await;
    let watermarks = proof.watermarks().await;
    forbidden(
        apply(
            &proof.db,
            proof.actor,
            DOMAIN,
            &input,
            &approved_batch.approval_sha256,
        )
        .await,
        "direct_research_revision_changed",
    );
    assert!(proof.head(&a, "construction").await.is_none());
    assert_eq!(proof.head(&b, "conclusion").await.unwrap(), winner);
    assert_eq!(proof.research_rows().await, rows);
    assert_eq!(proof.watermarks().await, watermarks);
}

#[tokio::test]
#[ignore = "requires disposable isolated PostgreSQL"]
async fn direct_append_revalidates_source_after_preview_and_recomputes_with_live_evidence() {
    let proof = Proof::new().await;
    let stale = proof.original("direct-source-drift").await;
    let stale_input = manifest(&[slot(&stale, "conclusion", None, &[subject(&stale)])]);
    let original = review(&proof, &stale_input).await;
    proof.replace_body(&stale).await;
    let rows = proof.research_rows().await;
    forbidden(
        apply(
            &proof.db,
            proof.actor,
            DOMAIN,
            &stale_input,
            &original.approval_sha256,
        )
        .await,
        "direct_research_source_changed",
    );
    assert!(proof.head(&stale, "conclusion").await.is_none());
    assert_eq!(proof.research_rows().await, rows);
    rejects_equivalent_old_evidence(&proof).await;

    let note = proof.original("direct-after-withdrawal").await;
    let input = manifest(&[slot(
        &note,
        "conclusion",
        None,
        &[subject(&note), delivery(&note)],
    )]);
    let written = approved(&proof, &input).await;
    let full = proof.head(&note, "conclusion").await.unwrap();
    assert_eq!(keys(&full), ["core_delivery", "core_subject"]);
    let evidence = delivery_evidence(&proof, &full).await;
    let outcome = recheck_source(
        &proof.db,
        &SourceChange {
            event_key: "direct-proof-withdrawal".into(),
            actor_ref: proof.actor,
            domain_ref: DOMAIN,
            content_public_ref: note.work,
            evidence_ref: Some(evidence),
            stable_key: None,
            source_version: None,
            kind: SourceChangeKind::Withdraw,
        },
    )
    .await
    .unwrap();
    assert_eq!(outcome.superseded, [written.slots[0].revision_ref]);
    let partial = proof.head(&note, "conclusion").await.unwrap();
    assert_eq!(partial.state, "partial");
    assert_eq!(partial.payload["gap_codes"], json!(["source_withdrawn"]));
    assert_eq!(keys(&partial), ["core_subject"]);
    assert_eq!(
        proof.preserved_provenance(&partial, "core_subject").await,
        proof.preserved_provenance(&full, "core_subject").await
    );
    assert!(
        proof
            .preserved_provenance(&partial, "core_delivery")
            .await
            .is_empty()
    );
    recompute(&proof, &note).await;
}

async fn rejects_equivalent_old_evidence(proof: &Proof) {
    let control = proof.original("direct-before-equivalent-source").await;
    let note = proof.original("direct-equivalent-source").await;
    let quote = "先看老师的通知";
    let WriteOutcome::Accepted(old_evidence) = proof.register_body(&note, quote, "old").await
    else {
        panic!("the original accepted version must have a real evidence reference");
    };
    let material = proof.observe(&note, setup::TITLE, BODY).await;
    assert_ne!(material, note.material);
    let current = Note { material, ..note };
    assert_eq!(
        proof
            .register_body(&current, quote, "same-text-recapture")
            .await,
        WriteOutcome::Unchanged(old_evidence),
        "ordinary evidence reuse must preserve the existing equivalence rule",
    );
    let input = manifest(&[
        slot(&control, "construction", None, &[construction(&control)]),
        slot(&current, "conclusion", None, &[subject(&current)]),
    ]);
    let approved = review(proof, &input).await;
    assert_eq!(approved.slots[1].work_ref, current.work);
    let before = proof.research_rows().await;
    let watermarks = proof.watermarks().await;
    let first_need = approved.slots[0].need_ref;
    let before_need = need_state(proof, first_need).await;
    forbidden(
        apply(
            &proof.db,
            proof.actor,
            DOMAIN,
            &input,
            &approved.approval_sha256,
        )
        .await,
        "direct_research_evidence_version_mismatch",
    );
    assert!(proof.head(&control, "construction").await.is_none());
    assert!(proof.head(&current, "conclusion").await.is_none());
    assert_eq!(need_state(proof, first_need).await, before_need);
    assert_eq!(proof.research_rows().await, before);
    assert_eq!(proof.watermarks().await, watermarks);
}

async fn delivery_evidence(proof: &Proof, head: &Head) -> Uuid {
    sqlx::query_scalar(
        "SELECT evidence_ref FROM insights_research_dependency
         WHERE revision_ref=$1 AND fragment_key='core_delivery'",
    )
    .bind(head.revision_ref)
    .fetch_one(proof.db.pool())
    .await
    .unwrap()
}

async fn recompute(proof: &Proof, note: &Note) {
    let replacement = proof.observe(note, setup::NEW_TITLE, NEW_BODY).await;
    advance(&proof.db, None).await.unwrap();
    proof.consume().await;
    let head = proof.head(note, "conclusion").await.unwrap();
    assert_eq!(head.state, "stale");
    assert!(keys(&head).is_empty());
    let fragments = [
        fragment(
            "core_subject",
            "正文围绕新的教师通知及核对展开。",
            &[
                citation("title", replacement, setup::NEW_TITLE, setup::NEW_TITLE),
                citation("body", replacement, NEW_BODY, "先看老师的新通知"),
            ],
        ),
        fragment(
            "core_delivery",
            "末句要求勾掉已经提交的项目。",
            &[citation("body", replacement, NEW_BODY, "勾掉已交的项目")],
        ),
    ];
    let input = manifest(&[slot(
        note,
        "conclusion",
        Some(head.revision_ref),
        &fragments,
    )]);
    let watermarks = proof.watermarks().await;
    let recomputed = approved(proof, &input).await;
    let final_head = proof.head(note, "conclusion").await.unwrap();
    assert_eq!(recomputed.slots[0].revision_ref, final_head.revision_ref);
    assert_eq!(final_head.state, "ready");
    assert_eq!(final_head.payload["gap_codes"], json!([]));
    assert_eq!(final_head.previous_revision_ref, Some(head.revision_ref));
    assert_direct_trace(proof, &final_head, "core_subject").await;
    assert_direct_trace(proof, &final_head, "core_delivery").await;
    assert_eq!(proof.watermarks().await, watermarks);
}
