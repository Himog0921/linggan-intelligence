use super::*;

fn request() -> Value {
    let work = Uuid::from_u128(1);
    let card = json!({"workRef":work,"analysisRef":Uuid::from_u128(2),"generation":{"methodVersion":"synthetic"},
        "core":{"mainTopicUnitId":"u2","knowledgeUnits":[
            {"id":"u1","unitType":"discussion","speakerRole":"author","assertionKind":"author_claim","statement":"两个要点可用同一句话","evidenceRefs":["e1"]},
            {"id":"u2","unitType":"provision","speakerRole":"author","assertionKind":"observation","statement":"两个要点可用同一句话","evidenceRefs":["e1"]},
            {"id":"u3","unitType":"discussion","speakerRole":"author","assertionKind":"observation","statement":"图中有时间安排","evidenceRefs":["e2"]}]},
        "evidence":[{"id":"e1","sourceRef":Uuid::from_u128(3),"sourceVersion":"text-v1","quote":"🙂先开始","start":9,"end":13},
        {"id":"e2","anchorKind":"image","sourceRef":Uuid::from_u128(4),"sourceVersion":"image-v1","modelQuote":null,
         "observation":"图中有时间安排","speakerRole":"unknown"}]});
    let definitions = (0..48u128)
        .map(|i| {
            json!({"topicRef":Uuid::from_u128(i+100),"definitionRef":Uuid::from_u128(i+200),
        "label":format!("目录 {i}"),"definition":format!("边界 {i}")})
        })
        .collect::<Vec<_>>();
    json!({"domain":{"domainRef":Uuid::from_u128(5)},"workRef":work,"card":card,"definitions":definitions})
}

fn decisions(input: &Value) -> Value {
    let d = &input["definitions"][0];
    json!({"contract":CONTRACT,"research":{"s":[],"j":{"m":"unclear","s":[],"o":[],"p":"unknown","r":"没有旅程依据","e":[]},"rm":[],"a":[],"p":[],"l":[]},"decisions":[
        {"discussionIndex":2,"status":"unmatched","matches":[],"reason":"目录缺少该问题","candidateLabel":"日程安排"},
        {"discussionIndex":0,"status":"matched","matches":[{"topicRef":d["topicRef"],"definitionRef":d["definitionRef"],"reason":"片段明确"}],"reason":"符合定义","candidateLabel":null},
        {"discussionIndex":1,"status":"uncertain","matches":[],"reason":"语境不足","candidateLabel":null}]})
}

