//! Decode already-returned v1 receipts against their frozen dispatch context.
use super::*;
use crate::topic_map_research_analysis::{
    ConceptDefinition, ProposedParent, ProposedTopic, TopicMatch, TopicRelation, UnitDecision,
};
use serde::Deserialize;
use std::collections::HashMap;

pub(crate) const CONTRACT: &str = "topic-map.single-pass.v1";
const MAX_NEW_TOPIC_ID: usize = 40;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Output {
    contract: String,
    projection: Value,
    new_topics: Vec<NewTopic>,
    decisions: Vec<WireDecision>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewTopic {
    new_topic_id: String,
    label: String,
    definition: String,
    inclusion_criteria: Vec<String>,
    exclusion_criteria: Vec<String>,
    domain_fit: String,
    domain_reason: String,
    abstraction_reason: String,
    parent: WireParent,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WireParent {
    kind: String,
    topic_ref: Option<Uuid>,
    definition_ref: Option<Uuid>,
    new_topic_id: Option<String>,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WireDecision {
    discussion_index: usize,
    status: String,
    matches: Vec<TopicMatch>,
    new_topic_id: Option<String>,
    relations: Vec<TopicRelation>,
    reason: String,
}

fn concept(topic: &NewTopic) -> ConceptDefinition {
    ConceptDefinition {
        label: topic.label.clone(),
        definition: topic.definition.clone(),
        inclusion_criteria: topic.inclusion_criteria.clone(),
        exclusion_criteria: topic.exclusion_criteria.clone(),
        domain_fit: topic.domain_fit.clone(),
        domain_reason: topic.domain_reason.clone(),
        abstraction_reason: topic.abstraction_reason.clone(),
    }
}

/// Local ids exist only inside this response; acceptance receives ordinary database-facing proposals.
/// A topic referenced only as another topic's parent still carries its own parent chain.
struct ProposedTopics {
    valid: HashMap<String, ProposedTopic>,
    errors: HashMap<String, &'static str>,
}

fn proposed_topics(new_topics: &[NewTopic]) -> Result<ProposedTopics, &'static str> {
    let mut by_id = HashMap::new();
    for topic in new_topics {
        if topic.new_topic_id.trim().is_empty()
            || topic.new_topic_id.chars().count() > MAX_NEW_TOPIC_ID
        {
            return Err("new_topic_id_invalid");
        }
        if by_id.insert(topic.new_topic_id.as_str(), topic).is_some() {
            return Err("new_topic_id_duplicate");
        }
    }
    let mut built = HashMap::new();
    let mut errors = HashMap::new();
    for id in by_id.keys() {
        if let Err(reason) = build_topic(id, &by_id, &mut Vec::new(), &mut built) {
            errors.insert((*id).to_owned(), reason);
        }
    }
    Ok(ProposedTopics {
        valid: built,
        errors,
    })
}

fn build_topic(
    id: &str,
    topics: &HashMap<&str, &NewTopic>,
    stack: &mut Vec<String>,
    built: &mut HashMap<String, ProposedTopic>,
) -> Result<ProposedTopic, &'static str> {
    if let Some(topic) = built.get(id) {
        return Ok(topic.clone());
    }
    if stack.iter().any(|ancestor| ancestor.as_str() == id) {
        return Err("new_topic_parent_cycle");
    }
    let topic = *topics.get(id).ok_or("new_topic_parent_unknown")?;
    stack.push(id.to_owned());
    let parent = build_parent(topic, topics, stack, built)?;
    stack.pop();
    let proposed = ProposedTopic {
        label: topic.label.clone(),
        definition: topic.definition.clone(),
        inclusion_criteria: topic.inclusion_criteria.clone(),
        exclusion_criteria: topic.exclusion_criteria.clone(),
        domain_fit: topic.domain_fit.clone(),
        domain_reason: topic.domain_reason.clone(),
        abstraction_reason: topic.abstraction_reason.clone(),
        parent,
    };
    built.insert(id.to_owned(), proposed.clone());
    Ok(proposed)
}

fn build_parent(
    topic: &NewTopic,
    topics: &HashMap<&str, &NewTopic>,
    stack: &mut Vec<String>,
    built: &mut HashMap<String, ProposedTopic>,
) -> Result<ProposedParent, &'static str> {
    let parent = &topic.parent;
    match parent.kind.as_str() {
        "root" => {
            if parent.topic_ref.is_some()
                || parent.definition_ref.is_some()
                || parent.new_topic_id.is_some()
            {
                return Err("new_topic_parent_reference_ambiguous");
            }
            Ok(ProposedParent {
                kind: "root".into(),
                topic_ref: None,
                definition_ref: None,
                proposal: None,
                ancestor: None,
                reason: parent.reason.clone(),
            })
        }
        "existing" => {
            let (Some(topic_ref), Some(definition_ref)) = (parent.topic_ref, parent.definition_ref)
            else {
                return Err("new_topic_parent_reference_missing");
            };
            if parent.new_topic_id.is_some() {
                return Err("new_topic_parent_reference_ambiguous");
            }
            Ok(ProposedParent {
                kind: "existing".into(),
                topic_ref: Some(topic_ref),
                definition_ref: Some(definition_ref),
                proposal: None,
                ancestor: None,
                reason: parent.reason.clone(),
            })
        }
        "newTopic" => {
            let id = parent
                .new_topic_id
                .as_deref()
                .ok_or("new_topic_parent_reference_missing")?;
            if parent.topic_ref.is_some() || parent.definition_ref.is_some() {
                return Err("new_topic_parent_reference_ambiguous");
            }
            if id == topic.new_topic_id {
                return Err("new_topic_parent_self");
            }
            let parent_topic = *topics.get(id).ok_or("new_topic_parent_unknown")?;
            let resolved = build_topic(id, topics, stack, built)?;
            let ancestor = (resolved.parent.kind != "root").then(|| Box::new(resolved.parent));
            Ok(ProposedParent {
                kind: "proposed".into(),
                topic_ref: None,
                definition_ref: None,
                proposal: Some(concept(parent_topic)),
                ancestor,
                reason: parent.reason.clone(),
            })
        }
        _ => Err("new_topic_parent_kind_invalid"),
    }
}

