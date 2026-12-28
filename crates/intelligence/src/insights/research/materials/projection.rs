use super::{
    Field, Search,
    read_graph::{Graph, Revision, core_key},
};
use crate::insights::research::read;
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use std::collections::BTreeSet;
use uuid::Uuid;

fn usage(payload: &Value) -> Value {
    let notes = payload["limits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .chain(payload["answer_scope"].as_str())
        .collect::<Vec<_>>()
        .join("。");
    json!({"decision":payload["decision"],"editorial_use":payload["editorial_use"].as_str().or(payload["next_action"].as_str()),"limits":(!notes.is_empty()).then_some(notes)})
}

fn quotes(
    r: &Revision,
    g: &Graph<'_>,
    profile: Uuid,
    complete: bool,
) -> Option<(Vec<Value>, Vec<Uuid>)> {
    let p = &r.payload;
    let quote_proof = g.proof(r, "quote", false);
    let mut quotes = vec![];
    let mut refs = Vec::new();
    for id in p["source_refs"].as_array().into_iter().flatten() {
        let Ok(id) = serde_json::from_value::<Uuid>(id.clone()) else {
            return None;
        };
        if !r.edges.iter().any(|edge| edge.evidence_ref == Some(id)) {
            return None;
        }
        if !complete && !quote_proof.iter().any(|c| c.evidence == id) {
            return None;
        }
        let e = g.evidence.get(&id).filter(|e| e.profile == Some(profile))?;
        let (Some(text), Some(comment)) = (&e.source.text, &e.source.comment) else {
            return None;
        };
        let before = text["before"].as_str().unwrap_or_default();
        let after = text["after"].as_str().unwrap_or_default();
        let mut contexts = vec![];
        let is_counter = complete
            && r.edges
                .iter()
                .any(|edge| edge.evidence_ref == Some(id) && edge.role == "counter");
        let is_event_context = complete
            && p["event_fragment_key"].as_str().is_some_and(|key| {
                r.edges.iter().any(|edge| {
                    edge.fragment_key == key
                        && edge.evidence_ref == Some(id)
                        && edge.role == "context"
                })
            });
        if is_event_context {
            contexts.push("这条发言用于补充语境。".to_owned());
        } else if is_counter {
            contexts.push("相反情况，单独对照，不并入这段经历。".to_owned());
        }
        let parent = comment.parent_excerpt.as_ref().or_else(|| {
            if !complete {
                return None;
            }
            r.edges
                .iter()
                .filter(|edge| edge.role == "context")
                .filter_map(|edge| g.evidence.get(&edge.evidence_ref?)?.source.comment.as_ref())
                .find(|other| {
                    other.content_public_ref == comment.content_public_ref
                        && other.stable_key == comment.stable_key
                })
                .and_then(|other| other.parent_excerpt.as_ref())
        });
        if let Some(parent) = parent {
            contexts.push(format!("回应的原话「{parent}」"))
        }
        if !before.is_empty() || !after.is_empty() {
            contexts.push(format!(
                "{before}〔{}〕{after}",
                text["quote"].as_str().unwrap_or_default()
            ))
        }
        let role = match (is_event_context, is_counter) {
            (true, _) => "context",
            (false, true) => "counter",
            (false, false) => "support",
        };
        let mut quote = json!({
            "evidence_ref": id,
            "quote": text["quote"],
            "context": (!contexts.is_empty()).then(|| contexts.join("\n")),
            "evidence": read::citation(id, role, e),
        });
        if complete
            && let Some(segment) = p["segments"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|s| s["evidence_ref"] == json!(id))
        {
            for key in [
                "scene",
                "trigger",
                "action",
                "condition",
                "occurred_at",
                "outcome",
                "turn",
            ] {
                quote[key] = segment[key].clone()
            }
        }
        quotes.push(quote);
        refs.push(id);
    }
    if quotes.is_empty() {
        return None;
    }
    Some((quotes, refs))
}

pub(super) fn item(row: &PgRow, r: &Revision, g: &Graph<'_>) -> sqlx::Result<Option<Value>> {
    // A historical work context may expire independently of the reader's literal quote.
    let complete = g.all_sources_visible(r, false);
    let p = &r.payload;
    let profile: Uuid = row.try_get("profile_ref")?;
    let Some((quotes, refs)) = quotes(r, g, profile, complete) else {
        return Ok(None);
    };
    let mut counter = r.edges.iter().any(|e| e.role == "counter") || p["counter"] == true;
    let task_topics: Option<Value> = row.try_get("task_topics")?;
    let mut uses = vec![];
    for id in row.try_get::<Vec<Uuid>, _>("tasks")? {
        if let Some(task) = g.revisions.get(&id)
            && task.domain == r.domain
            && g.all_sources_visible(task, false)
        {
            // A material can play different roles in different tasks. Match the
            // actual task proof to its visible quotes, not quote or context edges
            // from other fragments.
            let links = g
                .proof(task, core_key(task), false)
                .into_iter()
                .filter(|part| refs.contains(&part.evidence))
                .map(|part| (part.evidence, part.role))
                .collect::<BTreeSet<_>>();
            if links.is_empty() {
                continue;
            }
            counter |= links.iter().any(|(_, role)| role == "counter");
            let mut entry = usage(&task.payload);
            entry["on_hold"] = json!(task.payload["disposition"] == "hold");
            entry["evidence"] = json!(
                links
                    .iter()
                    .map(|(id, role)| { json!({"evidence_ref": id, "role": role}) })
                    .collect::<Vec<_>>()
            );
            if let Some(topic) = task_topics.as_ref().and_then(|ids| ids.get(id.to_string())) {
                entry["topic_ref"] = topic.clone();
            }
            if !uses.contains(&entry) {
                uses.push(entry);
            }
        }
    }
    let mut item = json!({"material_ref":r.object_ref,"revision_ref":r.reference,"domain_ref":r.domain,"profile_ref":profile,
 "work_title":row.try_get::<Option<String>,_>("title")?,"original_url":row.try_get::<Option<String>,_>("original_url")?,
 "counter":counter,"bookmarked":row.try_get::<bool,_>("bookmarked")?,"quotes":quotes,"uses":uses});
    for key in [
        "material_kind",
        "statement",
        "scene",
        "condition",
        "action",
        "outcome",
        "trigger",
        "turn",
        "occurred_at",
        "observed_at",
        "relation_state",
        "participants",
    ] {
        item[key] = p[key].clone()
    }
    if !complete {
        item["material_kind"] = json!("quote");
        item["statement"] = item["quotes"][0]["quote"].clone();
        item["relation_state"] = json!("separate");
        item["counter"] = json!(false);
        for key in [
            "scene",
            "condition",
            "action",
            "outcome",
            "trigger",
            "turn",
            "participants",
        ] {
            item[key] = Value::Null
        }
    }
    Ok(Some(item))
}

pub(super) fn matches(q: &Search, item: &Value) -> bool {
    if q.counter && item["counter"] != true {
        return false;
    }
    let Some(needle) = q.q.as_ref().map(|s| s.to_lowercase()) else {
        return true;
    };
    let hit = |v: &Value| {
        v.as_str()
            .is_some_and(|s| s.to_lowercase().contains(&needle))
    };
    let field = |f: Field| match f {
        Field::Work => hit(&item["work_title"]),
        Field::Quote => item["quotes"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|v| hit(&v["quote"])),
        Field::Scene => {
            hit(&item["scene"])
                || hit(&item["trigger"])
                || item["quotes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|quote| hit(&quote["scene"]) || hit(&quote["trigger"]))
        }
        Field::Action => {
            hit(&item["action"])
                || item["quotes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|quote| hit(&quote["action"]))
        }
        Field::Topic => {
            hit(&item["statement"])
                || item["uses"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|v| hit(&v["decision"]) || hit(&v["editorial_use"]))
        }
    };
    match q.field {
        Some(f) => field(f),
        None => [
            Field::Work,
            Field::Quote,
            Field::Scene,
            Field::Action,
            Field::Topic,
        ]
        .into_iter()
        .any(field),
    }
}
