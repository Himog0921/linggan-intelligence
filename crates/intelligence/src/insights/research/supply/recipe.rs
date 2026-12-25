use super::{Need, publish::Previous};
use crate::{
    ai_foundation::content_understanding::{
        Packet,
        shared_supply::{CoreSupply, DeepSupply, SubQuestion, default_sub_questions},
    },
    insights::research::source::{SourceSpec, observation_version},
    research_text::content_hash,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct Question {
    pub mode: &'static str,
    pub value: SubQuestion,
    visual: bool,
}

pub(super) struct Plan {
    pub questions: Vec<Question>,
    waits: BTreeMap<String, &'static str>,
    core_gap: Option<&'static str>,
    pub missing_image: bool,
    pub missing_text: bool,
}

impl Plan {
    pub fn new(slot: &str, packet: &Packet, previous: &Previous) -> Self {
        let readable_cover = packet
            .inventory
            .as_array()
            .into_iter()
            .flatten()
            .any(|slot| {
                slot["purpose"] == "cover"
                    && slot["available"] == true
                    && slot["sourceRef"].is_string()
            });
        let has_title = packet
            .snapshot
            .texts
            .iter()
            .any(|source| source.kind == "title");
        let has_body = packet
            .snapshot
            .texts
            .iter()
            .any(|source| source.kind == "body");
        let mut missing_text = false;
        let mut questions = Vec::new();
        match slot {
            "conclusion"
                if !previous.satisfies(slot)
                    || previous.needs_attribution("content_value", "Q3") =>
            {
                if has_title && has_body {
                    questions.push(default_question("content_value", 2));
                } else {
                    missing_text = true;
                }
            }
            "construction" => {
                if !previous.satisfies(slot) || previous.needs_attribution("content_design", "Q2") {
                    if has_body {
                        questions.push(default_question("content_design", 1));
                    } else {
                        missing_text = true;
                    }
                }
                if readable_cover
                    && has_title
                    && (!previous.uses_deep("content_design", "cover_title")
                        || previous.needs_attribution("content_design", "cover_title"))
                {
                    questions.push(cover_question());
                }
                missing_text |= readable_cover && !has_title;
            }
            "expression"
                if !previous.satisfies(slot)
                    || previous.needs_attribution("creation_method", "Q1") =>
            {
                if has_title || has_body || !packet.snapshot.images.is_empty() {
                    questions.push(default_question("creation_method", 0));
                } else {
                    missing_text = true;
                }
            }
            _ => {}
        }
        Self {
            questions,
            waits: BTreeMap::new(),
            core_gap: None,
            missing_image: slot == "construction" && !readable_cover,
            missing_text,
        }
    }

    pub fn core_covers(&mut self, candidates: &[Candidate]) {
        let keys: BTreeSet<_> = candidates
            .iter()
            .map(|fragment| fragment.key.as_str())
            .collect();
        self.questions.retain(|q| {
            q.visual
                || match q.mode {
                    "content_value" => {
                        !keys.contains("core_subject") || !keys.contains("core_delivery")
                    }
                    "content_design" => !keys.contains("core_construction"),
                    _ => true,
                }
        });
    }

    pub fn core_wait(&mut self, reason: &'static str) {
        if !self.questions.is_empty() {
            self.core_gap = Some(reason);
        }
    }

    pub fn answer(&mut self, question: &Question) {
        self.questions.retain(|q| q.value != question.value);
        self.waits.remove(&question.value.id);
    }

    pub fn wait_for(&mut self, question: &Question, reason: &'static str) {
        self.waits
            .entry(question.value.id.clone())
            .or_insert(reason);
    }

    pub fn detail(&self) -> Value {
        let questions: Vec<_> = self
            .questions
            .iter()
            .map(|question| {
                json!({
                    "mode":question.mode,
                    "id":question.value.id,
                    "reason":self.core_gap.or_else(|| self.waits.get(&question.value.id).copied())
                        .unwrap_or("dispatch_closed"),
                })
            })
            .collect();
        let gap = self.missing_image.then_some("missing_image");
        json!({"questions":questions,"visual_gap":gap,"text_gap":self.missing_text.then_some("missing_material")})
    }

    pub fn status(
        &self,
        publication: super::publish::Publication,
    ) -> (&'static str, Option<&'static str>) {
        use super::publish::Publication;
        if publication == Publication::Satisfied {
            return ("reused", None);
        }
        if publication == Publication::Unverified {
            return ("waiting", Some("dependency_unverified"));
        }
        let reason = self
            .core_gap
            .or_else(|| {
                self.waits
                    .values()
                    .copied()
                    .find(|reason| *reason == "ai_prior_dispatch_unresolved")
            })
            .or_else(|| {
                self.waits
                    .values()
                    .copied()
                    .find(|reason| *reason == "joined")
            })
            .or_else(|| self.waits.values().copied().next());
        let reason = match reason {
            Some(reason) => reason,
            None => {
                if self.questions.is_empty() && self.missing_text {
                    "missing_material"
                } else if self.questions.is_empty() && self.missing_image {
                    "missing_image"
                } else if self.questions.is_empty() {
                    "insufficient_evidence"
                } else {
                    "dispatch_closed"
                }
            }
        };
        match reason {
            "joined" => ("joined", None),
            "deep_attempt_finished" | "core_attempt_finished" => ("failed", Some(reason)),
            _ => ("waiting", Some(reason)),
        }
    }

    pub fn visual_pending(&self) -> bool {
        self.questions.iter().any(|question| question.visual)
    }
}

fn default_question(mode: &'static str, index: usize) -> Question {
    Question {
        mode,
        value: default_sub_questions(mode)
            .expect("known mode")
            .remove(index),
        visual: false,
    }
}

pub(super) fn cover_question() -> Question {
    Question {
        mode: "content_design",
        value: SubQuestion {
            id: "cover_title".into(),
            text: "分别遮住标题和封面，可核的图题分工、重复或矛盾是什么？".into(),
        },
        visual: true,
    }
}

#[derive(Clone)]
pub(super) struct Link {
    pub binding: Uuid,
    pub result: Uuid,
    pub invocation: Option<Uuid>,
}

pub(super) struct Candidate {
    pub key: String,
    pub text: String,
    pub claim_kind: &'static str,
    pub sources: Vec<SourceSpec>,
    pub link: Option<Link>,
}

impl Candidate {
    pub fn link(&mut self, binding: Uuid, result: Uuid, invocation: Option<Uuid>) {
        self.link = Some(Link {
            binding,
            result,
            invocation,
        });
    }
}

pub(super) async fn from_core(
    conn: &mut PgConnection,
    need: &Need<'_>,
    packet: &Packet,
    core: &CoreSupply,
) -> sqlx::Result<Vec<Candidate>> {
    let card = &core.card;
    if need.slot == "construction" {
        return Ok(constructed_from_core(conn, need, packet, card)
            .await?
            .into_iter()
            .collect());
    }
    if need.slot != "conclusion" {
        return Ok(Vec::new());
    }
    let mut candidates = Vec::new();
    let units = array(&card["core"]["knowledgeUnits"]);
    for unit in units {
        let is_discussion =
            unit["unitType"] == "discussion" && unit["id"] == card["core"]["mainTopicUnitId"];
        let is_provision = unit["unitType"] == "provision";
        let key = match (is_discussion, is_provision) {
            (true, _) => "core_subject",
            (_, true) => "core_delivery",
            _ => continue,
        };
        if candidates
            .iter()
            .any(|candidate: &Candidate| candidate.key == key)
        {
            continue;
        }
        let Some(statement) = unit["statement"]
            .as_str()
            .filter(|statement| !statement.trim().is_empty())
        else {
            continue;
        };
        let mut sources = Vec::new();
        for reference in array(&unit["evidenceRefs"]) {
            let Some((_, source)) = core_excerpt(conn, need, packet, card, reference).await? else {
                break;
            };
            sources.push(source);
        }
        if sources.is_empty() || sources.len() != array(&unit["evidenceRefs"]).len() {
            continue;
        }
        let mut title = None;
        if is_discussion && !sources.iter().any(|source| source.kind == "title") {
            let Some(source) = packet
                .snapshot
                .texts
                .iter()
                .find(|source| source.kind == "title")
            else {
                continue;
            };
            let Some(original) =
                raw_text(conn, need, "title", source.source_ref, &source.text).await?
            else {
                continue;
            };
            sources.push(original);
            title = Some(source.text.as_str());
        } else if !is_discussion && !sources.iter().any(|source| source.kind == "body") {
            continue;
        }
        let (prefix, kind) = match (key, unit["assertionKind"].as_str()) {
            ("core_subject", Some("author_claim")) => ("作者在原作中主张：", "source_claim"),
            ("core_subject", Some("observation" | "interpretation")) => {
                ("原作讨论：", "research_interpretation")
            }
            ("core_delivery", Some("observation" | "interpretation")) => {
                ("正文实际提供：", "research_interpretation")
            }
            ("core_delivery", Some("author_claim")) => {
                ("在这段正文，可核对作者的主张：", "source_claim")
            }
            _ => continue,
        };
        candidates.push(Candidate {
            key: key.into(),
            text: title.map_or_else(
                || format!("{prefix}{statement}"),
                |title| format!("标题为「{title}」。{prefix}{statement}"),
            ),
            claim_kind: kind,
            sources,
            link: None,
        });
    }
    Ok(candidates)
}

async fn core_excerpt<'a>(
    conn: &mut PgConnection,
    need: &Need<'_>,
    packet: &Packet,
    card: &'a Value,
    reference: &Value,
) -> sqlx::Result<Option<(&'a str, SourceSpec)>> {
    let Some(evidence) = array(&card["evidence"])
        .iter()
        .find(|e| e["id"] == *reference)
    else {
        return Ok(None);
    };
    let Some(text) = packet.snapshot.texts.iter().find(|text| {
        evidence["inputCitationId"].as_str() == Some(text.citation_id.as_str())
            && evidence["sourceRef"]
                .as_str()
                .and_then(|v| v.parse::<Uuid>().ok())
                == Some(text.source_ref)
            && evidence["sourceVersion"].as_str() == Some(text.source_version.as_str())
    }) else {
        return Ok(None);
    };
    let Some(quote) = evidence["quote"].as_str() else {
        return Ok(None);
    };
    Ok(raw_text(conn, need, &text.kind, text.source_ref, quote)
        .await?
        .map(|source| (quote, source)))
}