fn expand_decision(
    wire: WireDecision,
    units: &[(String, analysis::Discussion)],
    proposed: &HashMap<String, ProposedTopic>,
) -> Result<UnitDecision, &'static str> {
    let (unit_id, _) = units
        .get(wire.discussion_index)
        .ok_or("discussion_index_invalid")?;
    let proposed_topic = match wire.new_topic_id.as_deref() {
        Some(id) => Some(
            proposed
                .get(id)
                .ok_or("new_topic_reference_unknown")?
                .clone(),
        ),
        None => None,
    };
    let mut relations = wire.relations;
    // The single declared parent is reflected on every decision that reuses this new topic.
    if let Some(topic) = &proposed_topic
        && topic.parent.kind == "existing"
        && let (Some(topic_ref), Some(definition_ref)) =
            (topic.parent.topic_ref, topic.parent.definition_ref)
        && !relations
            .iter()
            .any(|relation| relation.topic_ref == topic_ref)
    {
        relations.push(TopicRelation {
            topic_ref,
            definition_ref,
            relation: "narrower".into(),
            reason: topic.parent.reason.clone(),
        });
    }
    Ok(UnitDecision {
        unit_id: unit_id.clone(),
        status: wire.status,
        matches: wire.matches,
        proposed_topic,
        relations,
        reason: wire.reason,
    })
}

/// Rejects contradictory replies for the same stable unit; identical repeats are one decision.
fn insert_decision(
    decisions: &mut Vec<UnitDecision>,
    decision: UnitDecision,
) -> Result<(), &'static str> {
    if let Some(previous) = decisions
        .iter()
        .find(|item| item.unit_id == decision.unit_id)
    {
        return (serde_json::to_value(previous).ok() == serde_json::to_value(&decision).ok())
            .then_some(())
            .ok_or("resolution_unit_decision_conflict");
    }
    decisions.push(decision);
    Ok(())
}

