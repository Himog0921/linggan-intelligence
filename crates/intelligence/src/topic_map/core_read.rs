//! Current-source projection of completed windows and independently accepted partial decisions.
use super::*;
use crate::{
    ai_foundation::topic_work_research_points::{self, ResearchPoints},
    topic_map_research::{self, ResearchInput},
};
use linggan_evidence::creator_discovery::Fragment;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use std::collections::{BTreeSet, HashMap, HashSet};

#[path = "core_read/load.rs"]
mod load;
#[path = "core_read/partial.rs"]
mod partial;
#[path = "core_read/patterns.rs"]
mod patterns;
#[path = "core_read/projection.rs"]
mod projection;
#[path = "core_read/units.rs"]
mod units;
pub(super) use units::definition_dependencies;
#[path = "core_read/work_summary.rs"]
mod work_summary;

#[derive(Clone)]
struct Window {
    result: Option<Uuid>,
    task: Uuid,
    method: String,
    time: String,
    input: ResearchInput,
    manifest: Value,
    output: Value,
    core: Value,
    current_coverage_eligible: bool,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ComparisonScope {
    scope_work_refs: Vec<Uuid>,
    selected_work_refs: Vec<Uuid>,
    state: String,
    boundary: String,
}

impl ComparisonScope {
    fn from_manifest(manifest: &Value, primary: Uuid) -> Option<Self> {
        let coverage = &manifest["coverage"];
        let scope: Self = serde_json::from_value(coverage.clone()).ok()?;
        let requested: BTreeSet<_> = scope.scope_work_refs.iter().copied().collect();
        let selected: BTreeSet<_> = scope.selected_work_refs.iter().copied().collect();
        let discussions: BTreeSet<Uuid> = coverage["selectedDiscussions"]
            .as_array()?
            .iter()
            .map(|discussion| discussion["workRef"].as_str()?.parse().ok())
            .collect::<Option<_>>()?;
        if !(1..=10).contains(&requested.len())
            || requested.len() != scope.scope_work_refs.len()
            || selected.len() != scope.selected_work_refs.len()
            || !selected.contains(&primary)
            || !selected.is_subset(&requested)
            || selected != discussions
        {
            return None;
        }
        Some(scope)
    }

    fn value(&self, result: Option<Uuid>) -> Value {
        let mut value = json!(self);
        value["resultRef"] = json!(result);
        value
    }
}

impl Window {
    fn is_comparison(&self) -> bool {
        self.manifest["coverage"]["kind"] == "comparison"
    }
    fn is_partial(&self) -> bool {
        self.result.is_none()
    }
}

pub(super) async fn attach_windows(
    tx: &mut Transaction<'_, Postgres>,
    domain: Option<Uuid>,
    works: &mut [TopicMapWork],
    topics: &mut [TopicMapTopic],
    page_snapshot: Option<&super::page_snapshot::PageSnapshot>,
) -> Result<Vec<Value>, TopicMapError> {
    let ready: bool =
        sqlx::query_scalar("SELECT to_regclass('linggan_topic_map_concept_rule')IS NOT NULL")
            .fetch_one(&mut **tx)
            .await?;
    if !ready {
        return Ok(vec![]);
    }
    let (unavailable, mut windows) =
        load::load_windows(tx, domain, works, topics, page_snapshot).await?;
    units::attach_rules(tx, domain, topics, &unavailable).await?;
    let work_refs: Vec<_> = works.iter().map(|work| work.work_ref).collect();
    let mut points = topic_work_research_points::read_current_in(tx, domain, &work_refs)
        .await
        .map_err(|e| TopicMapError::Source(e.to_string()))?;
    let core_works: HashSet<Uuid> = if let Some(domain) = domain {
        sqlx::query_scalar(
            "SELECT DISTINCT core.work_ref FROM linggan_content_understanding_saved_core core
             JOIN linggan_material_domain_usage usage ON usage.content_public_ref=core.work_ref
             WHERE usage.domain_ref=$1 AND usage.use_kind='domain_research'
               AND core.work_ref=ANY($2::uuid[]) AND core.result IS NOT NULL",
        )
        .bind(domain)
        .bind(&work_refs)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect()
    } else {
        HashSet::new()
    };
    let mut candidates = Vec::new();
    for work in works {
        units::invalidate_annotation(work, &unavailable);
        let parts = windows.remove(&work.work_ref).unwrap_or_default();
        let points = points.remove(&work.work_ref).unwrap_or_default();
        if core_works.contains(&work.work_ref) {
            use crate::topic_map_research_analysis::{AUTHOR_ASSIGNMENT_METHOD, METHOD_VERSION};
            let accepted_author = parts.iter().filter(|part| {
                part.result.is_some() && part.current_coverage_eligible
                    && !part.is_comparison()
                    && part.manifest["inputContract"] == topic_map_research::CORE_INPUT_CONTRACT
                    && [METHOD_VERSION, AUTHOR_ASSIGNMENT_METHOD].contains(&part.method.as_str())
            });
            work.author_research_status = Some(AuthorResearchStatus {
                assignment_pending: accepted_author.clone().next().is_none(),
                research_points_pending: points.is_empty()
                    && !accepted_author.into_iter().any(|part| {
                        part.method == METHOD_VERSION && !part.core["researchFailure"].is_string()
                    }),
            });
        }
        if !parts.is_empty() || !points.is_empty() {
            candidates.extend(projection::project_work_with_points(work, parts, &points, topics, &unavailable));
        }
    }
    Ok(candidates)
}

/// Counters and relations describe exactly the work set returned by this read request.
pub(super) fn summarize_scope(works: &[TopicMapWork], topics: &mut [TopicMapTopic]) {
    units::summarize_scope(works, topics);
}

#[cfg(test)]
#[path = "core_read/tests.rs"]
mod tests;