struct BodyExcerpt<'a> {
    unit: &'a str,
    provision: bool,
    quote: &'a str,
    source: SourceSpec,
}

async fn constructed_from_core(
    conn: &mut PgConnection,
    need: &Need<'_>,
    packet: &Packet,
    card: &Value,
) -> sqlx::Result<Option<Candidate>> {
    let mut passages = Vec::new();
    for unit in array(&card["core"]["knowledgeUnits"]) {
        let Some(id) = unit["id"].as_str() else {
            continue;
        };
        let provision = unit["unitType"] == "provision";
        if !provision
            && !matches!(
                unit["unitType"].as_str(),
                Some("discussion" | "audience_context" | "author_position")
            )
        {
            continue;
        }
        for reference in array(&unit["evidenceRefs"]) {
            if let Some((quote, source)) = core_excerpt(conn, need, packet, card, reference).await?
                && source.kind == "body"
                && quote.chars().count() >= 4
            {
                passages.push(BodyExcerpt {
                    unit: id,
                    provision,
                    quote,
                    source,
                });
            }
        }
    }
    passages.sort_by_key(|excerpt| excerpt.source.locator["start"].as_u64());
    let displayed = if let Some((first, later)) = ordered_passages(&passages) {
        Some((
            format!(
                "正文先呈现「{}」，后面写到「{}」。",
                first.quote, later.quote
            ),
            vec![first.source.clone(), later.source.clone()],
        ))
    } else if card["core"]["contentType"] == "practical_guide" {
        passages
            .into_iter()
            .find(|excerpt| excerpt.provision && explicit_sequence(excerpt.quote))
            .map(|excerpt| {
                (
                    format!("正文用先后顺序组织动作，原文为「{}」。", excerpt.quote),
                    vec![excerpt.source],
                )
            })
    } else {
        None
    };
    Ok(displayed.map(|(text, sources)| Candidate {
        key: "core_construction".into(),
        text,
        claim_kind: "observed_fact",
        sources,
        link: None,
    }))
}

