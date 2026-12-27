use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(test)]
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::insights::research) const DISCOVERY_METHOD: &str = "reader-discovery.r2.1.v1";
const MAX_FIELD: usize = 500;
const MAX_QUOTE: usize = 1000;

pub(in crate::insights::research) struct DiscoveryTarget<'a> {
    pub key: &'a str,
    pub raw: &'a str,
    pub clean_state: &'a str,
}

#[cfg(test)]
pub(in crate::insights::research) struct DiscoveryBatch {
    pub accepted: BTreeMap<String, Value>,
    pub rejected: BTreeMap<String, &'static str>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Observation {
    pub material_key: String,
    pub quote: String,
    pub task: Option<Task>,
    pub editorial_use: Option<String>,
    pub limits: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Task {
    pub actor: String,
    pub situation: String,
    pub decision: String,
    pub next_action: String,
    pub answer_boundary: String,
}

#[cfg(test)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOutput {
    observations: Vec<Value>,
}

fn discovery_state(clean_state: &str) -> &str {
    match clean_state {
        "direct" | "ready" => "ready",
        "context" | "needs_context" => "needs_context",
        _ => "raw_only",
    }
}

pub(in crate::insights::research) fn discovery_payload(targets: &[DiscoveryTarget<'_>]) -> Value {
    json!({
        "materials": targets.iter().map(|target| json!({
            "materialKey": target.key,
            "originalText": target.raw,
            "researchTextState": discovery_state(target.clean_state),
        })).collect::<Vec<_>>()
    })
}

pub(in crate::insights::research) fn discovery_schema() -> Value {
    fn object(properties: Value) -> Value {
        let required: Vec<_> = properties.as_object().unwrap().keys().collect();
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": required,
            "properties": properties,
        })
    }
    let text = json!({"type":"string","maxLength":MAX_FIELD});
    let mut task = object(json!({
        "actor": text,
        "situation": text,
        "decision": text,
        "nextAction": text,
        "answerBoundary": text,
    }));
    task["type"] = json!(["object", "null"]);
    let observation = object(json!({
        "materialKey": {"type":"string"},
        "quote": {"type":"string","maxLength":MAX_QUOTE},
        "task": task,
        "editorialUse": {"type":["string","null"],"maxLength":MAX_FIELD},
        "limits": {"type":"array","items":text},
    }));
    object(json!({"observations":{"type":"array","items":observation}}))
}

/// Each observation is checked against its own frozen original. A bad entry only affects
/// its own target. An omitted target is an accepted empty discovery, as the frozen method
/// allows a reply with no observations.
#[cfg(test)]
pub(in crate::insights::research) fn accept_discovery(
    output: &Value,
    targets: &[DiscoveryTarget<'_>],
) -> Result<DiscoveryBatch, &'static str> {
    let output: RawOutput =
        serde_json::from_value(output.clone()).map_err(|_| "discovery_output_invalid")?;
    let mut observations: BTreeMap<_, Vec<Observation>> = targets
        .iter()
        .map(|target| (target.key, Vec::new()))
        .collect();
    let mut invalid = BTreeSet::new();
    for raw in output.observations {
        let Some(target) = raw["materialKey"]
            .as_str()
            .and_then(|key| targets.iter().find(|target| target.key == key))
        else {
            continue;
        };
        let entries = observations.get_mut(target.key).expect("known target");
        match checked_observation(raw, target) {
            Some(entry) if !entries.contains(&entry) => entries.push(entry),
            Some(_) => {}
            None => {
                invalid.insert(target.key);
            }
        }
    }
    let mut result = DiscoveryBatch {
        accepted: BTreeMap::new(),
        rejected: BTreeMap::new(),
    };
    for (key, entries) in observations {
        if entries.is_empty() && invalid.contains(key) {
            result
                .rejected
                .insert(key.to_owned(), "discovery_observation_invalid");
        } else {
            result
                .accepted
                .insert(key.to_owned(), json!({"observations":entries}));
        }
    }
    Ok(result)
}

pub(super) fn checked_observation(raw: Value, target: &DiscoveryTarget<'_>) -> Option<Observation> {
    // Even nullable fields must be present in a provider reply.
    if raw.get("task").is_none() || raw.get("editorialUse").is_none() {
        return None;
    }
    let entry: Observation = serde_json::from_value(raw).ok()?;
    if entry.material_key != target.key
        || unique_span(target.raw, &entry.quote).is_none()
        || !entry.limits.iter().all(|limit| text(limit, MAX_FIELD))
    {
        return None;
    }
    match (&entry.task, &entry.editorial_use) {
        (None, None) if !entry.limits.is_empty() => Some(entry),
        (Some(task), Some(use_))
            if discovery_state(target.clean_state) == "ready"
                && text(use_, MAX_FIELD)
                && [
                    &task.actor,
                    &task.situation,
                    &task.decision,
                    &task.next_action,
                    &task.answer_boundary,
                ]
                .into_iter()
                .all(|field| text(field, MAX_FIELD)) =>
        {
            Some(entry)
        }
        _ => None,
    }
}

fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max
}

/// Unicode scalar offsets into originalText. Check overlapping occurrences as well.
pub(super) fn unique_span(original: &str, quote: &str) -> Option<(usize, usize)> {
    if !text(quote, MAX_QUOTE) || quote.contains(['█', '�']) || original.contains(['█', '�'])
    {
        return None;
    }
    let mut matches = original
        .char_indices()
        .enumerate()
        .filter(|(_, (byte, _))| original[*byte..].starts_with(quote));
    let (start, _) = matches.next()?;
    matches
        .next()
        .is_none()
        .then(|| (start, start + quote.chars().count()))
}
