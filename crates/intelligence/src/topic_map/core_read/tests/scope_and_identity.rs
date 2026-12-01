use super::*;

#[test]
fn final_scope_counts_units_and_roles_without_display_name_merging() {
    let input = input("body");
    let draft = draft(&input);
    let unit = accepted(&input, &draft, 0, 100);
    let mut challenge = unit.clone();
    challenge["evidenceRole"] = json!("challenge");
    challenge["assignments"] = json!([assignment(200)]);
    let mut first = work(1, true);
    first.research = Some(json!({"core":{"units":[unit.clone(),unit]}}));
    let mut second = work(2, true);
    second.research = Some(json!({"core":{"units":[challenge]}}));
    let mut topics = vec![topic(100), topic(200)];
    // This is the exact final work collection handed to the reader after its filters.
    units::summarize_scope(&[second], &mut topics);
    assert_eq!(topics[0].core["discussionCount"], 0);
    assert_eq!(topics[1].core["discussionCount"], 1);
    assert_eq!(topics[1].core["evidenceRoles"]["challenge"], 1);
    units::summarize_scope(&[first], &mut topics);
    assert_eq!(topics[0].core["discussionCount"], 1);
    assert_eq!(topics[0].core["evidenceRoles"]["support"], 1);
    assert_eq!(topics[1].core["discussionCount"], 0);
    assert_eq!(topics[0].display_name, topics[1].display_name);
}

#[test]
fn matched_discussions_count_unassessed_separately_from_historical_roles() {
    let input = input("body");
    let mut draft = draft(&input);
    let mut material = work(1, true);
    let mut rows = Vec::new();
    for role in ["support", "challenge", "context"] {
        draft.discussions[0].evidence_role = role.into();
        crate::topic_map_research_analysis::validate_output(&draft, &input.fragments, &[]).unwrap();
        let accepted = json!([accepted(&input, &draft, 0, 100)]);
        let restored = partial::accepted_units(&draft, &input, &accepted);
        assert_eq!(restored.len(), 1);
        rows.push(restored[0].1.clone());
    }
    draft.discussions[0].source_unit_id = Some("saved-u1".into());
    draft.discussions[0].evidence_role = "unassessed".into();
    rows.push(accepted(&input, &draft, 0, 100));
    material.research = Some(json!({"core":{"units":rows}}));
    let mut topics = vec![topic(100)];
    units::summarize_scope(&[material], &mut topics);
    assert_eq!(topics[0].core["discussionCount"], 4);
    assert_eq!(
        topics[0].core["evidenceRoles"],
        json!({"support":1,"challenge":1,"context":1,"unassessed":1})
    );
}

#[test]
fn multilabel_counts_once_per_topic_and_work_but_never_counts_unknown_membership() {
    let input = input("body");
    let draft = draft(&input);
    let mut unit = accepted(&input, &draft, 0, 100);
    unit["assignments"] = json!([assignment(100), assignment(100), assignment(200)]);
    let mut first = work(1, true);
    first.research = Some(json!({"core":{"units":[unit.clone()]}}));
    let mut second = work(2, true);
    second.research = first.research.clone();
    let mut unknown = work(3, true);
    unit["status"] = json!("uncertain");
    unknown.research = Some(json!({"core":{"units":[unit]}}));
    let mut topics = vec![topic(100), topic(200)];
    units::summarize_scope(&[first, second, unknown], &mut topics);
    assert_eq!(topics[0].core["discussionCount"], 2);
    assert_eq!(topics[1].core["discussionCount"], 2);
}

