use super::{Need, asset, native_body::NativeBody, publish::Previous};
use crate::{
    ai_foundation::content_understanding::{
        Packet,
        shared_supply::{
            CoreSupply, HistoricalDeep, SubQuestion, answers_question, default_sub_questions,
            reusable_expression_text,
        },
    },
    insights::research::source::{SourceSpec, observation_version, transcript_spec},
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

#[cfg_attr(test, derive(Default))]
pub(super) struct Plan {
    pub questions: Vec<Question>,
    waits: BTreeMap<String, &'static str>,
    core_gap: Option<&'static str>,
    origins: BTreeSet<&'static str>,
    pub missing_image: bool,
    pub missing_text: bool,
}

impl Plan {
    pub fn new(slot: &str, packet: &Packet, previous: &Previous, refresh: bool) -> Self {
        let readable_cover = packet
            .inventory
            .as_array()
            .into_iter()
            .flatten()
            .any(|slot| Packet::cover_source(slot).is_some());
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
        let has_transcript = packet
            .snapshot
            .texts
            .iter()
            .any(|source| source.kind == "transcript");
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
            "expression" => {
                if refresh
                    || !previous.satisfies(slot)
                    || previous.needs_attribution("creation_method", "Q1")
                {
                    if has_title || has_body || has_transcript || !packet.snapshot.images.is_empty()
                    {
                        questions.push(default_question("creation_method", 0));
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
            }
            _ => {}
        }
        Self {
            questions,
            waits: BTreeMap::new(),
            core_gap: None,
            origins: BTreeSet::new(),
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

    pub(super) fn settle_direct_text(&mut self, slot: &str) {
        self.questions.retain(|question| question.visual);
        if slot == "conclusion" {
            self.missing_text = false;
        }
    }

    pub fn needs_core(&self) -> bool {
        self.questions.iter().any(|question| {
            !question.visual && matches!(question.mode, "content_design" | "content_value")
        })
    }

    pub fn origin(&mut self, origin: &'static str) {
        self.origins.insert(origin);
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
            .and_modify(|prior| {
                if wait_priority(reason) > wait_priority(prior) {
                    *prior = reason;
                }
            })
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
                    "reason":self.waits.get(&question.value.id).copied().or(self.core_gap)
                        .unwrap_or("dispatch_closed"),
                })
            })
            .collect();
        let gap = self.missing_image.then_some("missing_image");
        json!({"questions":questions,"visual_gap":gap,"text_gap":self.missing_text.then_some("missing_material"),"origins":self.origins})
    }

    pub fn publication_detail(&self, publication: super::publish::Publication) -> Value {
        let mut detail = self.detail();
        if publication == super::publish::Publication::TextCompleteVisualPending {
            let (state, reason) = self.status(publication);
            let waiting_for_visual = match reason {
                Some("missing_image") => self.missing_image,
                Some("missing_material") => self.missing_text,
                Some("dispatch_closed") => self.visual_pending(),
                _ => false,
            };
            if state == "waiting" && waiting_for_visual && !self.needs_core() {
                detail["text_satisfied_visual_pending"] = json!(true);
            }
        }
        detail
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
            .waits
            .values()
            .copied()
            .max_by_key(|reason| wait_priority(reason))
            .or(self.core_gap)
            .or((publication == Publication::SourceWithdrawn).then_some("source_withdrawn"));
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

    pub(super) fn has_material_or_visual_gap(&self) -> bool {
        self.missing_image || self.missing_text || self.visual_pending()
    }

    pub fn visual_pending(&self) -> bool {
        self.questions.iter().any(|question| question.visual)
    }
}

fn wait_priority(reason: &str) -> u8 {
    match reason {
        "ai_prior_dispatch_unresolved" => 4,
        "joined" => 3,
        "insufficient_evidence" => 2,
        "incompatible_deep_basis" | "incompatible_deep_question" => 1,
        _ => 0,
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
    pub asset: Option<Value>,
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
    if !matches!(need.slot, "conclusion" | "construction") {
        return Ok(Vec::new());
    }
    let card = &core.card;
    let native_body = NativeBody::load(conn, need, packet, core).await?;
    if need.slot == "construction" {
        return Ok(
            constructed_from_core(conn, need, packet, card, native_body.as_ref())
                .await?
                .into_iter()
                .collect(),
        );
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
            let Some((_, source)) =
                core_excerpt(conn, need, packet, card, reference, native_body.as_ref()).await?
            else {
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
            asset: None,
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
    native_body: Option<&NativeBody>,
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
    let start = evidence["start"]
        .as_u64()
        .and_then(|value| usize::try_from(value).ok());
    let end = evidence["end"]
        .as_u64()
        .and_then(|value| usize::try_from(value).ok());
    let source = match (start, end) {
        (Some(start), Some(end)) if text.kind == "transcript" => {
            let Some(start) = start.checked_sub(text.start) else {
                return Ok(None);
            };
            let Some(end) = end.checked_sub(text.start) else {
                return Ok(None);
            };
            if text_range(&text.text, start, end).as_deref() != Some(quote) {
                return Ok(None);
            }
            transcript_spec(conn, need.domain, need.work, text, start, end).await?
        }
        (Some(start), Some(end))
            if text.kind == "body"
                && let Some(body) = native_body =>
        {
            let Some((raw, range)) = body.locate(text, quote, (start, end)) else {
                return Ok(None);
            };
            text_spec_at(
                need,
                "body",
                text.source_ref,
                quote,
                "content_detail",
                raw,
                Some(range),
            )
        }
        (Some(start), Some(end)) => {
            raw_text_at(
                conn,
                need,
                &text.kind,
                text.source_ref,
                quote,
                Some((start, end)),
            )
            .await?
        }
        _ if text.kind == "body" && native_body.is_some() => None,
        _ if text.kind != "transcript" => {
            raw_text(conn, need, &text.kind, text.source_ref, quote).await?
        }
        _ => None,
    };
    Ok(source.map(|source| (quote, source)))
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
    native_body: Option<&NativeBody>,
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
            if let Some((quote, source)) =
                core_excerpt(conn, need, packet, card, reference, native_body).await?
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
        asset: None,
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
        && !first.starts_with("前")
        && !second.trim().is_empty()
}

pub(super) async fn from_deep(
    conn: &mut PgConnection,
    need: &Need<'_>,
    packet: &Packet,
    question: &Question,
    supplied_question: &SubQuestion,
    history: &HistoricalDeep,
) -> sqlx::Result<Vec<Candidate>> {
    let Some(findings) = history.supply.findings.as_ref().and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut candidates = Vec::new();
    for (position, finding) in findings
        .iter()
        .enumerate()
        .filter(|(_, finding)| answers_question(&finding["answers"], &supplied_question.id))
    {
        let (Some(id), Some(statement)) = (finding["id"].as_str(), finding["statement"].as_str())
        else {
            continue;
        };
        if !reusable_expression_text(statement) || !history.admits_basis_units(finding) {
            continue;
        }
        let mut supports = array(&finding["support"]).to_vec();
        if supports.is_empty() {
            continue;
        }
        let mut method = None;
        let assertion = finding["assertionKind"].as_str();
        let is_method = finding["findingType"] == "transferable_method"
            && matches!(
                assertion,
                Some("observation" | "interpretation" | "transferable_method")
            )
            || assertion == Some("transferable_method");
        if need.slot == "construction"
            && !question.visual
            && (finding["findingType"] != "structure"
                || !matches!(assertion, Some("observation" | "interpretation")))
        {
            continue;
        }
        let (text, claim_kind) = match (need.slot, assertion) {
            ("expression", _) if is_method && !question.visual => {
                let Some(candidate) =
                    deep_method(conn, need, packet, history, &findings[..position], finding)
                        .await?
                else {
                    continue;
                };
                let text = candidate.application.operation.to_owned();
                supports.extend(candidate.supports.iter().cloned());
                method = Some(candidate);
                (text, "editorial_suggestion")
            }
            ("expression", _) if !question.visual => continue,
            (_, Some("observation")) => (statement.to_owned(), "observed_fact"),
            (_, Some("interpretation")) => (statement.to_owned(), "research_interpretation"),
            (_, Some("author_claim")) => (format!("作者主张：{statement}"), "source_claim"),
            _ => continue,
        };
        let proof = deep_sources(conn, need, packet, &history.manifest, &supports).await?;
        let (sources, kinds) = &proof;
        if sources.is_empty()
            || sources.len() != supports.len()
            || question.visual && !(kinds.contains("title") && kinds.contains("cover"))
            || need.slot == "conclusion" && !(kinds.contains("title") && kinds.contains("body"))
            || need.slot == "construction" && !question.visual && !kinds.contains("body")
        {
            continue;
        }
        let expression_asset = deep_asset(
            need.slot,
            question.visual,
            packet,
            history,
            finding,
            &proof,
            method.as_ref(),
        );
        if method.is_some() && expression_asset.is_none() {
            continue;
        }
        let key = if claim_kind == "editorial_suggestion" {
            asset::instance_key(
                "deep:creation_method:Q1",
                &text,
                sources,
                expression_asset.as_ref(),
            )
        } else {
            format!("deep:{}:{}:{id}", question.mode, question.value.id)
        };
        candidates.push(Candidate {
            key,
            text,
            claim_kind,
            sources: proof.0,
            link: None,
            asset: expression_asset,
        });
    }
    Ok(candidates)
}

struct DeepMethod<'a> {
    application: asset::Application<'a>,
    supports: Vec<Value>,
    basis_ids: Vec<String>,
    observations: Vec<&'a str>,
    paired_cover_title: bool,
}

async fn deep_method<'a>(
    conn: &mut PgConnection,
    need: &Need<'_>,
    packet: &Packet,
    history: &HistoricalDeep,
    earlier: &'a [Value],
    finding: &'a Value,
) -> sqlx::Result<Option<DeepMethod<'a>>> {
    let Some(application) = asset::Application::read(&finding["application"]) else {
        return Ok(None);
    };
    let Some(basis) = method_basis(earlier, finding, |source| {
        history.admits_basis_units(source)
    }) else {
        return Ok(None);
    };
    let mut method = DeepMethod {
        application,
        supports: Vec::new(),
        basis_ids: Vec::new(),
        observations: Vec::new(),
        paired_cover_title: false,
    };
    for source in basis {
        let observation = source["statement"].as_str().unwrap_or_default();
        let support = array(&source["support"]);
        if asset::states_cover_title_relation(observation) {
            let (_, kinds) = deep_sources(conn, need, packet, &history.manifest, support).await?;
            method.paired_cover_title |= kinds.contains("title") && kinds.contains("cover");
        }
        method
            .basis_ids
            .push(source["id"].as_str().unwrap_or_default().to_owned());
        method.observations.push(observation);
        method.supports.extend(support.iter().cloned());
    }
    Ok(Some(method))
}

fn deep_asset(
    slot: &str,
    visual: bool,
    packet: &Packet,
    history: &HistoricalDeep,
    finding: &Value,
    proof: &(Vec<SourceSpec>, BTreeSet<String>),
    method: Option<&DeepMethod<'_>>,
) -> Option<Value> {
    let (sources, kinds) = proof;
    let (id, statement) = (finding["id"].as_str()?, finding["statement"].as_str()?);
    let producer = history.supply.attempt.request;
    if let Some(method) = method {
        let kind = asset::method_kind(kinds, &method.application, statement)?;
        if kind == "cover_title" && !method.paired_cover_title
            || matches!(kind, "opening" | "ending") && !proof_at_text_edge(kind, packet, sources)
        {
            return None;
        }
        return Some(asset::from_deep(
            kind,
            &method.observations.join(" "),
            Some(&method.application),
            producer,
            history.core_result,
            id,
            &method.basis_ids,
        ));
    }
    let kind = if visual && asset::states_cover_title_relation(statement) {
        "cover_title"
    } else if slot == "construction" && !visual && finding["assertionKind"] == "observation" {
        "structure"
    } else {
        return None;
    };
    Some(asset::from_deep(
        kind,
        statement,
        None,
        producer,
        history.core_result,
        id,
        &[],
    ))
}

fn proof_at_text_edge(kind: &str, packet: &Packet, proofs: &[SourceSpec]) -> bool {
    ["body", "transcript"].into_iter().any(|key| {
        let mut blocks = packet.snapshot.texts.iter().filter(|text| text.kind == key);
        let Some(block) = (if kind == "opening" {
            blocks.next()
        } else {
            blocks.next_back()
        }) else {
            return false;
        };
        let is_transcript = key == "transcript";
        let base = if is_transcript { 0 } else { block.start };
        let offset = if kind == "opening" {
            base + block
                .text
                .chars()
                .take_while(|chr| chr.is_whitespace())
                .count()
        } else {
            base + block
                .text
                .trim_end_matches(['。', '！', '？', '.', '!', '?', ' ', '\n'])
                .chars()
                .count()
        } as u64;
        let digest = content_hash(&block.text);
        proofs.iter().any(|source| {
            source.kind == key
                && source.raw_digest == digest
                && if kind == "opening" {
                    source.locator["start"].as_u64() == Some(offset)
                } else {
                    source.locator["end"]
                        .as_u64()
                        .is_some_and(|end| end >= offset)
                }
        })
    })
}

fn method_basis<'a>(
    earlier: &'a [Value],
    method: &Value,
    basis_compatible: impl Fn(&Value) -> bool,
) -> Option<Vec<&'a Value>> {
    let ids = array(&method["basisFindingIds"]);
    if ids.is_empty() {
        return None;
    }
    ids.iter()
        .map(|id| {
            earlier.iter().find(|source| {
                source["id"] == *id
                    && matches!(
                        source["assertionKind"].as_str(),
                        Some("observation" | "interpretation")
                    )
                    && source["findingType"] != "transferable_method"
                    && source["statement"]
                        .as_str()
                        .is_some_and(reusable_expression_text)
                    && !array(&source["support"]).is_empty()
                    && basis_compatible(source)
            })
        })
        .collect()
}

