//! Candidate support is derived from the current qualified decisions in the selected scope.
use super::TopicMapWork;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uuid::Uuid;

#[derive(Default)]
struct Group<'a> {
    works: BTreeSet<Uuid>,
    authors: BTreeSet<(&'a str, &'a str)>,
    examples: BTreeMap<(Uuid, &'a str), &'a Value>,
}

pub(super) fn summarize(rows: &[Value], works: &[TopicMapWork]) -> Vec<Value> {
    let scope: HashMap<_, _> = works.iter().map(|w| (w.work_ref, w)).collect();
    let mut groups: BTreeMap<_, Group> = BTreeMap::new();
    for row in rows {
        let Some(work) = row["workRef"]
            .as_str()
            .and_then(|s| s.parse::<Uuid>().ok())
            .and_then(|id| scope.get(&id))
        else {
            continue;
        };
        let (Some(domain), Some(label), Some(unit)) = (
            row["domainRef"].as_str(),
            row["label"].as_str(),
            row["unitId"].as_str(),
        ) else {
            continue;
        };
        // Combine identical labels. A proposed label never creates a catalog topic.
        let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
        if label.is_empty() {
            continue;
        }
        let group = groups.entry((domain, label)).or_default();
        group.works.insert(work.work_ref);
        if let Some(author) = work.author_external_id.as_deref() {
            group.authors.insert((&work.platform, author));
        }
        group.examples.insert((work.work_ref, unit), row);
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by(|(a, x), (b, y)| y.works.len().cmp(&x.works.len()).then(a.cmp(b)));
    groups.into_iter().map(|((domain, label), group)| json!({
        "domainRef":domain,"label":label,"workRefs":group.works,"authorCount":group.authors.len(),
        "unitCount":group.examples.len(),"supports":group.examples.values().collect::<Vec<_>>()
    })).collect()
}