fn ordered_passages<'a, 'q>(
    passages: &'a [BodyExcerpt<'q>],
) -> Option<(&'a BodyExcerpt<'q>, &'a BodyExcerpt<'q>)> {
    for (index, first) in passages.iter().enumerate() {
        let Some(end) = first.source.locator["end"].as_u64() else {
            continue;
        };
        if let Some(later) = passages[index + 1..].iter().find(|later| {
            first.unit != later.unit
                && first.quote != later.quote
                && (first.provision || later.provision)
                && first.source.source_version == later.source.source_version
                && later.source.locator["start"]
                    .as_u64()
                    .is_some_and(|start| end <= start)
        }) {
            return Some((first, later));
        }
    }
    None
}

fn explicit_sequence(quote: &str) -> bool {
    let Some((before, first_and_second)) = quote.split_once('先') else {
        return false;
    };
    let Some((first, second)) = first_and_second.split_once("，再") else {
        return false;
    };
    (before.trim().is_empty() || before.ends_with(['：', ':', '。', '，']))
        && !first.trim().is_empty()
        && !second.trim().is_empty()
}

pub(super) async fn from_deep(
    conn: &mut PgConnection,
    need: &Need<'_>,
    packet: &Packet,
    question: &Question,
    manifest: &Value,
    supply: &DeepSupply,
) -> sqlx::Result<Vec<Candidate>> {
    let Some(findings) = supply.findings.as_ref().and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let question_id = &question.value.id;
    let mut candidates = Vec::new();
    for finding in findings.iter().filter(|finding| {
        array(&finding["answers"])
            .iter()
            .any(|id| id.as_str() == Some(question_id))
    }) {
        let (Some(id), Some(statement)) = (finding["id"].as_str(), finding["statement"].as_str())
        else {
            continue;
        };
        let mut supports = array(&finding["support"]).to_vec();
        if need.slot == "construction"
            && !question.visual
            && (finding["findingType"] != "structure"
                || !matches!(
                    finding["assertionKind"].as_str(),
                    Some("observation" | "interpretation")
                ))
        {
            continue;
        }
        let (text, claim_kind) = match (need.slot, finding["assertionKind"].as_str()) {
            ("expression", Some("transferable_method")) => {
                let basis = array(&finding["basisFindingIds"]);
                if basis.is_empty() {
                    continue;
                }
                for basis_id in basis {
                    if let Some(source) = findings.iter().find(|source| source["id"] == *basis_id) {
                        supports.extend(array(&source["support"]).iter().cloned());
                    }
                }
                let Some(application) = application(finding) else {
                    continue;
                };
                (format!("{statement} {application}"), "editorial_suggestion")
            }
            ("expression", _) => continue,
            (_, Some("observation")) => (statement.to_owned(), "observed_fact"),
            (_, Some("interpretation")) => (statement.to_owned(), "research_interpretation"),
            (_, Some("author_claim")) => (format!("作者主张：{statement}"), "source_claim"),
            _ => continue,
        };
        let (sources, kinds) = deep_sources(conn, need, packet, manifest, &supports).await?;
        if sources.is_empty()
            || sources.len() != supports.len()
            || question.visual && !(kinds.contains("title") && kinds.contains("cover"))
            || need.slot == "conclusion" && !(kinds.contains("title") && kinds.contains("body"))
            || need.slot == "construction" && !question.visual && !kinds.contains("body")
        {
            continue;
        }
        candidates.push(Candidate {
            key: format!("deep:{}:{}:{id}", question.mode, question.value.id),
            text,
            claim_kind,
            sources,
            link: None,
        });
    }
    Ok(candidates)
}