#[test]
fn saved_card_evidence_survives_reordering_and_distinct_points_keep_distinct_ids() {
    let mut request = request();
    let packet = replay_author(&request, false).unwrap();
    let units = &packet["input"]["units"];
    assert_eq!(packet["input"]["definitions"].as_array().unwrap().len(), 48);
    assert_eq!(units[0]["evidence"][0]["text"], "🙂先开始");
    assert!(
        units
            .as_array()
            .unwrap()
            .iter()
            .all(|unit| unit["evidenceRole"] == "unassessed")
    );
    assert_eq!(units[0]["evidence"][0]["start"], 9);
    assert_eq!(units[1]["sourceUnitId"], "u2");
    assert_eq!(units[1]["isMainTopic"], true);
    assert_ne!(units[0]["unitId"], units[1]["unitId"]);
    assert_eq!(units[2]["evidence"][0]["kind"], "observation");
    assert_eq!(units[2]["speakerRole"], "unknown");
    assert_eq!(units[2]["evidence"].as_array().unwrap().len(), 1);
    request["reply"] = decisions(&request);
    let parsed = replay_author(&request, true).unwrap();
    assert!(
        parsed["projection"]["discussions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|discussion| discussion["evidenceRole"] == "unassessed")
    );
    assert_eq!(
        parsed["candidateLabels"][units[2]["unitId"].as_str().unwrap()],
        "日程安排"
    );
    assert_eq!(
        parsed["resolution"]["decisions"][0]["unitId"],
        units[2]["unitId"]
    );
    request["definitions"].as_array_mut().unwrap().reverse();
    let packet2 = replay_author(&request, false).unwrap();
    assert_eq!(packet2["input"]["units"], *units);
    assert_eq!(replay_author(&request, true).unwrap(), parsed);
    request["card"]["core"]["knowledgeUnits"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(
        replay_author(&request, false).unwrap()["input"]["units"][0]["unitId"],
        units[2]["unitId"]
    );
}

#[test]
fn malformed_membership_never_creates_a_topic_or_contaminates_valid_siblings() {
    let mut request = request();
    let mut reply = decisions(&request);
    let mut run = |reply: &Value| {
        request["reply"] = reply.clone();
        replay_author(&request, true)
    };
    for invalid in ["new", "invented_status"] {
        reply["decisions"][0]["status"] = json!(invalid);
        let parsed = run(&reply).unwrap();
        assert_eq!(
            parsed["rejectedUnits"][0]["reason"],
            "assignment_status_invalid"
        );
        assert_eq!(
            parsed["resolution"]["decisions"].as_array().unwrap().len(),
            2
        );
        assert_eq!(parsed["candidateLabels"], json!({}));
    }
    reply["decisions"][0]["status"] = json!("out_of_scope");
    assert_eq!(
        run(&reply).unwrap()["rejectedUnits"][0]["reason"],
        "assignment_candidate_label_invalid"
    );
    reply["decisions"][0]["candidateLabel"] = Value::Null;
    let ignored = run(&reply).unwrap();
    assert_eq!(
        ignored["resolution"]["decisions"][0]["status"],
        "out_of_scope"
    );
    assert_eq!(ignored["candidateLabels"], json!({}));
    assert!(ignored.get("rejectedUnits").is_none());
    reply["decisions"][0]["status"] = json!("unmatched");
    reply["decisions"][0]["candidateLabel"] = Value::Null;
    assert_eq!(
        run(&reply).unwrap()["rejectedUnits"][0]["reason"],
        "assignment_candidate_label_invalid"
    );
    reply["decisions"][0]["candidateLabel"] = json!("其他方向");
    reply["decisions"][0]["matches"] = reply["decisions"][1]["matches"].clone();
    assert_eq!(run(&reply).unwrap()["candidateLabels"], json!({}));
    reply["decisions"][0]["matches"] = json!([]);
    reply["decisions"][1]["matches"][0]["definitionRef"] = json!(Uuid::from_u128(999));
    assert_eq!(
        run(&reply).unwrap()["rejectedUnits"][0]["reason"],
        "resolution_match_version_mismatch"
    );
    let extra = reply["decisions"][1]["matches"][0].clone();
    reply["decisions"][1]["matches"]
        .as_array_mut()
        .unwrap()
        .push(extra);
    assert_eq!(
        run(&reply).unwrap()["rejectedUnits"][0]["reason"],
        "assignment_multiple_primary"
    );
    reply["decisions"][0]["discussionIndex"] = json!(1);
    assert_eq!(run(&reply), Err("resolution_unit_decision_duplicate"));
    reply["decisions"].as_array_mut().unwrap().pop();
    assert_eq!(run(&reply), Err("resolution_unit_coverage_mismatch"));
}

#[test]
fn saved_unit_with_a_missing_evidence_ref_fails_before_dispatch() {
    let mut request = request();
    request["card"]["core"]["knowledgeUnits"][0]["evidenceRefs"] = json!(["e1", "missing"]);
    assert_eq!(
        replay_author(&request, false),
        Err("saved_unit_evidence_missing")
    );
}

#[test]
fn scoped_author_uses_the_same_schema_and_only_the_selected_points_evidence() {
    let mut request = request();
    request["card"]["core"]["knowledgeUnits"][1]["speakerRole"] = json!("unknown");
    let full = replay_author(&request, false).unwrap();
    request["sourceUnitId"] = json!("u1");
    let packet = replay_author(&request, false).unwrap();
    assert_eq!(packet["input"]["mode"], full["input"]["mode"]);
    assert_eq!(
        packet["input"]["assignmentCriteria"],
        full["input"]["assignmentCriteria"]
    );
    assert_eq!(packet["input"]["units"][0], full["input"]["units"][0]);
    assert_eq!(
        packet["outputSchema"]["properties"]["research"],
        full["outputSchema"]["properties"]["research"]
    );
    assert_eq!(packet["input"]["units"].as_array().unwrap().len(), 1);
    assert!(!packet.to_string().contains("图中有时间安排"));
    let mut reply = decisions(&request);
    reply["decisions"] = json!([reply["decisions"][1]]);
    reply["research"]["s"] = json!([{"l":"任务开始","e":[{"f":0,"q":"🙂先开始"}]}]);
    request["reply"] = reply;
    let result = replay_author(&request, true).unwrap();
    assert_eq!(result["projection"]["scenes"][0]["evidence"][0]["start"], 9);
    assert_eq!(
        result["projection"]["discussions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    request["reply"]["research"]["s"][0]["e"][0]["q"] = json!("别的要点");
    let partial = replay_author(&request, true).unwrap();
    assert_eq!(partial["researchFailure"], "citation_quote_not_found");
    assert_eq!(partial["projection"]["scenes"], json!([]));
    assert_eq!(partial["resolution"]["decisions"][0]["status"], "matched");
    request["reply"]["research"]["d"] = json!([]);
    assert_eq!(replay_author(&request, true), Err("output_schema_invalid"));
}

#[test]
fn historical_two_discussions_are_reassigned_as_all_five_frozen_l1_points() {
    let mut request = request();
    for (id, statement) in [("u4", "第四个已有要点"), ("u5", "第五个已有要点")] {
        let mut next = request["card"]["core"]["knowledgeUnits"][0].clone();
        next["id"] = json!(id);
        next["statement"] = json!(statement);
        request["card"]["core"]["knowledgeUnits"]
            .as_array_mut()
            .unwrap()
            .push(next);
    }
    let card = &request["card"];
    let work = serde_json::from_value(request["workRef"].clone()).unwrap();
    let fragments = card_fragments(work, card).unwrap();
    let expected = saved_projection(&card["core"], &fragments).unwrap();
    let mut old = expected.clone();
    old.contract = analysis::EXTRACT_CONTRACT.into();
    old.discussions.truncate(2);
    for discussion in &mut old.discussions {
        discussion.source_unit_id = None;
        discussion.statement = "旧抽取模型自行归纳的话".into();
    }
    old.limitations.push("原研究的来源限制".into());
    let actual = reassessment_projection(&card["core"], &fragments, old).unwrap();
    assert_eq!(actual.discussions.len(), 5);
    assert_eq!(json!(actual.discussions), json!(expected.discussions));
    assert_eq!(actual.limitations, ["原研究的来源限制"]);
}

#[test]
fn only_an_exact_transposed_frozen_pair_recovers_the_original_assignment() {
    let mut req = request();
    req["reply"] = decisions(&req);
    let expected = replay_author(&req, true).unwrap();
    let original = req["reply"]["decisions"][1]["matches"][0].clone();
    let m = &mut req["reply"]["decisions"][1]["matches"][0];
    m["topicRef"] = original["definitionRef"].clone();
    m["definitionRef"] = original["topicRef"].clone();
    assert_eq!(replay_author(&req, true).unwrap(), expected);

    req["reply"]["decisions"][1]["matches"][0]["definitionRef"] =
        req["definitions"][1]["topicRef"].clone();
    let rejected = replay_author(&req, true).unwrap();
    assert_eq!(
        rejected["rejectedUnits"][0]["reason"],
        "resolution_match_not_candidate"
    );
    assert_eq!(
        rejected["resolution"]["decisions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn malformed_nested_match_is_rejected_only_for_its_own_l1_unit() {
    let mut req = request();
    let mut reply = decisions(&req);
    reply["decisions"][1]["matches"][0]["candidateLabel"] = Value::Null;
    req["reply"] = reply;
    let output = replay_author(&req, true).unwrap();
    assert_eq!(
        output["resolution"]["decisions"].as_array().unwrap().len(),
        2
    );
    assert_eq!(
        output["rejectedUnits"][0]["reason"],
        "output_schema_invalid"
    );
    assert_eq!(output["candidateLabels"].as_object().unwrap().len(), 1);
}
