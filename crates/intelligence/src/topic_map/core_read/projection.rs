//! Merge qualified windows without turning a partial task into a saved result.
use super::*;

const ARRAYS: [&str; 6] = [
    "discussions",
    "scenes",
    "responseMatches",
    "angles",
    "productOpportunities",
    "limitations",
];

#[derive(Default)]
struct Projection {
    fragments: Vec<Value>,
    fragment_ids: HashSet<String>,
    units: Vec<Value>,
    unit_ids: HashSet<(Option<Uuid>, String)>,
    arrays: HashMap<&'static str, Vec<Value>>,
    coverage: work_summary::Coverage,
    journey: work_summary::Journey,
    author: bool,
    comments: bool,
}

impl Projection {
    fn add(
        &mut self,
        part: &Window,
        work: Uuid,
        topics: &mut [TopicMapTopic],
        unavailable: &HashSet<Uuid>,
        separate_points: bool,
    ) {
        self.coverage.add(part);
        if !separate_points {
            self.journey.add(part);
        }
        for fragment in &part.input.fragments {
            let owner = fragment_owner(part, fragment);
            if owner == Some(work) {
                self.author |=
                    crate::topic_map_research_analysis::fragment_role(fragment) == "author";
                self.comments |=
                    ["studied_comment", "unresearched_comment"].contains(&fragment.field.as_str());
            }
            if self.fragment_ids.insert(fragment.fragment_id.clone()) {
                let mut value = json!(fragment);
                value["workRef"] = json!(owner);
                self.fragments.push(value);
            }
        }
        self.add_arrays(part, |key| !separate_points || key == "discussions");
        // Comparison analyses retain their cross-work scope; they create no primary-work units.
        if part.is_comparison() {
            return;
        }
        let domain = part.input.domain["domainRef"].as_str().and_then(|d| d.parse().ok());
        for unit in part.core["units"].as_array().into_iter().flatten() {
            let Some(id) = unit["unitId"].as_str() else {
                continue;
            };
            if !self.unit_ids.insert((domain, id.to_owned())) {
                continue;
            }
            let mut unit = units::current_unit(unit, part.result, domain, topics, unavailable);
            unit["researchTaskRef"] = json!(part.task);
            units::attach_membership(&unit, work, topics);
            self.units.push(unit);
        }
    }

    fn add_arrays(&mut self, part: &Window, include: impl Fn(&str) -> bool) {
        let comparison = part
            .is_comparison()
            .then(|| ComparisonScope::from_manifest(&part.manifest, part.input.work.work_ref))
            .flatten();
        let evidence_works = if part.is_comparison() {
            comparison
                .as_ref()
                .map(|scope| scope.selected_work_refs.clone())
                .unwrap_or_default()
        } else {
            vec![part.input.work.work_ref]
        };
        for key in ARRAYS.into_iter().filter(|key| include(key)) {
            for (index, original) in part.output[key]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                let mut value = original.clone();
                if value.is_object()
                    && let Some(scope) = &comparison
                {
                    value["comparisonScope"] = scope.value(part.result);
                }
                if ["angles", "productOpportunities"].contains(&key) {
                    let Some(result) = part.result else {
                        continue;
                    };
                    value["researchResultRef"] = json!(result);
                    value["researchMethodVersion"] = json!(part.method);
                    value["evidenceWorkRefs"] = json!(evidence_works);
                    let field = if key == "angles" {
                        "researchAngleIndex"
                    } else {
                        "researchOpportunityIndex"
                    };
                    value[field] = json!(index);
                }
                let values = self.arrays.entry(key).or_default();
                if !values.contains(&value) {
                    values.push(value);
                }
            }
        }
    }
    fn add_points(&mut self, points: &ResearchPoints) {
        for fragment in &points.fragments {
            self.author |= crate::topic_map_research_analysis::fragment_role(fragment) == "author";
            if self.fragment_ids.insert(fragment.fragment_id.clone()) {
                let mut value = json!(fragment);
                value["workRef"] = json!(points.work_ref);
                self.fragments.push(value);
            }
        }
        if let Some(journey) = work_summary::author_journey_from(&points.output["journey"], &points.fragments) {
            self.journey.add_value(journey);
        }
        for key in ARRAYS.into_iter().filter(|key| *key != "discussions") {
            for (index, item) in points.output[key].as_array().into_iter().flatten().enumerate() {
                let mut value = item.clone();
                if ["angles", "productOpportunities"].contains(&key) {
                    value["researchPointsRef"] = json!(points.request_ref);
                    value["researchMethodVersion"] = json!(points.method);
                    value["evidenceWorkRefs"] = json!([points.work_ref]);
                    let field = if key == "angles" { "researchAngleIndex" } else { "researchOpportunityIndex" };
                    value[field] = json!(index);
                }
                self.arrays.entry(key).or_default().push(value);
            }
        }
    }

}

