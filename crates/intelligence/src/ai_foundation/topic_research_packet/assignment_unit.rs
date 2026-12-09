//! A transport unit shares one complete catalog, but its decisions belong to individual windows.
use super::{Packet, ResearchInput, assignment, invalid};
use crate::ai_foundation::store::FoundationError;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;

pub(crate) const CONTRACT: &str = "topic-map.assignment-unit.v1";
pub(crate) const MAX_SOURCES: usize = 6;
pub(crate) const INPUT_TARGET: u64 = 64_000;
pub(crate) const OUTPUT_TARGET: usize = 32_000;

pub(crate) async fn source_packet(
    tx: &mut Transaction<'_, Postgres>,
    window_ref: Uuid,
    input: &ResearchInput,
    catalog: &Value,
) -> Result<Packet, FoundationError> {
    assignment::prepare_with_catalog(tx, window_ref, input, catalog.clone()).await
}

pub(crate) fn assemble(sources: &[(Uuid, Packet)]) -> Result<Packet, FoundationError> {
    let (_, first) = sources.first().ok_or_else(invalid)?;
    if sources.len() > MAX_SOURCES {
        return Err(invalid());
    }
    let mut wire = Vec::with_capacity(sources.len());
    let mut frozen = Vec::with_capacity(sources.len());
    let mut max_decisions = 0;
    for (i, (window, source)) in sources.iter().enumerate() {
        if source.context["candidates"] != first.context["candidates"]
            || source.context["mode"] != first.context["mode"]
        {
            return Err(invalid());
        }
        let source_key = format!("s{}", i + 1);
        let units = wire_units(source)?;
        max_decisions = max_decisions.max(units.len());
        wire.push(json!({"sourceKey":source_key,"units":units}));
        let mut context = source.context.clone();
        context
            .as_object_mut()
            .ok_or_else(invalid)?
            .remove("candidates");
        context["recall"]["assignmentContract"] = json!(CONTRACT);
        frozen.push(json!({"sourceKey":source_key,"windowRef":window,"context":context}));
    }
    let decision = first.schema["properties"]["decisions"]["items"].clone();
    let schema = json!({"type":"object","additionalProperties":false,"required":["contract","sources"],
    "properties":{
      "contract":{"type":"string","enum":[CONTRACT]},
      "sources":{"type":"array","minItems":sources.len(),"maxItems":sources.len(),"items":{
        "type":"object","additionalProperties":false,"required":["sourceKey","decisions"],
        "properties":{"sourceKey":{"type":"string"},"decisions":{"type":"array","maxItems":max_decisions,"items":decision}}
      }}
    }});
    let first_input = &first.payload["input"];
    let criteria = if first.context["mode"] == "comment" {
        include_str!("assignment_criteria_comment.txt").trim()
    } else {
        first_input["assignmentCriteria"]
            .as_str()
            .ok_or_else(invalid)?
    };
    Ok(Packet {
        payload: json!({"contract":CONTRACT,"input":{
            "domain":first_input["domain"],"definitions":first_input["definitions"],
            "definitionDefaults":first_input["definitionDefaults"],"assignmentCriteria":criteria,"sources":wire
        },"outputSchema":schema}),
        schema,
        context: json!({"contract":CONTRACT,"candidates":first.context["candidates"],"sources":frozen}),
    })
}

fn wire_units(source: &Packet) -> Result<Vec<Value>, FoundationError> {
    let mut units = source.payload["input"]["units"]
        .as_array()
        .ok_or_else(invalid)?
        .clone();
    let mut aliases = BTreeMap::new();
    for unit in &mut units {
        for citation in unit["evidence"].as_array_mut().ok_or_else(invalid)? {
            let index = citation["fragmentIndex"].as_u64().ok_or_else(invalid)?;
            let reference = citation["sourceRef"].as_str().ok_or_else(invalid)?;
            let next = aliases.len() + 1;
            let alias = aliases.entry(reference.to_owned()).or_insert(next);
            // Comment fragment IDs embed the work and platform comment IDs.
            // Their original values are required only for local acceptance.
            citation["fragmentId"] = json!(format!("f{}", index + 1));
            citation["sourceRef"] = json!(format!("m{alias}"));
        }
    }
    Ok(units)
}

pub(crate) fn within_targets(packet: &Packet, system: &str, instruction: &str) -> bool {
    let prompt = json!({"packet":packet.payload,"instruction":instruction}).to_string();
    let estimate = crate::ai_foundation::transport::estimate_input_tokens(system, &prompt);
    // P0 measured 4,159 output tokens at P90 per comment window. Larger
    // source decision sets also need additional room for citations and reasons.
    let output = packet.payload["input"]["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|source| {
            let decisions = source["units"].as_array().map_or(0, Vec::len);
            4_159.max(decisions * 500)
        })
        .sum::<usize>();
    estimate <= INPUT_TARGET && output <= OUTPUT_TARGET
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    contract: String,
    sources: Vec<Value>,
}

pub(crate) fn reply_sources(
    text: &str,
    context: &Value,
) -> Result<BTreeMap<String, Option<Value>>, &'static str> {
    let reply: Reply = serde_json::from_str(text).map_err(|_| "topic_assignment_unit_invalid")?;
    if reply.contract != CONTRACT || reply.sources.len() > MAX_SOURCES {
        return Err("topic_assignment_unit_invalid");
    }
    let mut map = BTreeMap::new();
    let known = context["sources"]
        .as_array()
        .ok_or("topic_assignment_unit_invalid")?;
    for source in reply.sources {
        let Some(key) = source.get("sourceKey").and_then(Value::as_str) else {
            continue;
        };
        if !known.iter().any(|entry| entry["sourceKey"] == key) {
            continue;
        }
        let valid = source.as_object().is_some_and(|fields| fields.len() == 2)
            && source["decisions"].is_array();
        map.entry(key.to_owned())
            .and_modify(|decision| *decision = None)
            .or_insert_with(|| valid.then(|| source["decisions"].clone()));
    }
    Ok(map)
}

pub(crate) fn source_context(unit: &Value, source: &Value) -> Value {
    let mut context = source["context"].clone();
    context["candidates"] = unit["candidates"].clone();
    context
}

pub(crate) fn validate_source(
    decisions: &Value,
    input: &ResearchInput,
    context: &Value,
) -> Result<Value, &'static str> {
    let per_source = json!({"contract":assignment::CONTRACT,"decisions":decisions,"research":null});
    let parsed = assignment::validate(&per_source.to_string(), input, context)
        .map_err(|_| "topic_assignment_source_invalid")?;
    if parsed.get("rejectedUnits").is_some() && context["mode"] != "author_assignment" {
        return Err("topic_assignment_source_invalid");
    }
    Ok(parsed)
}
