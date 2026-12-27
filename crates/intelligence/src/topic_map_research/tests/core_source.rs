use super::*;
use crate::content_understanding::{accept, tests::fixture as core_fixture};

fn with_cards() -> ResearchInput {
    let mut input = input(vec![
        source("body", "不应重复送入模型的原材料", 21),
        source("unresearched_comment", "仅评论提出的新方向", 22),
    ]);
    let (draft, snapshot, generation) = core_fixture();
    let accepted = accept(draft, &snapshot, &generation).unwrap();
    input.coverage["availableCores"] = json!([accepted["card"]]);
    input
}
#[test]
fn core_input_keeps_real_text_offsets_and_derived_image_anchor() {
    let original = with_cards();
    let core = from_core(&original, None).unwrap();
    assert_eq!(core.fragments.len(), 2);
    assert_eq!(core.comment_study, json!([]));
    assert!(!core.fragments.iter().any(|f| f.text.contains("仅评论")));
    let text = &core.fragments[0];
    assert_eq!(text.text, "合成材料");
    assert_eq!(text.start, 11); // canonical source start 7 + 前🙂段，
    assert_eq!(text.end, 15);
    let image = &core.fragments[1];
    assert_eq!(image.field, "core_image_evidence");
    assert_eq!(image.source_ref, Uuid::from_u128(4));
    assert_eq!(image.start, 0);
    assert_eq!(
        image.structure["anchor"]["sourceRef"],
        json!(Uuid::from_u128(3))
    );
    assert_eq!(image.structure["anchor"]["verification"], "model_read");
    assert_eq!(image.speaker, "unconfirmed"); // image anchor overrides author knowledge unit
    let windows = research_windows(&core);
    assert_eq!(windows.len(), 1);
    let manifest = reference_manifest(&windows[0]);
    assert_eq!(manifest["inputContract"], CORE_INPUT_CONTRACT);
    assert_eq!(manifest["coverage"]["coreRef"], json!(Uuid::from_u128(4)));
    let restored = restore_scoped_window(&[original], Uuid::from_u128(1), &manifest).unwrap();
    assert_eq!(restored.hash, windows[0].hash);
}
#[test]
fn frozen_core_is_not_replaced_by_latest_and_missing_core_never_falls_back() {
    let mut input = with_cards();
    let windows = research_windows(&from_core(&input, None).unwrap());
    let manifest = reference_manifest(&windows[0]);
    let mut new = input.coverage["availableCores"][0].clone();
    new["analysisRef"] = json!(Uuid::from_u128(99));
    input.coverage["availableCores"]
        .as_array_mut()
        .unwrap()
        .insert(0, new.clone());
    assert_eq!(
        from_core(&input, None).unwrap().coverage["coreRef"],
        new["analysisRef"]
    );
    let restored = restore_scoped_window(&[input.clone()], Uuid::from_u128(1), &manifest).unwrap();
    assert_eq!(restored.coverage["coreRef"], json!(Uuid::from_u128(4)));
    input.coverage["availableCores"] = json!([new]);
    assert!(restore_scoped_window(&[input.clone()], Uuid::from_u128(1), &manifest).is_none());
    input.coverage["availableCores"] = json!([]);
    assert!(from_core(&input, None).is_none());
}
#[test]
fn core_summary_changes_identity_and_legacy_windows_still_restore() {
    let mut original = with_cards();
    let first = from_core(&original, None).unwrap();
    original.coverage["availableCores"][0]["core"]["summary"]["text"] = json!("更新摘要");
    let second = from_core(&original, None).unwrap();
    assert_ne!(first.hash, second.hash);
    let old = input(vec![source("body", "历史原文", 31)]);
    let window = research_windows(&old).remove(0);
    assert!(
        restore_scoped_window(&[old], Uuid::from_u128(1), &reference_manifest(&window)).is_some()
    );
}

#[test]
fn core_window_restoration_is_independent_of_replaced_comment_inventory() {
    let mut full = with_cards();
    full.comment_study = json!([{"researchState":"accepted","signals":[{"kind":"synthetic"}]}]);
    update_source_coverage(&mut full);
    let mut scoped = full.clone();
    scoped.fragments.retain(|f| f.field == "body");
    scoped.comment_study = json!([]);
    update_source_coverage(&mut scoped);
    let expected = from_core(&full, None).unwrap();
    let candidate = from_core(&scoped, None).unwrap();
    assert_eq!(expected.hash, candidate.hash);
    assert_eq!(
        reference_manifest(&expected),
        reference_manifest(&candidate)
    );
    for window in research_windows(&expected) {
        let manifest = reference_manifest(&window);
        let restored =
            restore_scoped_window(std::slice::from_ref(&scoped), full.work.work_ref, &manifest)
                .unwrap();
        assert_eq!(window.hash, restored.hash);
        assert_eq!(window.role_metadata, restored.role_metadata);
    }
}