#[test]
fn withdrawn_compared_definition_clears_decision_but_preserves_source_discussion() {
    let input = input("body");
    let draft = draft(&input);
    let mut unit = accepted(&input, &draft, 0, 100);
    unit["comparedDefinitionRefs"] = json!([Uuid::from_u128(101), Uuid::from_u128(201)]);
    unit["relations"] = json!([{"topicRef":Uuid::from_u128(200),"definitionRef":Uuid::from_u128(201),
        "relation":"distinct","reason":"已撤回的机密主题定义"}]);
    unit["reason"] = json!("比较后排除了已撤回的机密主题定义");
    unit["recall"] = json!({"candidateLabel":"已撤回的机密主题定义"});
    unit["proposedTopic"] = json!({"abstractionReason":"已撤回的机密主题定义"});
    unit["hierarchy"] = json!({"parentTopicRef":Uuid::from_u128(200),"parentDefinitionRef":Uuid::from_u128(201),"reason":"已撤回的机密主题定义"});
    let mut topics = vec![topic(100), topic(200)];
    units::apply_rule(
        &mut topics[1],
        Some((vec!["机密纳入".into()], vec!["机密排除".into()])),
        true,
    );
    let current = units::current_unit(
        &unit,
        Some(Uuid::from_u128(7)),
        None,
        &topics,
        &HashSet::from([Uuid::from_u128(201)]),
    );
    assert_eq!(current["status"], "uncertain");
    assert_eq!(current["assignments"], json!([]));
    assert_eq!(current["relations"], json!([]));
    assert!(current.get("recall").is_none());
    assert!(current.get("hierarchy").is_none());
    assert!(current.get("proposedTopic").is_none());
    assert_eq!(current["statement"], unit["statement"]);
    assert_eq!(current["evidence"], unit["evidence"]);
    assert!(!current.to_string().contains("机密主题定义"));
    assert_eq!(topics[1].display_name, "来源受限主题");
    assert_eq!(topics[1].core["sourceState"], "source_unavailable");
    assert_eq!(topics[1].core["inclusionCriteria"], json!([]));
    assert_eq!(topics[1].core["exclusionCriteria"], json!([]));
    assert_eq!(topics[0].core["sourceState"], "available");
}

#[test]
fn current_projection_uses_official_names_for_matching_definition_refs() {
    let old = json!({"status":"matched","assignments":[{"topicRef":Uuid::from_u128(100),
        "definitionRef":Uuid::from_u128(101),"label":"历史名称"}],
        "relations":[{"topicRef":Uuid::from_u128(200),"definitionRef":Uuid::from_u128(201),
        "relation":"narrower","reason":"关系依据"}]});
    let mut topics = [topic(100),topic(200)];
    topics[0].display_name = "当前主题".into();
    topics[1].display_name = "当前关联主题".into();
    let current = units::current_unit(&old, None, None, &topics, &HashSet::new());
    assert_eq!(current["assignments"][0]["label"], "当前主题");
    assert_eq!(current["relations"][0]["displayName"], "当前关联主题");
    assert_eq!(old["assignments"][0]["label"], "历史名称");
}

#[test]
fn frozen_definition_does_not_inherit_current_version_even_with_the_same_label() {
    let frozen = json!({"unitId":"frozen-unit","status":"matched","assignments":[{
        "topicRef":Uuid::from_u128(100),"definitionRef":Uuid::from_u128(101),"label":"同名主题"}],
        "evidence":[],"relations":[]});
    let mut topics = vec![topic(100)];
    topics[0].definition_ref = Uuid::from_u128(102);
    let current = units::current_unit(&frozen, Some(Uuid::from_u128(6)), None, &topics, &HashSet::new());
    assert_eq!(current["status"], "uncertain");
    assert_eq!(current["assignments"], json!([]));
}

#[test]
fn comparison_definition_dependency_withdrawal_hides_only_comparison_result() {
    let unavailable = HashSet::from([Uuid::from_u128(201)]);
    let mut manifest = json!({"coverage":{"kind":"comparison","selectedDiscussions":[{
        "assignments":[assignment(100)],"comparedDefinitionRefs":[Uuid::from_u128(201)]}]}});
    assert!(!load::comparison_definitions_current(
        &manifest,
        &unavailable
    ));
    manifest["coverage"]["kind"] = json!("source");
    assert!(load::comparison_definitions_current(
        &manifest,
        &unavailable
    ));
}