pub(super) async fn local(
    conn: &mut PgConnection,
    need: &Need<'_>,
    packet: &Packet,
) -> sqlx::Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    let Some(title) = packet
        .snapshot
        .texts
        .iter()
        .find(|text| text.kind == "title")
    else {
        return Ok(candidates);
    };
    let mentions = asset::title_quantities(&title.text);
    let body = packet
        .snapshot
        .texts
        .iter()
        .find(|text| text.kind == "body");
    let distinct = mentions.len() == 1;
    for mention in mentions {
        let start = title.start + mention.start;
        let Some(title_source) = raw_text_at(
            conn,
            need,
            "title",
            title.source_ref,
            mention.excerpt,
            Some((start, start + mention.excerpt.chars().count())),
        )
        .await?
        else {
            continue;
        };
        let mut groups = Vec::new();
        if distinct && let Some(body) = body {
            for (start, end, heading) in asset::numbered_groups(&body.text, mention.count) {
                let Some(group) = raw_text_at(
                    conn,
                    need,
                    "body",
                    body.source_ref,
                    heading,
                    Some((body.start + start, body.start + end)),
                )
                .await?
                else {
                    groups.clear();
                    break;
                };
                groups.push(group);
            }
        }
        candidates.push(asset::quantity(
            title_source,
            mention.excerpt,
            mention.count,
            groups,
        ));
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
                if !material["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(quote))
                {
                    break;
                }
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
                if !material["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(quote))
                {
                    break;
                }
                if original.kind == "transcript" {
                    let Some((start, end)) = unique_range(&original.text, quote) else {
                        break;
                    };
                    transcript_spec(conn, need.domain, need.work, original, start, end).await?
                } else {
                    raw_text(conn, need, &original.kind, source_ref, quote).await?
                }
            }
            ("asr", Some("verbatim_text")) => {
                let Some(quote) = support["excerpt"].as_str() else {
                    break;
                };
                let Some((text, start, end)) = transcript_match(packet, material, quote) else {
                    break;
                };
                transcript_spec(conn, need.domain, need.work, text, start, end).await?
            }
            ("image" | "cover", Some("visual_observation"))
                if support["observation"]
                    .as_str()
                    .is_some_and(reusable_expression_text) =>
            {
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

fn transcript_match<'a>(
    packet: &'a Packet,
    material: &Value,
    quote: &str,
) -> Option<(&'a crate::content_understanding::TextSource, usize, usize)> {
    let texts: Vec<_> = packet
        .snapshot
        .texts
        .iter()
        .filter(|text| text.kind == "transcript")
        .collect();
    let first = texts.first()?;
    if material["sourceRef"] != json!(first.source_ref)
        || material["sourceVersion"] != first.source_version
        || material["inputCitationId"] != first.citation_id
    {
        return None;
    }
    let frozen = material["text"].as_str()?;
    let (position, _) = unique_range(frozen, quote)?;
    let mut offset = 0;
    for text in texts {
        let length = text.text.chars().count();
        if let Some(start) = position.checked_sub(offset).filter(|start| *start < length) {
            let end = start + quote.chars().count();
            return (text_range(&text.text, start, end).as_deref() == Some(quote))
                .then_some((text, start, end));
        }
        offset += length + 1;
    }
    None
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

async fn raw_text(
    conn: &mut PgConnection,
    need: &Need<'_>,
    kind: &str,
    source_ref: Uuid,
    quote: &str,
) -> sqlx::Result<Option<SourceSpec>> {
    raw_text_at(conn, need, kind, source_ref, quote, None).await
}

async fn raw_text_at(
    conn: &mut PgConnection,
    need: &Need<'_>,
    kind: &str,
    source_ref: Uuid,
    quote: &str,
    range: Option<(usize, usize)>,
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
            return Ok(text_spec_at(
                need, kind, source_ref, quote, table, &raw, range,
            ));
        }
        if kind == "body" {
            break;
        }
    }
    Ok(None)
}

#[cfg(test)]
fn text_spec(
    need: &Need<'_>,
    kind: &str,
    source_ref: Uuid,
    quote: &str,
    table: &str,
    raw: &str,
) -> Option<SourceSpec> {
    text_spec_at(need, kind, source_ref, quote, table, raw, None)
}

fn text_spec_at(
    need: &Need<'_>,
    kind: &str,
    source_ref: Uuid,
    quote: &str,
    table: &str,
    raw: &str,
    range: Option<(usize, usize)>,
) -> Option<SourceSpec> {
    let (start, end) = if let Some((start, end)) = range {
        if text_range(raw, start, end).as_deref() != Some(quote) {
            return None;
        }
        (start, end)
    } else {
        unique_range(raw, quote)?
    };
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
            "start":start,"end":end,
            "source_table":table,"quote_digest":content_hash(quote),
        }),
    })
}

