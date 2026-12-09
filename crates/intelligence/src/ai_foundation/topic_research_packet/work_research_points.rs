use super::assignment;
use crate::topic_map_research::saved_projection;
use crate::topic_map_research_analysis::{self as analysis, ResearchOutput, research_points};
use linggan_evidence::creator_discovery::Fragment;
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const CONTRACT: &str = "topic-map.work-research-points.v1";

pub(crate) struct Packet {
    pub payload: Value,
    pub schema: Value,
    source: ResearchOutput,
    fragments: Vec<Fragment>,
}

impl Packet {
    pub fn decode(&self, text: &str) -> Result<Value, &'static str> {
        let reply = serde_json::from_str(text).map_err(|_| "output_schema_invalid")?;
        let output = research_points::decode(reply, &self.source, &self.fragments)?;
        Ok(json!({
            "scenes": output.scenes,
            "journey": output.journey,
            "responseMatches": output.response_matches,
            "angles": output.angles,
            "productOpportunities": output.product_opportunities,
            "limitations": output.limitations,
        }))
    }
}

pub(crate) fn prepare(
    domain: Value,
    work: Uuid,
    card: &Value,
    fragments: Vec<Fragment>,
) -> Result<Packet, &'static str> {
    let core = &card["core"];
    let source = saved_projection(core, &fragments)?;
    analysis::validate_output(&source, &fragments, &[])?;
    let units = source
        .discussions
        .iter()
        .map(|discussion| {
            let id = discussion
                .source_unit_id
                .as_deref()
                .ok_or("saved_unit_id_missing")?;
            let key =
                crate::topic_map_core::saved_unit_key(&domain, work, &card["analysisRef"], id);
            Ok((key, discussion.clone()))
        })
        .collect::<Result<Vec<_>, &'static str>>()?;
    let units = assignment::encode_units(core, &fragments, &units)?;
    let schema = research_points::schema();
    let payload = json!({
        "contract": CONTRACT,
        "input": {
            "domain": domain,
            "workSummary": core["summary"]["text"],
            "contentType": core["contentType"],
            "units": units,
        },
        "outputSchema": schema,
        "outputFieldNames": analysis::compact_field_names(),
    });
    Ok(Packet {
        payload,
        schema,
        source,
        fragments,
    })
}