#[test]
fn withdrawn_definition_annotation_cannot_restore_membership_or_old_reason() {
    let mut work = work(1, true);
    work.annotation = Some(
        json!({"topic_ref":Uuid::from_u128(100),"definition_ref":Uuid::from_u128(101),
        "rationale":"旧定义的敏感说明"}),
    );
    work.main_stage = "begin_practice".into();
    work.path = "adult".into();
    units::invalidate_annotation(&mut work, &HashSet::from([Uuid::from_u128(201)]));
    assert!(work.annotation.is_some());
    units::invalidate_annotation(&mut work, &HashSet::from([Uuid::from_u128(101)]));
    assert!(work.annotation.is_none());
    assert_eq!(work.main_stage, "pending");
    assert_eq!(work.path, "unknown");
}

#[test]
fn discovery_groups_count_distinct_works_authors_and_scoped_evidence() {
    let mut first = work(1, true);
    first.author_external_id = Some("same-author".into());
    let mut second = work(2, true);
    second.author_external_id = first.author_external_id.clone();
    let other_platform = { let mut w = work(3, true); w.platform = "douyin".into(); w.author_external_id = first.author_external_id.clone(); w };
    let row = |work: u128, unit: &str, label: &str, domain: &str| json!({
        "domainRef":domain, "label":label, "workRef":Uuid::from_u128(work),
        "unitId":unit, "evidence":[{"fragmentId":"quote","start":0,"end":2}]
    });
    let rows = [
        row(1,"u1","  候选  ","D1"),row(1,"u1","候选","D1"),row(1,"u2","候选","D1"),
        row(2,"u1","候选","D1"),row(3,"u1","候选","D1"),row(4,"u1","候选","D1"),
        row(1,"u3","候选","D2"),row(2,"u2","另一个问题","D1")
    ];
    let groups = crate::topic_map::candidate_groups::summarize(&rows, &[first,second,other_platform]);
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0]["domainRef"], "D1");
    assert_eq!(groups[0]["unitCount"], 4);
    assert_eq!(groups[0]["authorCount"], 2);
    assert_eq!(groups[0]["workRefs"].as_array().unwrap().len(), 3);
    assert_eq!(groups[0]["supports"][0]["evidence"][0]["fragmentId"], "quote");
}

#[test]
fn adding_a_definition_removes_the_outdated_catalog_gap_but_keeps_its_evidence() {
    let domain = Some(Uuid::from_u128(3));
    let unit = json!({"status":"unmatched", "comparedDefinitionRefs":[], "candidateLabel":"课间安排",
        "statement":"作者描述课间安排", "evidence":[{"fragmentId":"source"}]});
    let mut foreign = topic(200);
    foreign.domain_ref = Some(Uuid::from_u128(55));
    assert_eq!(units::current_unit(&unit,None,domain,&[foreign.clone()],&HashSet::new())["status"],"unmatched");
    let stale = units::current_unit(&unit,None,domain,&[topic(100),foreign],&HashSet::new());
    assert_eq!(stale["status"],"uncertain");
    assert!(stale.get("candidateLabel").is_none());
    assert_eq!(stale["evidence"],unit["evidence"]);
}

#[test]
fn candidate_pool_keeps_each_domains_current_l1_once() {
    let first = input("body");
    let mut other = first.clone();
    other.domain["domainRef"] = json!(Uuid::from_u128(4));
    let draft = draft(&first);
    let mut gap = accepted(&first, &draft, 0, 100);
    gap["status"] = json!("unmatched");
    gap["assignments"] = json!([]);
    gap["comparedDefinitionRefs"] = json!([]);
    gap["candidateLabel"] = json!("课间安排");
    let summary = json!({"units":[gap]});
    let first_window = window(first.clone(),json!(draft),summary.clone(),Some(1),"2026-11-19");
    let other_window = window(other,json!(draft),summary.clone(),Some(2),"2026-11-20");
    let mut obsolete = window(first,json!(draft),summary,Some(3),"2026-11-18");
    obsolete.input.fragments[0].text.push('旧');
    obsolete.core["units"][0]["unitId"] = json!("old-unit");
    obsolete.current_coverage_eligible = false;
    let mut item = work(1,true);
    let groups = projection::project_work(&mut item, vec![first_window,other_window,obsolete],&mut [],&HashSet::new());
    assert_eq!(groups.len(),2);
    assert_ne!(groups[0]["domainRef"],groups[1]["domainRef"]);
}