pub(super) fn text_range(text: &str, start: usize, end: usize) -> Option<String> {
    (start < end && end <= text.chars().count())
        .then(|| text.chars().skip(start).take(end - start).collect())
}

fn unique_range(raw: &str, quote: &str) -> Option<(usize, usize)> {
    let byte = raw.find(quote)?;
    if raw[byte + quote.chars().next()?.len_utf8()..].contains(quote) {
        return None;
    }
    let start = raw[..byte].chars().count();
    Some((start, start + quote.chars().count()))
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
    })?;
    let position = if material["materialKind"] == "cover" {
        Packet::cover_source(slot)?
    } else {
        slot
    };
    let source_ref = if position["purpose"] == "cover" {
        position["sourceVersion"].as_str()?.parse().ok()?
    } else {
        source_ref
    };
    let raw_digest = slot["blobSha256"].as_str()?.to_owned();
    Some(SourceSpec {
        source_domain_ref: need.domain,
        content_public_ref: need.work,
        kind: "image".into(),
        stable_key: position["slotKey"].as_str()?.into(),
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
    fn collapsed_cover_keeps_its_own_proof_reference() {
        let work = Uuid::new_v4();
        let page_ref = Uuid::new_v4();
        let cover_ref = Uuid::new_v4();
        let need = Need {
            domain: Uuid::new_v4(),
            profile: Uuid::new_v4(),
            work,
            reference: Uuid::new_v4(),
            slot: "construction",
            change: Uuid::new_v4(),
        };
        let mut packet: Packet = serde_json::from_value(json!({
            "snapshot": {
                "workRef":work,"materialSnapshotIdentity":"test","materialAsOf":"test",
                "includedKinds":["image"],"coverageMode":"partial","texts":[],"images":[]
            },
            "inventory":[{
                "purpose":"body_image","available":true,"page":1,"slotKey":"body",
                "sourceRef":page_ref,"sourceVersion":page_ref,"blobSha256":"hash",
                "sameBytesSources":[{"purpose":"cover","slotKey":"cover","sourceVersion":cover_ref}]
            }],
            "coverage":{}
        }))
        .unwrap();
        let mut material = json!({
            "materialKind":"cover","sourceRef":page_ref,"sourceVersion":page_ref,"mediaSha256":"hash"
        });

        let cover = image(&need, &packet, &material, page_ref).unwrap();
        assert_eq!(cover.source_ref, cover_ref);
        assert_eq!(cover.stable_key, "cover");
        packet.inventory[0]["sameBytesSources"][0]["available"] = json!(false);
        assert!(image(&need, &packet, &material, page_ref).is_none());
        material["materialKind"] = json!("image");
        let page = image(&need, &packet, &material, page_ref).unwrap();
        assert_eq!(page.source_ref, page_ref);
        assert_eq!(page.stable_key, "body");
    }

    #[test]
    fn method_basis_requires_an_earlier_grounded_finding() {
        let grounded = json!({
            "id":"F1", "findingType":"structure", "assertionKind":"observation",
            "statement":"正文先摆出材料，再核对各项。",
            "basisUnitIds": ["U1"],
            "support": [{"materialRef":"M1", "excerpt":"先摆出材料，再核对各项"}]
        });
        let method = |basis| json!({"basisFindingIds":basis});
        assert!(method_basis(std::slice::from_ref(&grounded), &method(["F1"]), |_| true).is_some());
        assert!(
            method_basis(std::slice::from_ref(&grounded), &method(["F1"]), |_| false).is_none()
        );
        assert!(method_basis(&[grounded], &method(["F9"]), |_| true).is_none());
        let no_prior: &[Value] = &[];
        assert!(method_basis(no_prior, &method(["F1"]), |_| true).is_none());
    }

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
        let second = text_spec_at(
            &need,
            "body",
            id,
            "第一行",
            "content_detail",
            "🙂第一行\n又有第一行",
            Some((7, 10)),
        )
        .unwrap();
        assert_eq!(
            (
                second.locator["start"].as_u64(),
                second.locator["end"].as_u64()
            ),
            (Some(7), Some(10))
        );
        assert!(text_spec(&need, "body", id, "哈哈", "content_detail", "哈哈哈").is_none());
    }
}
