//! A saved L1 knowledge unit owns its statement and the exact fragments cited by that unit.
use crate::topic_map_research_analysis::{
    Citation, Discussion, Journey, ResearchOutput, fragment_role,
};
use linggan_evidence::creator_discovery::Fragment;
use serde_json::Value;
use std::collections::HashSet;

pub(crate) const SAVED_UNIT_PROJECTION: &str = "topic-map.saved-units.v1";

fn discussion(unit: &Value, fragments: &[Fragment]) -> Result<Discussion, &'static str> {
    let id = unit["id"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("saved_unit_id_missing")?;
    let statement = unit["statement"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("saved_unit_statement_missing")?;
    let refs = unit["evidenceRefs"]
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or("saved_unit_evidence_missing")?;
    let mut evidence = Vec::new();
    let mut speaker = match unit["speakerRole"].as_str() {
        Some(role @ ("author" | "quoted" | "unknown")) => role,
        _ => return Err("saved_unit_speaker_invalid"),
    };
    let mut seen = HashSet::new();
    for reference in refs {
        let key = reference
            .as_str()
            .filter(|id| seen.insert(*id))
            .ok_or("saved_unit_evidence_invalid")?;
        let before = evidence.len();
        for fragment in fragments
            .iter()
            .filter(|f| f.structure["evidenceRef"] == key)
        {
            if !fragment.structure["knowledgeUnits"]
                .as_array()
                .is_some_and(|units| units.contains(unit))
                || fragment.text.is_empty()
                || fragment.end.checked_sub(fragment.start) != Some(fragment.text.chars().count())
            {
                return Err("saved_unit_evidence_invalid");
            }
            if fragment_role(fragment) != speaker {
                speaker = "unknown";
            }
            evidence.push(Citation {
                fragment_id: fragment.fragment_id.clone(),
                start: fragment.start,
                end: fragment.end,
            });
        }
        if evidence.len() == before {
            return Err("saved_unit_evidence_missing");
        }
    }
    Ok(Discussion {
        source_unit_id: Some(id.to_owned()),
        label: statement.chars().take(120).collect(),
        topic_ref: None,
        statement: statement.to_owned(),
        definition: String::new(),
        inclusion_criteria: Vec::new(),
        exclusion_criteria: Vec::new(),
        speaker_role: speaker.to_owned(),
        // The card supplies evidence for its statement; it does not judge its stance on a topic.
        evidence_role: "unassessed".into(),
        evidence,
        rationale: format!("已保存 L1 要点 {id}"),
    })
}

pub(crate) fn saved_projection(
    core: &Value,
    fragments: &[Fragment],
) -> Result<ResearchOutput, &'static str> {
    let rows = core["knowledgeUnits"]
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or("saved_units_missing")?;
    if rows.len() > crate::topic_map_research_analysis::MAX_DISCUSSIONS {
        return Err("saved_unit_count_exceeded");
    }
    let mut ids = HashSet::new();
    let mut discussions = Vec::new();
    for unit in rows {
        let discussion = discussion(unit, fragments)?;
        if !ids.insert(discussion.source_unit_id.clone()) {
            return Err("saved_unit_id_duplicate");
        }
        discussions.push(discussion);
    }
    Ok(ResearchOutput {
        contract: SAVED_UNIT_PROJECTION.into(),
        outcome: "analyzed".into(),
        discussions,
        scenes: vec![],
        journey: Journey {
            main_stage: "unclear".into(),
            involved_stages: vec![],
            overlays: vec![],
            path: "unknown".into(),
            rationale: "本次只判断已保存要点的主题归属。".into(),
            evidence: vec![],
        },
        response_matches: vec![],
        angles: vec![],
        product_opportunities: vec![],
        limitations: vec![],
    })
}

pub(crate) fn validate_saved_projection(
    output: &ResearchOutput,
    fragments: &[Fragment],
) -> Result<(), &'static str> {
    let mut by_id = std::collections::HashMap::new();
    for unit in fragments
        .iter()
        .filter_map(|f| f.structure["knowledgeUnits"].as_array())
        .flatten()
    {
        let id = unit["id"].as_str().ok_or("saved_unit_id_missing")?;
        if by_id
            .insert(id, unit)
            .is_some_and(|previous| previous != unit)
        {
            return Err("saved_unit_id_duplicate");
        }
    }
    let mut rows = Vec::new();
    for d in &output.discussions {
        let id = d.source_unit_id.as_deref().ok_or("saved_unit_id_missing")?;
        rows.push(by_id.remove(id).ok_or("saved_unit_source_mismatch")?);
    }
    if !by_id.is_empty() {
        return Err("saved_unit_coverage_mismatch");
    }
    let core = serde_json::json!({"knowledgeUnits":rows});
    let expected = saved_projection(&core, fragments)?;
    if output.outcome != "analyzed"
        || serde_json::to_value(expected.discussions).ok()
            != serde_json::to_value(&output.discussions).ok()
    {
        return Err("saved_unit_source_mismatch");
    }
    Ok(())
}
