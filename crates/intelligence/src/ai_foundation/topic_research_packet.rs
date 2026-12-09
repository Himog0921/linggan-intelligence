//! The topic executor consumes one packet and one source-bound decision contract.
mod assignment;
pub(crate) mod assignment_unit;
pub(crate) mod work_research_points;
mod single_pass;
pub(crate) use assignment::{CONTRACT as ASSIGNMENT_CONTRACT, prepare};

pub use assignment::replay_author;

use super::{store::FoundationError, topic_comment_source as comments};
use crate::{
    topic_map_research::ResearchInput,
    topic_map_research_analysis::{self as analysis, ResearchOutput},
};
use analysis::{ResolutionOutput, UnitDecision};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone)]
pub(crate) struct Packet {
    pub payload: Value,
    pub schema: Value,
    pub context: Value,
}
fn invalid() -> FoundationError {
    FoundationError::AdmissionDenied(vec!["topic_dependency_failed".into()])
}
pub(crate) async fn reassessment_in(
    tx: &mut Transaction<'_, Postgres>,
    window: Uuid,
    input: &ResearchInput,
) -> Result<(ResearchOutput, Option<String>), FoundationError> {
    // Reassignment inherits the outcome of the original, immutable ancillary research.
    let (projection, failure): (Value, Option<String>) = sqlx::query_as(
        "SELECT r.output_json,r.core_json->>'researchFailure' FROM linggan_topic_research_window w
         JOIN linggan_topic_research_result r ON r.window_ref =
           COALESCE((w.input_refs->>'reusedExtractionWindow')::uuid, w.window_ref)
         WHERE w.window_ref=$1",
    )
    .bind(window)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(invalid)?;
    let draft = serde_json::from_value(projection).map_err(|_| invalid())?;
    let projected =
        assignment::reassessment_projection(&input.coverage["core"], &input.fragments, draft)
            .map_err(|_| invalid())?;
    Ok((projected, failure))
}
/// Frozen IDs remain unchanged; withdrawn or superseded candidate text cannot be sent or admitted.
pub(crate) async fn candidate_sources_current(
    tx: &mut Transaction<'_, Postgres>,
    input: &ResearchInput,
    context: &Value,
) -> Result<(), FoundationError> {
    let domain: Uuid = serde_json::from_value(input.domain["domainRef"].clone())
        .map_err(|_| FoundationError::Invalid)?;
    let (qualified, _) = crate::topic_map_core::qualified_catalog_in(tx, domain)
        .await
        .map_err(|e| match e {
            crate::model_settings::ModelError::Database(e) => FoundationError::Database(e),
            _ => invalid(),
        })?;
    if context["candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|candidate| {
            !qualified
                .as_array()
                .unwrap()
                .iter()
                .any(|current| current["definitionRef"] == candidate["definitionRef"])
        })
    {
        return Err(FoundationError::AdmissionDenied(vec![
            "ai_source_unavailable".into(),
        ]));
    }
    Ok(())
}

/// Keep full topic coverage and exact source quotes, with each example limited
/// to the boundary statement and its own citations. Core units and raw anchors
/// are retained by the original research window, where they can be qualified.
fn compact_support_examples(candidate: &mut Value) {
    let Some(examples) = candidate
        .get_mut("supportExamples")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    for example in examples {
        if let Some(example) = example.as_object_mut() {
            example.remove("sourceSnapshot");
            if let Some(evidence) = example.get_mut("evidence").and_then(Value::as_array_mut) {
                for citation in evidence.iter_mut().filter_map(Value::as_object_mut) {
                    citation.remove("anchor");
                    citation.remove("knowledgeUnits");
                }
            }
        }
    }
}