pub(crate) fn validate(
    text: &str,
    input: &ResearchInput,
    context: &Value,
) -> Result<Value, &'static str> {
    let wire: Output = serde_json::from_str(text).map_err(|_| "output_schema_invalid")?;
    if wire.contract != CONTRACT
        || wire
            .decisions
            .iter()
            .any(|decision| decision.status == "unmatched")
    {
        return Err("output_contract_invalid");
    }
    let comment = comments::is_comment(input);
    if comment
        && wire.new_topics.iter().any(|t| {
            !wire
                .decisions
                .iter()
                .any(|d| d.new_topic_id.as_deref() == Some(t.new_topic_id.as_str()))
        })
    {
        return Err("comment_topic_creation_forbidden");
    }
    let projection: Option<ResearchOutput> = match context["mode"].as_str() {
        Some("author") => {
            let draft =
                analysis::decode_compact_output(&wire.projection.to_string(), &input.fragments)
                    .map_err(|e| e.code)?;
            analysis::validate_output(&draft, &input.fragments, &[])?;
            analysis::validate_context_links(&draft, &input.fragments, &input.comment_study)?;
            Some(draft)
        }
        Some("reassignment") if wire.projection.is_null() => Some(
            serde_json::from_value(context["projection"].clone())
                .map_err(|_| "topic_dependency_failed")?,
        ),
        Some("comment") if wire.projection.is_null() => None,
        _ => return Err("output_schema_invalid"),
    };
    // Author decisions index the model's own projection; other modes index the supplied unit list.
    let (indexed, units) = match context["mode"].as_str() {
        Some("author") => {
            let projection = projection.as_ref().ok_or("output_schema_invalid")?;
            let indexed = crate::topic_map_core::indexed_units(input, &projection.discussions);
            let units =
                crate::topic_map_core::units_for_discussions(input, &projection.discussions);
            (indexed, units)
        }
        Some("comment" | "reassignment") => {
            let discussions = if comment {
                comments::discussions(input)
            } else {
                projection
                    .as_ref()
                    .ok_or("output_schema_invalid")?
                    .discussions
                    .clone()
            };
            let units = crate::topic_map_core::units_for_discussions(input, &discussions);
            let ids = context["unitIds"]
                .as_array()
                .ok_or("topic_dependency_failed")?;
            if ids.len() != units.len() {
                return Err("topic_dependency_failed");
            }
            let indexed = ids
                .iter()
                .zip(units.iter())
                .map(|(id, (_, discussion))| {
                    (
                        id.as_str().unwrap_or_default().to_owned(),
                        discussion.clone(),
                    )
                })
                .collect::<Vec<_>>();
            (indexed, units)
        }
        _ => return Err("output_schema_invalid"),
    };
    let proposed = proposed_topics(&wire.new_topics)?;
    // A broken local parent can invalidate a whole dependent branch. Preserve siblings only
    // when a returned decision names that branch; unowned broken definitions fail the packet.
    let mut referenced: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for decision in &wire.decisions {
        let mut next = decision.new_topic_id.as_deref();
        while let Some(id) = next {
            if !referenced.insert(id) {
                break;
            }
            next = wire
                .new_topics
                .iter()
                .find(|t| t.new_topic_id == id)
                .and_then(|t| t.parent.new_topic_id.as_deref());
        }
    }
    if let Some(reason) = proposed
        .errors
        .iter()
        .find_map(|(id, reason)| (!referenced.contains(id.as_str())).then_some(*reason))
    {
        return Err(reason);
    }
    let mut decisions = Vec::new();
    let mut early_rejections = std::collections::BTreeMap::new();
    for decision in wire.decisions {
        let (unit, _) = indexed
            .get(decision.discussion_index)
            .ok_or("discussion_index_invalid")?;
        let result = if comment
            && (decision.status == "new"
                || decision.new_topic_id.is_some()
                || !decision.relations.is_empty())
        {
            Err("comment_topic_creation_forbidden")
        } else {
            if let Some(reason) = decision
                .new_topic_id
                .as_ref()
                .and_then(|id| proposed.errors.get(id))
            {
                Err(*reason)
            } else {
                expand_decision(decision, &indexed, &proposed.valid)
            }
        };
        match result {
            Ok(value) if !early_rejections.contains_key(unit) => {
                insert_decision(&mut decisions, value)?
            }
            Err(reason)
                if !decisions.iter().any(|d| &d.unit_id == unit)
                    && !early_rejections.contains_key(unit) =>
            {
                early_rejections.insert(unit.clone(), reason);
            }
            _ => return Err("resolution_unit_coverage_mismatch"),
        }
    }
    complete_resolution(
        CONTRACT,
        projection.as_ref(),
        decisions,
        early_rejections,
        &units,
        context,
    )
}

#[cfg(test)]
mod tests;
