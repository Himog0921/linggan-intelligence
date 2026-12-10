//! One decision over each supplied source unit. The model can only select a frozen definition.
use super::*;
use crate::topic_map_research::{card_fragments, saved_projection};
use linggan_evidence::creator_discovery::Fragment;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

pub(crate) const CONTRACT: &str = "topic-map.assignment.v2";
type Units = Vec<(String, analysis::Discussion)>;

pub(crate) async fn prepare(
    tx: &mut Transaction<'_, Postgres>,
    window: Uuid,
    input: &ResearchInput,
) -> Result<Packet, FoundationError> {
    let domain =
        serde_json::from_value(input.domain["domainRef"].clone()).map_err(|_| invalid())?;
    let catalog = crate::topic_map_core::catalog_in(tx, domain)
        .await
        .map_err(|error| match error {
            crate::model_settings::ModelError::Database(error) => FoundationError::Database(error),
            _ => invalid(),
        })?;
    prepare_with_catalog(tx, window, input, catalog).await
}

pub(super) async fn prepare_with_catalog(
    tx: &mut Transaction<'_, Postgres>,
    window: Uuid,
    input: &ResearchInput,
    catalog: Value,
) -> Result<Packet, FoundationError> {
    let (mode, projection, original_failure) = if comments::is_comment(input) {
        ("comment", None, None)
    } else if input.coverage["reusedExtractionWindow"].is_string() {
        let (draft, failure) = reassessment_in(tx, window, input).await?;
        ("reassignment", Some(draft), failure)
    } else {
        return author_packet(
            &input.domain,
            input.work.work_ref,
            &input.coverage["coreRef"],
            &input.coverage["core"],
            &input.fragments,
            catalog,
        )
        .map(|(packet, _, _)| packet)
        .map_err(|_| invalid());
    };
    let units = source_units(input, projection.as_ref())?;
    let mut packet = build_packet(
        mode,
        &input.domain,
        input.work.work_ref,
        &input.coverage["core"],
        &input.fragments,
        &units,
        projection.as_ref(),
        catalog,
    )
    .map_err(|_| invalid())?;
    if let Some(failure) = original_failure {
        packet.context["researchFailure"] = json!(failure);
    }
    Ok(packet)
}

/// The saved ancillary projection survives reassessment, but the frozen L1 card owns all units.
pub(super) fn reassessment_projection(
    core: &Value,
    fragments: &[Fragment],
    mut previous: ResearchOutput,
) -> Result<ResearchOutput, &'static str> {
    let saved = saved_projection(core, fragments)?;
    previous.contract = saved.contract;
    previous.outcome = saved.outcome;
    previous.discussions = saved.discussions;
    analysis::validate_output(&previous, fragments, &[])?;
    Ok(previous)
}

fn source_units(
    input: &ResearchInput,
    projection: Option<&ResearchOutput>,
) -> Result<Units, FoundationError> {
    if comments::is_comment(input) {
        return Ok(crate::topic_map_core::units_for_discussions(
            input,
            &comments::discussions(input),
        ));
    }
    let projection = projection.ok_or_else(invalid)?;
    analysis::validate_output(projection, &input.fragments, &[]).map_err(|_| invalid())?;
    Ok(crate::topic_map_core::units(input, projection))
}

fn evidence(c: &analysis::Citation, fragments: &[Fragment]) -> Result<Value, &'static str> {
    let (index, f) = fragments
        .iter()
        .enumerate()
        .find(|(_, f)| f.fragment_id == c.fragment_id)
        .ok_or("citation_fragment_not_found")?;
    if c.start < f.start
        || c.end <= c.start
        || c.end > f.end
        || f.end.checked_sub(f.start) != Some(f.text.chars().count())
    {
        return Err("citation_range_invalid");
    }
    let text: String = f
        .text
        .chars()
        .skip(c.start - f.start)
        .take(c.end - c.start)
        .collect();
    let kind = if f.field == "core_image_evidence" {
        f.fragment_id.rsplit('.').next().unwrap_or("observation")
    } else {
        "quote"
    };
    Ok(
        json!({"fragmentIndex":index,"fragmentId":f.fragment_id,"field":f.field,"kind":kind,"speakerRole":analysis::fragment_role(f),
        "sourceRef":f.source_ref,"sourceVersion":f.source_version,"evidenceRef":f.structure["evidenceRef"],
        "start":c.start,"end":c.end,"text":text}),
    )
}