/// A boundary example needs its meaning and source role. The dispatch context retains
/// its stable source, offsets and version for qualification and acceptance.
fn model_definition(definition: &Value) -> Value {
    let mut wire = definition.clone();
    if let Some(object) = wire.as_object_mut() {
        // The immutable definitionRef already identifies its version. Induction history
        // stays in the dispatch context; qualityState carries its semantic consequence.
        object.remove("version");
        object.remove("inductionMethod");
        if object.get("conceptRole").and_then(Value::as_str) == Some("topic") {
            object.remove("conceptRole");
        }
        if object.get("qualityState").and_then(Value::as_str) == Some("current") {
            object.remove("qualityState");
        }
        if object.get("parentTopicRef").is_some_and(Value::is_null) {
            object.remove("parentTopicRef");
        }
    }
    if let Some(examples) = wire
        .get_mut("supportExamples")
        .and_then(Value::as_array_mut)
    {
        for example in examples {
            if let Some(citations) = example.get_mut("evidence").and_then(Value::as_array_mut) {
                for citation in citations.iter_mut().filter_map(Value::as_object_mut) {
                    citation
                        .retain(|key, _| matches!(key.as_str(), "text" | "field" | "speakerRole"));
                }
            }
            if let Some(object) = example.as_object_mut() {
                object.retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "statement" | "speakerRole" | "evidenceRole" | "evidence"
                    )
                });
            }
        }
    }
    wire
}

pub(crate) fn validate(
    text: &str,
    input: &ResearchInput,
    context: &Value,
) -> Result<Value, &'static str> {
    match context["contract"].as_str() {
        Some(assignment::CONTRACT) => assignment::validate(text, input, context),
        Some(single_pass::CONTRACT) => {
            let mut parsed = single_pass::validate(text, input, context)?;
            // Recovery may preserve an independent match. A terminal old reply can no longer
            // publish a proposed topic, even if it arrives after the migration checked dispatch.
            let decisions = parsed["resolution"]["decisions"]
                .as_array_mut()
                .ok_or("output_schema_invalid")?;
            let mut held = Vec::new();
            decisions.retain(|d| {
                if d["status"] == "new" {
                    held.push(
                        json!({"unitId":d["unitId"],"reason":"historical_topic_creation_withheld"}),
                    );
                    return false;
                }
                true
            });
            if !held.is_empty() {
                if decisions.is_empty() {
                    return Err("historical_topic_creation_withheld");
                }
                let rejected = parsed
                    .as_object_mut()
                    .unwrap()
                    .entry("rejectedUnits")
                    .or_insert_with(|| json!([]));
                rejected
                    .as_array_mut()
                    .ok_or("output_schema_invalid")?
                    .extend(held);
            }
            Ok(parsed)
        }
        _ => Err("output_contract_invalid"),
    }
}

fn complete_resolution(
    contract: &str,
    projection: Option<&ResearchOutput>,
    decisions: Vec<UnitDecision>,
    early_rejections: std::collections::BTreeMap<String, &'static str>,
    units: &[(String, analysis::Discussion)],
    context: &Value,
) -> Result<Value, &'static str> {
    let mut resolution = ResolutionOutput {
        contract: analysis::RESOLVE_CONTRACT.into(),
        decisions,
    };
    let mut rejected: Vec<_> = early_rejections
        .iter()
        .map(|(id, reason)| json!({"unitId":id,"reason":reason}))
        .collect();
    let full_error = early_rejections.values().next().copied().or_else(|| {
        analysis::validate_resolution(&resolution, units, &context["candidates"]).err()
    });
    if units.is_empty() {
        if !resolution.decisions.is_empty() || !rejected.is_empty() {
            return Err("resolution_units_invalid");
        }
    } else if let Some(full_error) = full_error {
        // The input projection, every quote, and local parent references have already passed.
        // Only a complete, uniquely identified set of decisions may be split into siblings.
        let by_id: HashMap<_, _> = units.iter().map(|u| (u.0.as_str(), u)).collect();
        if units.len() > analysis::MAX_DISCUSSIONS
            || by_id.len() != units.len()
            || resolution.decisions.len() + early_rejections.len() != units.len()
            || early_rejections
                .keys()
                .any(|id| !by_id.contains_key(id.as_str()))
            || resolution
                .decisions
                .iter()
                .any(|d| !by_id.contains_key(d.unit_id.as_str()))
        {
            return Err(full_error);
        }
        let mut accepted = Vec::new();
        for decision in &resolution.decisions {
            let unit = by_id[decision.unit_id.as_str()];
            let single = ResolutionOutput {
                contract: resolution.contract.clone(),
                decisions: vec![decision.clone()],
            };
            match analysis::validate_resolution(
                &single,
                std::slice::from_ref(unit),
                &context["candidates"],
            ) {
                Ok(()) => accepted.push(decision.clone()),
                Err(reason) => rejected.push(json!({"unitId":decision.unit_id,"reason":reason})),
            }
        }
        if accepted.is_empty() || rejected.is_empty() {
            return Err(full_error);
        }
        resolution.decisions = accepted;
        let accepted_units: Vec<_> = units
            .iter()
            .filter(|u| resolution.decisions.iter().any(|d| d.unit_id == u.0))
            .cloned()
            .collect();
        analysis::validate_resolution(&resolution, &accepted_units, &context["candidates"])?;
    }
    let mut parsed = json!({"contract":contract,"projection":projection,"resolution":resolution});
    if !rejected.is_empty() {
        parsed["rejectedUnits"] = json!(rejected);
    }
    Ok(parsed)
}

