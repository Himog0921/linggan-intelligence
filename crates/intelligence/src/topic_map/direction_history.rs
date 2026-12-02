//! Retain the evidence behind a previously published editorial placement when its research
//! vocabulary is retired. These references never create assignments under a new definition.
#[path = "directions_history_manual.rs"]
mod manual;
use super::directions::{self, Catalog, Direction};
use super::{TopicMapError, TopicMapQuery, TopicMapSnapshot};
use crate::research_text::content_hash;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Citation {
    fragment_id: String,
    source_ref: Uuid,
    source_version: String,
    start: u64,
    end: u64,
    quote_sha256: String,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Witness {
    topic_ref: Uuid,
    definition_ref: Uuid,
    result_ref: Uuid,
    unit_id: String,
    definition_dependencies: BTreeSet<Uuid>,
    evidence_role: String,
    supports_direction_text: bool,
    evidence: Vec<Citation>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReleasedDirection {
    direction_ref: Uuid,
    revision: i64,
    text_fingerprint: String,
    text_definitions: Vec<Uuid>,
    candidate_source: Option<(Uuid, Uuid)>,
    eligible_text: bool,
    evidence_work_refs: Vec<Uuid>,
    works: BTreeMap<Uuid, Vec<Witness>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    manual_works: BTreeMap<Uuid, Vec<manual::ManualWitness>>,
    // A placement with no recoverable authority is recorded for audit only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    unavailable_placements: BTreeMap<Uuid, BTreeSet<(Uuid, Uuid)>>,
}

fn text_fingerprint(d: &Direction) -> String {
    content_hash(
        &json!([
            d.direction_ref,
            d.label,
            d.definition,
            d.text_source,
            d.text_sources,
            d.evidence_work_refs,
            d.candidate_source
        ])
        .to_string(),
    )
}

fn fragments(research: &Value) -> impl Iterator<Item = &Value> {
    research["fragments"].as_array().into_iter().flatten()
}

fn citation(fragment: &Value, start: u64, end: u64) -> Option<Citation> {
    let base = fragment["start"].as_u64()?;
    if start < base || end <= start || end > fragment["end"].as_u64()? {
        return None;
    }
    let text = fragment["text"].as_str()?;
    let quote: String = text
        .chars()
        .skip((start - base) as usize)
        .take((end - start) as usize)
        .collect();
    if quote.chars().count() as u64 != end - start {
        return None;
    }
    Some(Citation {
        fragment_id: fragment["fragmentId"].as_str()?.into(),
        source_ref: serde_json::from_value(fragment["sourceRef"].clone()).ok()?,
        source_version: fragment["sourceVersion"].as_str()?.into(),
        start,
        end,
        quote_sha256: content_hash(&quote),
    })
}

fn witness(
    unit: &Value,
    research: &Value,
    topic: Uuid,
    definition: Uuid,
    text_topic: bool,
) -> Option<Witness> {
    if !matches!(unit["status"].as_str(), Some("matched" | "new"))
        || !unit["assignments"]
            .as_array()?
            .iter()
            .any(|a| a["topicRef"] == json!(topic) && a["definitionRef"] == json!(definition))
    {
        return None;
    }
    let evidence = unit["evidence"]
        .as_array()?
        .iter()
        .map(|c| {
            let f = fragments(research).find(|f| f["fragmentId"] == c["fragmentId"])?;
            citation(f, c["start"].as_u64()?, c["end"].as_u64()?)
        })
        .collect::<Option<Vec<_>>>()?;
    if evidence.is_empty() {
        return None;
    }
    Some(Witness {
        topic_ref: topic,
        definition_ref: definition,
        result_ref: serde_json::from_value(unit["researchResultRef"].clone()).ok()?,
        unit_id: unit["unitId"].as_str()?.into(),
        definition_dependencies: super::core_read::definition_dependencies(unit).collect(),
        evidence_role: unit["evidenceRole"].as_str()?.into(),
        supports_direction_text: text_topic && unit["evidenceRole"] == "support",
        evidence,
    })
}

pub(crate) async fn capture_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    changing: &BTreeSet<Uuid>,
) -> Result<Value, TopicMapError> {
    let Some((revision,sqlx::types::Json(catalog)))=sqlx::query_as::<_,(i64,sqlx::types::Json<Catalog>)>("SELECT revision,catalog FROM linggan_operating_direction_revision WHERE domain_ref=$1 AND state='published' ORDER BY revision DESC LIMIT 1")
        .bind(domain).fetch_optional(&mut **tx).await? else{return Ok(json!([]));};
    if changing.is_empty() {
        return Ok(json!([]));
    }
    let snap = super::read_topic_map_in(
        tx,
        &TopicMapQuery {
            domain_ref: Some(domain),
            ..Default::default()
        },
        None,
    )
    .await?;
    let previous = read_in(tx, domain, &snap).await?;
    let topics: Vec<_> = snap
        .topics
        .iter()
        .filter(|t| directions::available(t, domain))
        .collect();
    let current_candidates = directions::qualified_sources(tx, domain, [&catalog], &snap).await?;
    let mapped = directions::mapped_topics(&catalog, &topics);
    let works: BTreeMap<_, _> = snap.works.iter().map(|w| (w.work_ref, w)).collect();
    let mut archived = Vec::new();
    for d in &catalog.directions {
        let placements: Vec<_> = mapped
            .iter()
            .filter_map(|(direction, topic)| (*direction == d.direction_ref).then_some(*topic))
            .collect();
        if !placements.iter().any(|t| changing.contains(&t.topic_ref))
            && !d.topic_refs.iter().any(|t| changing.contains(t))
            && !d
                .text_source
                .iter()
                .chain(&d.text_sources)
                .any(|(id, _)| changing.contains(id))
        {
            continue;
        }
        let mut history = ReleasedDirection {
            direction_ref: d.direction_ref,
            revision,
            text_fingerprint: text_fingerprint(d),
            candidate_source: d.candidate_source,
            eligible_text: d
                .candidate_source
                .is_none_or(|id| current_candidates.contains(&id))
                || previous.qualifies_text(d),
            text_definitions: d
                .text_source
                .iter()
                .chain(&d.text_sources)
                .map(|(_, def)| *def)
                .collect(),
            evidence_work_refs: d.evidence_work_refs.clone(),
            works: BTreeMap::new(),
            manual_works: BTreeMap::new(),
            unavailable_placements: BTreeMap::new(),
        };
        let text_topics: BTreeSet<_> = d
            .text_source
            .iter()
            .chain(&d.text_sources)
            .map(|(id, _)| *id)
            .collect();
        for topic in placements {
            let mut node = Some(topic.topic_ref);
            let mut ancestors = BTreeSet::new();
            while let Some(id) = node {
                if !ancestors.insert(id) {
                    break;
                }
                node = topics
                    .iter()
                    .find(|t| t.topic_ref == id)
                    .and_then(|t| t.parent_topic_ref);
            }
            let text_topic = !text_topics.is_disjoint(&ancestors);
            for id in &topic.direct_work_refs {
                let research = works
                    .get(id)
                    .filter(|w| w.readable)
                    .and_then(|w| w.research.as_ref());
                let witnesses = research
                    .into_iter()
                    .flat_map(|r| {
                        r["core"]["units"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|u| {
                                witness(u, r, topic.topic_ref, topic.definition_ref, text_topic)
                            })
                    })
                    .collect::<Vec<_>>();
                if witnesses.is_empty()
                    || (text_topic
                        && d.evidence_work_refs.contains(id)
                        && !witnesses.iter().any(|w| w.supports_direction_text))
                {
                    let mut manual_witnesses = Vec::new();
                    if let Some(work) = works.get(id) {
                        manual_witnesses = manual::capture(
                            tx,
                            domain,
                            work,
                            topic.topic_ref,
                            topic.definition_ref,
                            text_topic,
                        )
                        .await?;
                    }
                    if witnesses.is_empty() && manual_witnesses.is_empty() {
                        history
                            .unavailable_placements
                            .entry(*id)
                            .or_default()
                            .insert((topic.topic_ref, topic.definition_ref));
                    }
                    if !manual_witnesses.is_empty() {
                        history
                            .manual_works
                            .entry(*id)
                            .or_default()
                            .extend(manual_witnesses);
                    }
                }
                if !witnesses.is_empty() {
                    history.works.entry(*id).or_default().extend(witnesses);
                }
            }
        }
        // A published description may lose evidence while other placements remain qualified.
        // Preserve each surviving placement; unprovable text must stay redacted.
        if !previous.qualifies_text(d)
            && (history.works.is_empty() && history.manual_works.is_empty()
                || !directions::evidence_current(d, &snap, domain)
                || d.text_source
                    .iter()
                    .chain(&d.text_sources)
                    .any(|(id, def)| {
                        !topics
                            .iter()
                            .any(|t| t.topic_ref == *id && t.definition_ref == *def)
                    })
                || !d.evidence_work_refs.iter().all(|id| {
                    history
                        .works
                        .get(id)
                        .is_some_and(|rows| rows.iter().any(|w| w.supports_direction_text))
                        || history
                            .manual_works
                            .get(id)
                            .is_some_and(|rows| rows.iter().any(|w| w.supports_direction_text))
                }))
        {
            history.eligible_text = false;
        }
        archived.push(history);
    }
    Ok(json!(archived))
}

#[derive(Default)]
pub(super) struct History {
    pub texts: BTreeSet<String>,
    works: BTreeMap<String, BTreeMap<Uuid, Vec<Value>>>,
    archived_work_refs: BTreeMap<String, BTreeSet<Uuid>>,
}
impl History {
    pub fn unavailable_work_count(&self, d: &Direction) -> usize {
        let key = text_fingerprint(d);
        let visible = self.works.get(&key);
        self.archived_work_refs
            .get(&key)
            .into_iter()
            .flatten()
            .filter(|id| !visible.is_some_and(|rows| rows.contains_key(*id)))
            .count()
    }
    pub fn works_for(&self, d: &Direction) -> Option<&BTreeMap<Uuid, Vec<Value>>> {
        self.works.get(&text_fingerprint(d))
    }
    pub fn qualifies_text(&self, d: &Direction) -> bool {
        self.texts.contains(&text_fingerprint(d))
    }
}

pub(super) async fn read_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    snap: &TopicMapSnapshot,
) -> Result<History, TopicMapError> {
    let entries=sqlx::query_scalar::<_,sqlx::types::Json<ReleasedDirection>>("SELECT entry FROM linggan_topic_map_structure_receipt r CROSS JOIN LATERAL jsonb_array_elements(r.receipt->'directionHistory') entry WHERE r.domain_ref=$1 AND r.kind='catalog_publish'")
        .bind(domain).fetch_all(&mut **tx).await?;
    let mut result = History::default();
    if entries.is_empty() {
        return Ok(result);
    }
    let unavailable = crate::topic_map_core::unavailable_definitions_in(tx, Some(domain))
        .await
        .map_err(|e| TopicMapError::Source(e.to_string()))?;
    let research: BTreeMap<_, _> = snap
        .works
        .iter()
        .filter(|w| w.readable)
        .filter_map(|w| Some((w.work_ref, w.research.as_ref()?)))
        .collect();
    use crate::ai_foundation::operating_direction;
    let mut candidate_support = operating_direction::ArchivedSupport::new();
    let mut candidate_texts = Vec::new();
    for sqlx::types::Json(d) in entries {
        let mut qualified = BTreeSet::new();
        let mut visible = false;
        result
            .archived_work_refs
            .entry(d.text_fingerprint.clone())
            .or_default()
            .extend(
                d.works
                    .keys()
                    .chain(d.manual_works.keys())
                    .chain(d.unavailable_placements.keys())
                    .chain(&d.evidence_work_refs)
                    .copied(),
            );
        for (id, manual_witnesses) in &d.manual_works {
            let Some(work) = snap.works.iter().find(|w| w.work_ref == *id && w.readable) else {
                continue;
            };
            let valid = manual::qualified(tx, domain, work, manual_witnesses, &unavailable).await?;
            if !valid.is_empty() {
                visible = true;
                if let Some(source) = d.candidate_source {
                    candidate_support.entry(source).or_default().extend(
                        valid
                            .iter()
                            .filter_map(|w| w.candidate_support_definition().map(|def| (def, *id))),
                    );
                }
                if valid.iter().any(|w| w.supports_direction_text) {
                    qualified.insert(*id);
                }
                result
                    .works
                    .entry(d.text_fingerprint.clone())
                    .or_default()
                    .entry(*id)
                    .or_default()
                    .push(json!({"publishedRevision":d.revision,"witnesses":valid}));
            }
        }
        for (id, witnesses) in d.works {
            let Some(r) = research.get(&id) else { continue };
            let valid: Vec<_> = witnesses
                .iter()
                .filter(|w| {
                    !unavailable.contains(&w.definition_ref)
                        && w.definition_dependencies
                            .iter()
                            .all(|r| !unavailable.contains(r))
                        && w.evidence.iter().all(|c| {
                            fragments(r)
                                .find(|f| {
                                    f["fragmentId"] == c.fragment_id
                                        && f["sourceRef"] == json!(c.source_ref)
                                        && f["sourceVersion"] == c.source_version
                                })
                                .and_then(|f| citation(f, c.start, c.end))
                                .is_some_and(|now| now.quote_sha256 == c.quote_sha256)
                        })
                })
                .collect();
            if !valid.is_empty() {
                visible = true;
                if let Some(source) = d.candidate_source {
                    candidate_support.entry(source).or_default().extend(
                        valid
                            .iter()
                            .filter(|w| w.evidence_role == "support")
                            .map(|w| (w.definition_ref, id)),
                    );
                }
                if valid.iter().any(|w| w.supports_direction_text) {
                    qualified.insert(id);
                }
                result
                    .works
                    .entry(d.text_fingerprint.clone())
                    .or_default()
                    .entry(id)
                    .or_default()
                    .push(json!({"publishedRevision":d.revision,"witnesses":valid}));
            }
        }
        if visible
            && d.eligible_text
            && d.evidence_work_refs.iter().all(|w| qualified.contains(w))
            && d.text_definitions.iter().all(|v| !unavailable.contains(v))
        {
            if let Some(source) = d.candidate_source {
                candidate_texts.push((source, d.text_fingerprint));
            } else {
                result.texts.insert(d.text_fingerprint);
            }
        }
    }
    let verified =
        operating_direction::archived_candidates_in(tx, domain, snap, &candidate_support)
            .await
            .map_err(|e| TopicMapError::Source(e.to_string()))?;
    result.texts.extend(
        candidate_texts
            .into_iter()
            .filter(|(id, _)| verified.contains(id))
            .map(|(_, text)| text),
    );
    Ok(result)
}