#[allow(clippy::too_many_arguments)]
fn build_packet(
    mode: &str,
    domain: &Value,
    work: Uuid,
    core: &Value,
    fragments: &[Fragment],
    units: &[(String, analysis::Discussion)],
    projection: Option<&ResearchOutput>,
    mut catalog: Value,
) -> Result<Packet, &'static str> {
    let candidates = catalog
        .as_array_mut()
        .ok_or("resolution_candidates_not_array")?;
    for candidate in candidates.iter_mut() {
        compact_support_examples(candidate);
    }
    let mut encoded = Vec::new();
    for (index, (key, discussion)) in units.iter().enumerate() {
        let citations = discussion
            .evidence
            .iter()
            .map(|c| evidence(c, fragments))
            .collect::<Result<Vec<_>, _>>()?;
        if citations.is_empty() {
            return Err("citation_missing");
        }
        let id = discussion.source_unit_id.as_deref();
        let saved = id.and_then(|id| {
            core["knowledgeUnits"]
                .as_array()?
                .iter()
                .find(|u| u["id"] == id)
        });
        encoded.push(json!({"discussionIndex":index,"unitId":key,"sourceUnitId":id,
            "isMainTopic":id.is_some_and(|id|core["mainTopicUnitId"] == id),
            "unitType":saved.map(|u| &u["unitType"]), "assertionKind":saved.map(|u| &u["assertionKind"]),
            "statement":discussion.statement,"speakerRole":discussion.speaker_role,"evidenceRole":discussion.evidence_role,
            "evidence":citations}));
    }
    let schema = output_schema(units.len(), mode == "author");
    let mut payload = json!({"contract":CONTRACT,"input":{"mode":mode,"domain":domain,"workRef":work,"units":encoded,
        "definitions":candidates.iter().map(model_definition).collect::<Vec<_>>(),
        "definitionDefaults":{"conceptRole":"topic","qualityState":"current","parentTopicRef":null},
        "assignmentCriteria":include_str!("assignment_criteria.txt").trim()},"outputSchema":schema});
    if mode == "author" {
        payload["input"]["workSummary"] = core["summary"]["text"].clone();
        payload["input"]["contentType"] = core["contentType"].clone();
        payload["input"]["researchInstructions"] = json!(
            "根据本次窗口中可回读的证据生成场景、旅程、回应、内容角度、产品机会和限制。只输出 outputSchema 规定的 research 字段。f 填本次 units[].evidence[].fragmentIndex，q 必须逐字引用对应 text。材料不足以支持场景、角度或机会时相应数组留空，缺少可辨阶段时，j 仍须包含全部六个字段，如 {\"m\":\"unclear\",\"s\":[],\"o\":[],\"p\":\"unknown\",\"r\":\"材料未说明阶段\",\"e\":[]}。s 是明确涉及的阶段列表；p 按已有受众依据填写。rm 为空。"
        );
        payload["outputFieldNames"] = analysis::compact_field_names();
    }
    let context = json!({"contract":CONTRACT,"mode":mode,"unitIds":units.iter().map(|(id,_)|id).collect::<Vec<_>>(),
        "projection":projection,"candidates":candidates,
        "recall":{"assignmentContract":CONTRACT,"method":"complete_catalog","catalogTopics":candidates.len(),"similarityIsMembership":false}});
    Ok(Packet {
        payload,
        schema,
        context,
    })
}