pub(crate) async fn publish_in(
    tx: &mut Transaction<'_, Postgres>,
    window: Uuid,
    invocation: Uuid,
    input: &ResearchInput,
    context: &Value,
    parsed: &Value,
) -> Result<(), crate::model_settings::ModelError> {
    use crate::model_settings::ModelError;
    let resolution: ResolutionOutput = serde_json::from_value(parsed["resolution"].clone())
        .map_err(|_| ModelError::InvalidOutput)?;
    let projection: Option<ResearchOutput> = serde_json::from_value(parsed["projection"].clone())
        .map_err(|_| ModelError::InvalidOutput)?;
    let units = if comments::is_comment(input) {
        crate::topic_map_core::units_for_discussions(input, &comments::discussions(input))
    } else {
        crate::topic_map_core::units_for_discussions(
            input,
            &projection
                .as_ref()
                .ok_or(ModelError::InvalidOutput)?
                .discussions,
        )
    };
    let units: Vec<_> = units
        .into_iter()
        .filter(|u| resolution.decisions.iter().any(|d| d.unit_id == u.0))
        .collect();
    let mut accepted = crate::topic_map_core::accept_in(
        tx,
        crate::topic_map_core::Acceptance {
            input,
            task: window,
            invocation,
            units: &units,
            resolution: &resolution,
            candidates: &context["candidates"],
            recall: &context["recall"],
        },
    )
    .await?;
    if parsed["contract"] == assignment::CONTRACT {
        for unit in &mut accepted {
            let id = unit["unitId"].as_str().ok_or(ModelError::InvalidOutput)?;
            let candidate = parsed["candidateLabels"][id].clone();
            unit["candidateLabel"] = candidate;
        }
    }
    let output = if comments::is_comment(input) {
        json!({"contract":comments::CONTRACT,"semanticRequestRef":input.coverage["semanticRequestRef"]})
    } else {
        json!(projection)
    };
    let mut core = json!({"units":accepted});
    if parsed["contract"] == assignment::CONTRACT {
        core["assignmentContract"] = json!(assignment::CONTRACT);
    }
    if let Some(failure) = parsed.get("researchFailure") {
        core["researchFailure"] = failure.clone();
    }
    if let Some(rejected) = parsed.get("rejectedUnits") {
        core["rejectedUnits"] = rejected.clone();
    }
    let method = if input.coverage["assignmentMethodVersion"] == analysis::AUTHOR_ASSIGNMENT_METHOD {
        analysis::AUTHOR_ASSIGNMENT_METHOD
    } else {
        analysis::METHOD_VERSION
    };
    sqlx::query("INSERT INTO linggan_topic_research_result(result_ref,window_ref,invocation_ref,output_json,core_json,method_version) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(Uuid::new_v4()).bind(window).bind(invocation).bind(output).bind(core).bind(method).execute(&mut **tx).await?;
    Ok(())
}
