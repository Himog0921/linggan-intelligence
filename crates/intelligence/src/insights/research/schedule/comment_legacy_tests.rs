use super::*;
use crate::comment_cleaning::clean;

#[test]
fn preserves_exact_quote_on_equivalent_recapture_and_rejects_other_source() {
    let previous = "我先口述，但是写不出来。";
    let target = old::Target {
        source_ref: Uuid::from_u128(1),
        work_ref: Uuid::from_u128(2),
        comment_external_id: "legacy".into(),
        thread_key: "legacy".into(),
        author_external_id: Some("reader".into()),
        raw_text: previous.into(),
        cleaned: clean(previous),
        parent: old::ParentContext::None,
    };
    let current_raw = "  我先口述，但是写不出来。";
    let cleaned = clean(current_raw);
    let current = Current {
        source: Uuid::from_u128(4),
        raw: current_raw,
        cleaned: &cleaned,
        speaker: Some("reader"),
        confirmed_parent: None,
        parent_text: None,
        parent_source: None,
        is_reply: false,
    };
    let mut result = json!({
        "contract":old::RESULT_CONTRACT,"outcome":"signals",
        "signals":[{"sourceRef":target.source_ref,"evidenceSpan":{"start":7,"end":12}}]
    });
    let current_source = Uuid::from_u128(4);
    let mapped = relocate(result.clone(), &target, &current, current_source).unwrap();
    assert_eq!(mapped["signals"][0]["sourceRef"], json!(current_source));
    assert_eq!(
        mapped["signals"][0]["evidenceSpan"],
        json!({"start":9,"end":14})
    );
    result["signals"][0]["sourceRef"] = json!(Uuid::from_u128(3));
    assert!(relocate(result.clone(), &target, &current, current_source).is_none());
    result["signals"] = json!([]);
    result["outcome"] = json!("no_signal");
    assert!(relocate(result, &target, &current, current_source).is_some());
}

#[test]
fn old_context_survives_new_core_identity_and_added_image() {
    use crate::content_understanding::{ImageSource, TextSource};
    let text = TextSource {
        citation_id: "body".into(),
        source_ref: Uuid::from_u128(1),
        source_version: "source-v1".into(),
        start: 0,
        text: "先口述，再写。".into(),
        kind: "body".into(),
        speaker: "author".into(),
        structure: json!({}),
        issues: vec![],
    };
    let mut current = Snapshot {
        work_ref: Uuid::from_u128(2),
        material_snapshot_identity: "original".into(),
        material_as_of: "earlier".into(),
        included_kinds: vec!["body".into()],
        coverage_mode: "partial".into(),
        texts: vec![text],
        images: vec![],
    };
    let manifest = json!({"snapshot":current});
    current.material_snapshot_identity = "updated".into();
    current.images.push(ImageSource {
        citation_id: "cover".into(),
        source_ref: Uuid::from_u128(3),
        source_version: "image-v1".into(),
        blob_sha256: "verified-cover".into(),
    });
    assert!(current_core_material(&manifest, &current));
    current.texts[0].structure = json!({"ref":"body","kind":"paragraph","parent":"p1"});
    let original = json!({"snapshot":current});
    current.texts[0].source_ref = Uuid::from_u128(42);
    current.texts[0].citation_id = "recaptured".into();
    current.texts[0].structure["ref"] = json!("recaptured");
    assert!(current_core_material(&original, &current));
    current.texts[0].structure["parent"] = json!("p2");
    assert!(!current_core_material(&original, &current));
    current.texts[0].structure["parent"] = json!("p1");
    current.texts[0].structure["ref"] = json!("another-fragment");
    assert!(!current_core_material(&original, &current));
    current.texts[0].structure["ref"] = json!("recaptured");
    current.texts[0].text = "不能先口述。".into();
    assert!(!current_core_material(&original, &current));
    assert!(!current_core_material(&manifest, &current));
}

#[test]
fn equal_parent_text_cannot_substitute_another_direct_parent() {
    let cleaned = clean("我家也是");
    let current = Current {
        source: Uuid::from_u128(4),
        raw: "我家也是",
        cleaned: &cleaned,
        speaker: None,
        confirmed_parent: Some("parent-2"),
        parent_text: Some("有思路却写不下来"),
        parent_source: Some(Uuid::from_u128(5)),
        is_reply: true,
    };
    let parent = old::ParentContext::Available {
        research_text: "有思路却写不下来".into(),
    };
    assert!(!compatible_parent(&parent, Some("parent-1"), &current));
    assert!(compatible_parent(&parent, Some("parent-2"), &current));
}

#[test]
fn a_standalone_reply_can_reuse_a_call_that_received_no_parent() {
    let raw = "孩子能讲出口算的做法，落笔时却常常停住";
    let cleaned = clean(raw);
    assert_eq!(cleaned.state, "direct");
    let mut current = Current {
        source: Uuid::from_u128(1),
        raw,
        cleaned: &cleaned,
        speaker: Some("reader"),
        confirmed_parent: None,
        parent_text: None,
        parent_source: None,
        is_reply: true,
    };
    assert!(compatible_parent(&old::ParentContext::None, None, &current));
    current.confirmed_parent = Some("explicit-parent");
    assert!(!compatible_parent(
        &old::ParentContext::None,
        None,
        &current
    ));
    let context_only = clean("我家也是");
    current.confirmed_parent = None;
    current.cleaned = &context_only;
    assert!(!compatible_parent(
        &old::ParentContext::None,
        None,
        &current
    ));
}

#[test]
fn offline_duplicates_keep_one_receipt_and_conflicts_stay_waiting() {
    fn candidate(outcome: &str) -> Legacy {
        let request = Uuid::new_v4();
        Legacy {
            state: "reused",
            reason: "legacy_offline_result_verified",
            detail: json!({"request_ref":request,"outcome":outcome}),
            request,
            command: Uuid::new_v4(),
            batch: Uuid::new_v4(),
            item: Uuid::new_v4(),
            input_fingerprint: "frozen-input".into(),
            accepted: Some(request),
            result: Some(json!({"outcome":outcome})),
        }
    }
    let first = candidate("no_signal");
    let retained = first.request;
    let mut duplicates = OfflineCandidates::default();
    duplicates.record(first);
    duplicates.record(candidate("no_signal"));
    assert_eq!(duplicates.finish(None).unwrap().accepted, Some(retained));

    let mut conflict = OfflineCandidates::default();
    conflict.record(candidate("signals"));
    conflict.record(candidate("no_signal"));
    let withheld = conflict.finish(None).unwrap();
    assert_eq!(withheld.reason, "legacy_offline_result_conflict");
    assert_eq!(withheld.state, "waiting");
    assert!(withheld.accepted.is_none());
    assert!(withheld.result.is_none());
}