fn output_schema(count: usize, full_author: bool) -> Value {
    let research = if full_author {
        let mut schema = analysis::compact_output_schema();
        let fields = schema["properties"].as_object_mut().unwrap();
        for key in ["contract", "o", "d"] {
            fields.remove(key);
        }
        fields.get_mut("rm").unwrap()["maxItems"] = json!(0);
        schema["required"] = json!(["s", "j", "rm", "a", "p", "l"]);
        schema
    } else {
        json!({"type":"null"})
    };
    let resolution = analysis::resolution_schema();
    let mut matches =
        resolution["properties"]["decisions"]["items"]["properties"]["matches"].clone();
    matches["maxItems"] = json!(1);
    json!({"type":"object","additionalProperties":false,"required":["contract","decisions","research"],"properties":{"research":research,
        "contract":{"type":"string","enum":[CONTRACT]},
        "decisions":{"type":"array","minItems":count,"maxItems":count,"items":{"type":"object","additionalProperties":false,
            "required":["discussionIndex","status","matches","reason","candidateLabel"],"properties":{
                "discussionIndex":{"type":"integer","minimum":0},
                "status":{"type":"string","enum":["matched","uncertain","unmatched","out_of_scope"]},"matches":matches,
                "reason":{"type":"string","minLength":1,"maxLength":500},
                "candidateLabel":{"anyOf":[{"type":"string","minLength":1,"maxLength":120},{"type":"null"}]}}}}
    }})
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reply {
    contract: String,
    research: Value,
    decisions: Vec<Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Decision {
    #[serde(rename = "discussionIndex")]
    _discussion_index: usize,
    status: String,
    matches: Vec<analysis::TopicMatch>,
    reason: String,
    candidate_label: Value,
}

pub(crate) fn validate(
    text: &str,
    input: &ResearchInput,
    context: &Value,
) -> Result<Value, &'static str> {
    let projection: Option<ResearchOutput> = serde_json::from_value(context["projection"].clone())
        .map_err(|_| "topic_dependency_failed")?;
    let units = source_units(input, projection.as_ref()).map_err(|_| "topic_dependency_failed")?;
    resolve(text, context, &units, projection.as_ref(), &input.fragments)
}

fn full_author_research(
    mut research: Value,
    source: &ResearchOutput,
    fragments: &[Fragment],
) -> Result<ResearchOutput, &'static str> {
    let fields = research.as_object_mut().ok_or("research_output_required")?;
    if fields
        .keys()
        .any(|k| !matches!(k.as_str(), "s" | "j" | "rm" | "a" | "p" | "l"))
    {
        return Err("output_schema_invalid");
    }
    if !fields
        .get("rm")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty)
    {
        return Err("response_commenter_evidence_missing");
    }
    fields.insert("d".into(), json!([]));
    fields.insert("o".into(), json!("analyzed"));
    fields.insert("contract".into(), json!(analysis::COMPACT_EXTRACT_CONTRACT));
    let mut projected =
        analysis::decode_compact_output(&research.to_string(), fragments).map_err(|e| e.code)?;
    projected.contract = source.contract.clone();
    projected.discussions = source.discussions.clone();
    analysis::validate_output(&projected, fragments, &[])?;
    Ok(projected)
}

fn resolve(
    text: &str,
    context: &Value,
    units: &[(String, analysis::Discussion)],
    projection: Option<&ResearchOutput>,
    fragments: &[Fragment],
) -> Result<Value, &'static str> {
    if context["unitIds"] != json!(units.iter().map(|(id, _)| id).collect::<Vec<_>>()) {
        return Err("topic_dependency_failed");
    }
    let reply: Reply = serde_json::from_str(text).map_err(|_| "output_schema_invalid")?;
    if reply.contract != CONTRACT {
        return Err("output_contract_invalid");
    }
    if reply.decisions.len() != units.len() {
        return Err("resolution_unit_coverage_mismatch");
    }
    let mut research_failure = context["researchFailure"].as_str();
    let enriched;
    let projection = if context["mode"] == "author" {
        let source = projection.ok_or("topic_dependency_failed")?;
        // Only the research evidence is separable. A request to change a source discussion
        // or a malformed top-level response still fails its contract.
        let fields = reply
            .research
            .as_object()
            .ok_or("research_output_required")?;
        if fields.len() != 6
            || ["s", "j", "rm", "a", "p", "l"]
                .iter()
                .any(|key| !fields.contains_key(*key))
        {
            return Err("output_schema_invalid");
        }
        enriched = match full_author_research(reply.research, source, fragments) {
            Ok(value) => value,
            Err(code) => {
                research_failure = Some(code);
                let mut partial = source.clone();
                partial.limitations.push(format!(
                    "主题归属已单独校验，附属研究未通过校验（{code}）。"
                ));
                partial
            }
        };
        Some(&enriched)
    } else if reply.research.is_null() {
        projection
    } else {
        return Err("unexpected_research_output");
    };
    let mut seen = HashSet::new();
    let mut decisions = Vec::new();
    let mut rejected = BTreeMap::new();
    let mut labels = BTreeMap::new();
    let versions = analysis::candidate_versions(&context["candidates"])?;
    for raw in reply.decisions {
        let index = raw["discussionIndex"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .ok_or("discussion_index_invalid")?;
        let (id, _) = units.get(index).ok_or("discussion_index_invalid")?;
        if !seen.insert(index) {
            return Err("resolution_unit_decision_duplicate");
        }
        let Ok(mut decision) = serde_json::from_value::<Decision>(raw) else {
            rejected.insert(id.clone(), "output_schema_invalid");
            continue;
        };
        let status = decision.status.as_str();
        if !matches!(
            status,
            "matched" | "uncertain" | "unmatched" | "out_of_scope"
        ) {
            rejected.insert(id.clone(), "assignment_status_invalid");
        } else if decision.matches.len() > 1 {
            rejected.insert(id.clone(), "assignment_multiple_primary");
        } else if status == "unmatched"
            && !decision
                .candidate_label
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= 120)
            || status != "unmatched" && !decision.candidate_label.is_null()
        {
            rejected.insert(id.clone(), "assignment_candidate_label_invalid");
        } else {
            if let [m] = decision.matches.as_mut_slice()
                && status == "matched"
                && !versions.contains_key(&m.topic_ref)
                && versions.get(&m.definition_ref) == Some(&m.topic_ref)
            {
                std::mem::swap(&mut m.topic_ref, &mut m.definition_ref);
            }
            if let Some(label) = decision.candidate_label.as_str() {
                labels.insert(id.clone(), label.trim().to_owned());
            }
            decisions.push(UnitDecision {
                unit_id: id.clone(),
                status: decision.status,
                matches: decision.matches,
                reason: decision.reason,
                proposed_topic: None,
                relations: Vec::new(),
            });
        }
    }
    let mut parsed =
        complete_resolution(CONTRACT, projection, decisions, rejected, units, context)?;
    if let Some(rejected) = parsed["rejectedUnits"].as_array() {
        for id in rejected.iter().filter_map(|item| item["unitId"].as_str()) {
            labels.remove(id);
        }
    }
    parsed["candidateLabels"] = json!(labels);
    if let Some(code) = research_failure {
        parsed["researchFailure"] = json!(code);
    }
    Ok(parsed)
}

