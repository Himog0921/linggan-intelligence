//! Evidence units and explicit concept decisions. Recall is never an admission rule.
#[cfg(test)]
#[path = "topic_map_core/acceptance.rs"]
mod acceptance;
#[cfg(test)]
pub(crate) use acceptance::{Acceptance, accept_in};
#[path = "topic_map_core/recall.rs"]
mod recall;
pub(crate) use recall::{catalog, qualified_catalog_in};
#[cfg(test)]
pub(crate) use recall::catalog_in;
#[path = "topic_map_core/source_qualification.rs"]
mod source_qualification;
#[cfg(test)]
pub(crate) use source_qualification::load_page_inputs;
pub(crate) use source_qualification::{
    core_window, definition_dependencies, qualify_definitions_and_inputs_in,
    unavailable_definitions, unavailable_definitions_in,
};

use crate::{
    topic_map_research::ResearchInput,
    topic_map_research_analysis::{Discussion, ResearchOutput},
};
use linggan_evidence::creator_discovery::hash;
use serde_json::{Value, json};
use uuid::Uuid;

pub const METHOD_VERSION: &str = "topic-map.core.v2";

/// Source coordinates, roles and statement identify a discussion, not its batch or display name.
pub(crate) fn units(input: &ResearchInput, output: &ResearchOutput) -> Vec<(String, Discussion)> {
    units_for_discussions(input, &output.discussions)
}
pub(crate) fn saved_unit_key(domain: &Value, work: Uuid, core: &Value, unit: &str) -> String {
    hash(&json!({"domain":domain["domainRef"],"work":work,"core":core,"savedUnit":unit}).to_string())
}
/// Stable identity for one discussion; repeated calls return the same unit key.
pub(crate) fn unit_identity(input: &ResearchInput, discussion: &Discussion) -> String {
    if let Some(unit) = &discussion.source_unit_id {
        return saved_unit_key(&input.domain, input.work.work_ref, &input.coverage["coreRef"], unit);
    }
    let mut evidence: Vec<String> = discussion
        .evidence
        .iter()
        .filter_map(|c| {
            input.fragments.iter().find(|f| f.fragment_id == c.fragment_id).map(|f| {
                let quote: String = f.text.chars().skip(c.start.saturating_sub(f.start)).take(c.end.saturating_sub(c.start)).collect();
                json!({"source":crate::topic_map_research::semantic_source_identity(input,f),
                    "start":c.start,"end":c.end,"textHash":hash(&quote)}).to_string()
            })
        })
        .collect();
    evidence.sort();
    evidence.dedup();
    hash(
        &json!({"domain":input.domain["domainRef"],"work":input.work.work_ref,"evidence":evidence,
            "statement":discussion.statement.split_whitespace().collect::<Vec<_>>().join(" "),
            "speaker":discussion.speaker_role,"role":discussion.evidence_role,"method":METHOD_VERSION})
            .to_string(),
    )
}
/// One entry per supplied discussion, index-aligned even when identities repeat.
pub(crate) fn indexed_units(
    input: &ResearchInput,
    discussions: &[Discussion],
) -> Vec<(String, Discussion)> {
    discussions
        .iter()
        .map(|d| (unit_identity(input, d), d.clone()))
        .collect()
}
pub(crate) fn units_for_discussions(
    input: &ResearchInput,
    discussions: &[Discussion],
) -> Vec<(String, Discussion)> {
    let mut seen = std::collections::HashSet::new();
    indexed_units(input, discussions)
        .into_iter()
        .filter(|(key, _)| seen.insert(key.clone()))
        .collect()
}

pub(crate) fn concept_identity(
    definition: &str,
    included: &[String],
    excluded: &[String],
) -> String {
    let normalize = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let mut included: Vec<_> = included.iter().map(|s| normalize(s)).collect();
    let mut excluded: Vec<_> = excluded.iter().map(|s| normalize(s)).collect();
    included.sort();
    included.dedup();
    excluded.sort();
    excluded.dedup();
    hash(
        &json!({"definition":normalize(definition),"included":included,"excluded":excluded})
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identical_boundary_deduplicates_across_labels_but_different_boundaries_do_not() {
        let a = concept_identity(
            "开始任务遇到困难",
            &["开始前迟迟无法行动".into()],
            &["已经开始后分心".into()],
        );
        assert_eq!(
            a,
            concept_identity(
                " 开始任务遇到困难 ",
                &["开始前迟迟无法行动".into()],
                &["已经开始后分心".into()]
            )
        );
        assert_ne!(
            a,
            concept_identity(
                "任务持续困难",
                &["已经开始后分心".into()],
                &["开始前迟迟无法行动".into()]
            )
        );
        assert_ne!(
            concept_identity(
                "not able",
                &["explicit condition".into()],
                &["other condition".into()]
            ),
            concept_identity(
                "notable",
                &["explicit condition".into()],
                &["other condition".into()]
            )
        );
    }
}