fn fragment_owner(part: &Window, fragment: &Fragment) -> Option<Uuid> {
    if part.is_comparison() {
        return part.input.coverage["fragmentWorkRefs"][&fragment.fragment_id]
            .as_str()?
            .parse()
            .ok();
    }
    Some(part.input.work.work_ref)
}

#[cfg(test)]
pub(super) fn project_work(
    work: &mut TopicMapWork,
    parts: Vec<Window>,
    topics: &mut [TopicMapTopic],
    unavailable: &HashSet<Uuid>,
) -> Vec<Value> {
    project_work_with_points(work, parts, &[], topics, unavailable)
}

pub(super) fn project_work_with_points(
    work: &mut TopicMapWork,
    mut parts: Vec<Window>,
    points: &[ResearchPoints],
    topics: &mut [TopicMapTopic],
    unavailable: &HashSet<Uuid>,
) -> Vec<Value> {
    parts.sort_by(|a, b| {
        b.time
            .cmp(&a.time)
            .then(b.result.cmp(&a.result))
            .then(b.task.cmp(&a.task))
    });
    use crate::topic_map_research_analysis::{AUTHOR_ASSIGNMENT_METHOD, METHOD_VERSION};
    let mut separate_domains: HashSet<_> = points.iter().map(|p| p.domain_ref).collect();
    separate_domains.extend(parts.iter().filter(|part| part.method == AUTHOR_ASSIGNMENT_METHOD)
        .filter_map(|part| part.input.domain["domainRef"].as_str()?.parse::<Uuid>().ok()));
    let resolved_domains: HashSet<_> = points.iter().map(|p| p.domain_ref).collect();
    let mut fallback_domains = HashSet::new();
    let legacy: Vec<_> = parts.iter().filter(|part| {
        !part.is_comparison() && !part.is_partial() && part.current_coverage_eligible
        && part.method == METHOD_VERSION && !part.core["researchFailure"].is_string()
        && part.manifest["inputContract"] == crate::topic_map_research::CORE_INPUT_CONTRACT
    }).filter_map(|part| {
        let domain: Uuid = part.input.domain["domainRef"].as_str()?.parse().ok()?;
        (separate_domains.contains(&domain) && !resolved_domains.contains(&domain)
            && fallback_domains.insert(domain)).then(|| (domain, part.clone()))
    }).collect();
    let split_author = |part: &Window| {
        !part.is_comparison()
            && part.manifest["inputContract"] == crate::topic_map_research::CORE_INPUT_CONTRACT
            && part.input.domain["domainRef"].as_str().and_then(|s| s.parse::<Uuid>().ok())
                .is_some_and(|domain| separate_domains.contains(&domain))
    };
    // One current accepted revision owns each source window. Changing the model
    // or its wording cannot turn an older analysis into additional discussions.
    // History and saved results keep their immutable individual references.
    let v7_cores: HashSet<_> = parts.iter().filter(|part| part.method == AUTHOR_ASSIGNMENT_METHOD && part.result.is_some())
        .filter_map(author_core_identity).collect();
    let mut source_windows = HashSet::new();
    parts.retain(|part| {
        if part.method == METHOD_VERSION && author_core_identity(part).is_some_and(|core| v7_cores.contains(&core)) {
            return false;
        }
        part.is_comparison()
            || source_windows.insert((part.input.domain["domainRef"].as_str().map(str::to_owned), work_summary::semantic_window_key(&part.input)))
    });
    let latest = parts.first();
    if latest.is_none() && points.is_empty() {
        return vec![];
    }
    let mut projection = Projection::default();
    for part in &parts {
        projection.add(part, work.work_ref, topics, unavailable, split_author(part));
    }
    for (_, old) in &legacy {
        projection.add_arrays(old, |key| key != "discussions");
        projection.journey.add(old);
        for fragment in &old.input.fragments {
            if projection.fragment_ids.insert(fragment.fragment_id.clone()) {
                let mut value = json!(fragment);
                value["workRef"] = json!(old.input.work.work_ref);
                projection.fragments.push(value);
            }
        }
    }
    for result in points {
        projection.add_points(result);
    }
    let mut output = latest.map_or_else(|| json!({}), |part| part.output.clone());
    for key in ARRAYS {
        output[key] = json!(projection.arrays.remove(key).unwrap_or_default());
    }
    output["journey"] = points.iter().find_map(|p| work_summary::author_journey_from(&p.output["journey"], &p.fragments))
        .or_else(|| legacy.iter().find_map(|(_, old)| work_summary::author_journey(old)))
        .or_else(|| parts.iter().filter(|p| !split_author(p)).find_map(work_summary::author_journey))
        .cloned()
        .unwrap_or_else(partial::pending_journey);
    let candidates = candidates(work.work_ref, &projection.units, &parts);
    let completed: Vec<_> = parts.iter().filter_map(|p| p.result).collect();
    let partial_tasks: Vec<_> = parts
        .iter()
        .filter(|p| p.is_partial() || p.core["researchFailure"].is_string())
        .map(|p| p.task)
        .collect();
    work.research = Some(json!({"resultRef":completed.first(),"resultRefs":completed,
        "researchFailures":parts.iter().filter_map(|p|Some(json!({"taskRef":p.task,"reason":p.core["researchFailure"].as_str()?}))).collect::<Vec<_>>(),"partialTaskRefs":partial_tasks,"state":if partial_tasks.is_empty(){"available"}else{"partial"},
        "readable":true,"authorSourceState":if work.readable || projection.author{"available"}else{"source_unavailable"},
        "commentSourceState":if projection.comments{"available"}else{"source_unavailable"},
        "methodVersion":latest.map(|p| p.method.as_str()).or_else(|| points.first().map(|p| p.method.as_str())),
        "createdAt":latest.map(|p| p.time.as_str()).or_else(|| points.first().map(|p| p.time.as_str())),
        "contentPatterns":patterns::project(&parts),"output":output,"fragments":projection.fragments,
        "core":{"methodVersion":crate::topic_map_core::METHOD_VERSION,"coverage":projection.coverage.value(),"units":projection.units}}));
    if let Some(research) = &mut work.research {
        let mut states: Vec<_> = points.iter().map(|p| json!({
            "domainRef":p.domain_ref,"researchPointsRef":p.request_ref,"coreRef":p.core_ref,"coreRevisionRef":p.revision_ref,
            "state":if p.current_revision { "current" } else { "previous_revision" }
        })).collect();
        states.extend(legacy.iter().map(|(domain, p)| json!({
            "domainRef":domain,"researchResultRef":p.result,"state":"legacy"
        })));
        let mut pending: Vec<_> = separate_domains.difference(&resolved_domains)
            .filter(|domain| !fallback_domains.contains(domain)).copied().collect();
        pending.sort_unstable();
        states.extend(pending.into_iter().map(|domain| json!({"domainRef":domain,"state":"pending"})));
        if !states.is_empty() {
            research["researchPoints"] = json!(states);
        }
    }
    projection.journey.apply(work);
    candidates
}

fn author_core_identity(part: &Window) -> Option<(String, String)> {
    if part.is_comparison() || part.manifest["inputContract"] != crate::topic_map_research::CORE_INPUT_CONTRACT {
        return None;
    }
    Some((
        part.input.domain["domainRef"].as_str()?.to_owned(),
        part.manifest["coverage"]["coreRef"].as_str()?.to_owned(),
    ))
}

fn candidates(work: Uuid, units: &[Value], parts: &[Window]) -> Vec<Value> {
    units.iter().filter(|u| u["status"] == "unmatched")
        .filter_map(|unit| {
            let label = unit["candidateLabel"].as_str()?;
            let part = parts.iter().find(|p| p.current_coverage_eligible && unit["researchTaskRef"] == json!(p.task))?;
            Some(json!({"domainRef":part.input.domain["domainRef"],"label":label,"workRef":work,
                "unitId":unit["unitId"],"statement":unit["statement"],"reason":unit["reason"],
                "evidence":unit["evidence"],"resultRef":unit["researchResultRef"],"taskRef":part.task}))
        }).collect()
}