/// Resolve all references and stable identities once, independent of the transport or database.
fn author_packet(
    domain: &Value,
    work: Uuid,
    core_ref: &Value,
    core: &Value,
    fragments: &[Fragment],
    catalog: Value,
) -> Result<(Packet, Units, ResearchOutput), &'static str> {
    if !core_ref
        .as_str()
        .is_some_and(|s| Uuid::parse_str(s).is_ok())
    {
        return Err("core_ref_invalid");
    }
    let projection = saved_projection(core, fragments)?;
    analysis::validate_output(&projection, fragments, &[])?;
    let units = projection
        .discussions
        .iter()
        .map(|d| {
            let id = d.source_unit_id.as_deref().ok_or("saved_unit_id_missing")?;
            Ok((
                crate::topic_map_core::saved_unit_key(domain, work, core_ref, id),
                d.clone(),
            ))
        })
        .collect::<Result<Units, &'static str>>()?;
    let packet = build_packet(
        "author",
        domain,
        work,
        core,
        fragments,
        &units,
        Some(&projection),
        catalog,
    )?;
    Ok((packet, units, projection))
}

/// Offline adapter for the same saved-card preparation and decision validator used by the executor.
pub fn replay_author(request: &Value, validate_reply: bool) -> Result<Value, &'static str> {
    let domain = &request["domain"];
    let _: Uuid =
        serde_json::from_value(domain["domainRef"].clone()).map_err(|_| "domain_ref_invalid")?;
    let work: Uuid =
        serde_json::from_value(request["workRef"].clone()).map_err(|_| "work_ref_invalid")?;
    let mut card = request["card"].clone();
    if card["workRef"] != json!(work) {
        return Err("card_work_mismatch");
    }
    let mut fragments = card_fragments(work, &card).ok_or("card_evidence_invalid")?;
    // Scope the already-qualified fragments so shared evidence keeps its original speaker.
    if let Some(id) = request.get("sourceUnitId") {
        let id = id.as_str().ok_or("saved_unit_id_invalid")?;
        let units = card["core"]["knowledgeUnits"]
            .as_array_mut()
            .ok_or("saved_units_missing")?;
        units.retain(|u| u["id"] == id);
        if units.len() != 1 {
            return Err("saved_unit_not_found");
        }
        fragments.retain_mut(|fragment| {
            let Some(owners) = fragment.structure["knowledgeUnits"].as_array_mut() else {
                return false;
            };
            owners.retain(|owner| owner["id"] == id);
            !owners.is_empty()
        });
        card["core"]["summary"] = Value::Null;
        card["core"]["contentType"] = Value::Null;
    }
    let (packet, units, projection) = author_packet(
        domain,
        work,
        &card["analysisRef"],
        &card["core"],
        &fragments,
        request["definitions"].clone(),
    )?;
    if !validate_reply {
        return Ok(packet.payload);
    }
    resolve(
        &request["reply"].to_string(),
        &packet.context,
        &units,
        Some(&projection),
        &fragments,
    )
}

#[cfg(test)]
mod tests;