async fn deep_sources(
    conn: &mut PgConnection,
    need: &Need<'_>,
    packet: &Packet,
    manifest: &Value,
    supports: &[Value],
) -> sqlx::Result<(Vec<SourceSpec>, BTreeSet<String>)> {
    let mut sources = Vec::new();
    let mut kinds = BTreeSet::new();
    for support in supports {
        let Some(material) = array(manifest)
            .iter()
            .find(|material| material["id"] == support["materialRef"])
        else {
            break;
        };
        let Some(kind) = material["materialKind"].as_str() else {
            break;
        };
        let Some(source_ref) = material["sourceRef"].as_str().and_then(|r| r.parse().ok()) else {
            break;
        };
        let source = match (kind, support["supportType"].as_str()) {
            ("title" | "body", Some("verbatim_text")) => {
                let Some(quote) = support["excerpt"].as_str() else {
                    break;
                };
                raw_text(conn, need, kind, source_ref, quote).await?
            }
            ("core_evidence", Some("verbatim_text")) => {
                let Some(quote) = support["excerpt"].as_str() else {
                    break;
                };
                let Some(original) = packet.snapshot.texts.iter().find(|text| {
                    text.source_ref == source_ref
                        && material["inputCitationId"].as_str() == Some(text.citation_id.as_str())
                        && material["sourceVersion"].as_str() == Some(text.source_version.as_str())
                }) else {
                    break;
                };
                raw_text(conn, need, &original.kind, source_ref, quote).await?
            }
            ("image" | "cover", Some("visual_observation")) => {
                image(need, packet, material, source_ref)
            }
            _ => None,
        };
        let Some(source) = source else { break };
        kinds.insert(if kind == "cover" {
            "cover".into()
        } else {
            source.kind.clone()
        });
        sources.push(source);
    }
    Ok((sources, kinds))
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn application(finding: &Value) -> Option<String> {
    let application = finding.get("application")?;
    let original = application["originalUse"].as_str()?;
    let method = application["method"].as_str()?;
    let steps: Vec<_> = array(&application["steps"])
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    let when = application["whenToUse"].as_str()?;
    let adapt = application["adaptation"].as_str()?;
    let avoid = application["avoidWhen"].as_str()?;
    Some(format!(
        "原作用法：{original}。可借动作：{method}。步骤：{}。适用条件：{when}。替换示意：{adapt}。不适用：{avoid}。",
        steps.join("；"),
    ))
}

async fn raw_text(
    conn: &mut PgConnection,
    need: &Need<'_>,
    kind: &str,
    source_ref: Uuid,
    quote: &str,
) -> sqlx::Result<Option<SourceSpec>> {
    if !matches!(kind, "title" | "body") || quote.trim().is_empty() {
        return Ok(None);
    }
    for table in ["content_detail", "discovery_finding"] {
        let raw: Option<String> = sqlx::query_scalar(include_str!("../source_text.sql"))
            .bind(need.work)
            .bind(source_ref)
            .bind(kind)
            .bind(table)
            .fetch_optional(&mut *conn)
            .await?;
        if let Some(raw) = raw {
            return Ok(text_spec(need, kind, source_ref, quote, table, &raw));
        }
        if kind == "body" {
            break;
        }
    }
    Ok(None)
}

fn text_spec(
    need: &Need<'_>,
    kind: &str,
    source_ref: Uuid,
    quote: &str,
    table: &str,
    raw: &str,
) -> Option<SourceSpec> {
    let byte = raw.find(quote)?;
    // An excerpt repeated even at overlapping positions does not locate a single source clause.
    if raw[byte + quote.chars().next()?.len_utf8()..].contains(quote) {
        return None;
    }
    let start = raw[..byte].chars().count();
    let raw_digest = content_hash(raw);
    Some(SourceSpec {
        source_domain_ref: need.domain,
        content_public_ref: need.work,
        kind: kind.into(),
        stable_key: kind.into(),
        source_ref,
        source_version: observation_version(kind, source_ref, &raw_digest),
        raw_digest,
        locator: json!({
            "start":start,"end":start+quote.chars().count(),
            "source_table":table,"quote_digest":content_hash(quote),
        }),
    })
}

fn image(
    need: &Need<'_>,
    packet: &Packet,
    material: &Value,
    source_ref: Uuid,
) -> Option<SourceSpec> {
    let slot = array(&packet.inventory).iter().find(|slot| {
        slot["available"] == true
            && slot["sourceRef"] == material["sourceRef"]
            && slot["sourceVersion"] == material["sourceVersion"]
            && slot["blobSha256"] == material["mediaSha256"]
            && (material["materialKind"] != "cover" || slot["purpose"] == "cover")
    })?;
    let raw_digest = slot["blobSha256"].as_str()?.to_owned();
    Some(SourceSpec {
        source_domain_ref: need.domain,
        content_public_ref: need.work,
        kind: "image".into(),
        stable_key: slot["slotKey"].as_str()?.into(),
        source_ref,
        source_version: observation_version("image", source_ref, &raw_digest),
        raw_digest,
        locator: json!({"require_readable":true}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_structure_requires_a_sequence_written_in_the_original_excerpt() {
        assert!(explicit_sequence("合成说明：先摆出材料，再按步骤核对。"));
        assert!(!explicit_sequence("正文已经提供数个方法。"));
        assert!(!explicit_sequence("她先前很苦恼，再现上一幅图片。"));
    }

    #[test]
    fn different_grounded_units_can_demonstrate_actual_body_order() {
        let id = Uuid::new_v4();
        let need = Need {
            domain: id,
            work: id,
            profile: id,
            reference: id,
            slot: "construction",
            change: id,
        };
        let raw = "写草稿时找不到开头。这里有一张空白表格。";
        let excerpt = |unit, provision, quote, source| BodyExcerpt {
            unit,
            provision,
            quote,
            source: text_spec(&need, "body", source, quote, "content_detail", raw).unwrap(),
        };
        let passages = [
            excerpt("situation", false, "写草稿时找不到开头", id),
            excerpt("provision", true, "这里有一张空白表格", id),
        ];
        let (first, later) = ordered_passages(&passages).unwrap();
        assert_eq!(first.unit, "situation");
        assert_eq!(later.unit, "provision");
        assert!(
            ordered_passages(&[
                excerpt("situation", false, "写草稿时找不到开头", id),
                excerpt("provision", true, "找不到开头", id),
            ])
            .is_none()
        );
        assert!(
            ordered_passages(&[
                excerpt("situation", false, "写草稿时找不到开头", id),
                excerpt("provision", true, "这里有一张空白表格", Uuid::new_v4()),
            ])
            .is_none()
        );
    }

    #[test]
    fn source_offsets_are_unicode_and_ambiguous_ranges_are_rejected() {
        let id = Uuid::new_v4();
        let need = Need {
            domain: id,
            work: id,
            profile: id,
            reference: id,
            slot: "conclusion",
            change: id,
        };
        let title = text_spec(
            &need,
            "title",
            id,
            "第一行",
            "discovery_finding",
            "🙂先看第一行",
        )
        .unwrap();
        assert_eq!(title.locator["start"], 3);
        assert_eq!(title.locator["end"], 6);
        assert_eq!(title.locator["source_table"], "discovery_finding");
        assert!(
            text_spec(
                &need,
                "body",
                id,
                "第一行",
                "content_detail",
                "第一行和第一行"
            )
            .is_none()
        );
        assert!(text_spec(&need, "body", id, "哈哈", "content_detail", "哈哈哈").is_none());
    }
}
