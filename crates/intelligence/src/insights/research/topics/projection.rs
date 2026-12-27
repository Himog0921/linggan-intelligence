use super::{
    Group,
    promotion::{self, Utterance, Vote, Work},
    read_graph::{Contribution, Evidence, Graph, Revision, core_key, payload_fragments},
};
use crate::research_text::content_hash;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

pub(super) struct Proven<'a> {
    id: Uuid,
    domain: Uuid,
    bookmarked: bool,
    angles: Vec<Angle<'a>>,
    roles: BTreeSet<Contribution>,
    works: BTreeSet<Uuid>,
    vote_refs: BTreeMap<Uuid, Uuid>,
    themes: BTreeSet<Uuid>,
}

struct Angle<'a> {
    row: &'a Revision,
    profile: Uuid,
    proof: BTreeSet<Contribution>,
    reviewed: bool,
    actor: Option<Uuid>,
}

impl Angle<'_> {
    fn archived(&self) -> bool {
        self.reviewed && self.row.payload["lifecycle"] == "archived"
    }

    fn hold(&self) -> bool {
        self.row.payload["disposition"] == "hold"
    }

    fn counter(&self) -> bool {
        self.row.payload["counter"] == true || self.row.payload["stance"] == "counter"
    }

    fn may_sponsor(&self) -> bool {
        !self.archived() && !self.hold() && !self.counter()
    }

    fn order(&self) -> (&str, Uuid) {
        (&self.row.recorded_at, self.row.reference)
    }

    fn method(&self) -> Option<String> {
        ["next_action", "editorial_use"]
            .iter()
            .find_map(|field| self.row.payload[*field].as_str())
            .map(|text| {
                let normalized: String = text.nfkc().collect();
                normalized.split_whitespace().collect::<Vec<_>>().join(" ")
            })
            .filter(|text| !text.is_empty())
    }
}

pub(super) fn prove<'a>(
    id: Uuid,
    group: &Group,
    graph: &Graph<'a>,
    profile_filter: Option<Uuid>,
) -> Option<Proven<'a>> {
    let mut angles = Vec::new();
    let mut roles = BTreeSet::new();
    let mut works = BTreeSet::new();
    let mut vote_refs = BTreeMap::new();
    let mut themes = BTreeSet::new();
    for index in &group.tasks {
        let row = *graph.revisions.get(&index.revision)?;
        if !matches!(
            row.payload["disposition"].as_str(),
            Some("attach" | "add_angle" | "propose" | "hold")
        ) {
            continue;
        }
        let proof = graph.proof(row, core_key(row), false);
        if proof.is_empty() {
            continue;
        }
        let angle = Angle {
            row,
            profile: index.profile,
            proof,
            reviewed: index.reviewed,
            actor: index.actor,
        };
        for contribution in &angle.proof {
            if contribution.role == "support"
                && let Some(source) = graph.evidence.get(&contribution.evidence)
                && let Some(profile) = source.profile
                && source.domain == index.domain
                && angle.may_sponsor()
            {
                works.insert(profile);
                if source.source.comment.is_some()
                    && !angle.proof.iter().any(|counter| {
                        counter.evidence == contribution.evidence
                            && matches!(counter.role.as_str(), "counter" | "context" | "limit")
                    })
                {
                    vote_refs.insert(contribution.evidence, profile);
                }
            }
        }
        roles.extend(angle.proof.iter().cloned().map(|mut evidence| {
            if angle.counter() && evidence.role == "support" {
                evidence.role = "counter".into();
                evidence.label = "反例";
            }
            evidence
        }));
        for fragment in payload_fragments(&row.payload) {
            // A fragment can supply a limit, a counterexample or an expression
            // even if that role does not prove the reader's decision itself.
            roles.extend(
                graph
                    .proof(row, fragment.key, true)
                    .into_iter()
                    .filter(|part| part.role != "support" || !angle.counter()),
            );
        }
        if angle.reviewed
            && let Some(theme) = row.payload["theme_ref"]
                .as_str()
                .and_then(|id| id.parse().ok())
        {
            themes.insert(theme);
        }
        angles.push(angle);
    }
    let found_in_profile =
        profile_filter.is_none_or(|profile| angles.iter().any(|angle| angle.profile == profile));
    if angles.is_empty() || !found_in_profile {
        return None;
    }
    for contribution in &roles {
        if contribution.role == "counter" {
            vote_refs.remove(&contribution.evidence);
        }
    }
    angles.sort_by(|a, b| a.order().cmp(&b.order()));
    let domain = angles[0].row.domain;
    Some(Proven {
        id,
        domain,
        bookmarked: group.bookmarked,
        angles,
        roles,
        works,
        vote_refs,
        themes,
    })
}

impl Proven<'_> {
    pub(super) fn work_profiles(&self) -> &BTreeSet<Uuid> {
        &self.works
    }

    pub(super) fn vote_refs(&self) -> &BTreeMap<Uuid, Uuid> {
        &self.vote_refs
    }

    pub(super) fn theme_refs(&self) -> &BTreeSet<Uuid> {
        &self.themes
    }

    pub(super) fn project(
        &self,
        sources: &BTreeMap<Uuid, Evidence>,
        works: &BTreeMap<Uuid, Work>,
        utterances: &BTreeMap<Uuid, Utterance>,
        themes: &BTreeMap<(Uuid, Uuid), String>,
    ) -> Value {
        let eligible = self
            .works
            .iter()
            .filter_map(|profile| works.get(profile))
            .collect::<Vec<_>>();
        let votes = self
            .vote_refs
            .iter()
            .filter_map(|(id, profile)| {
                Some(Vote {
                    work: works.get(profile)?,
                    utterance: utterances.get(id)?,
                })
            })
            .collect::<Vec<_>>();
        let paths = promotion::paths(&eligible, &votes);
        let lifecycle = self.current_angle();
        let status = if lifecycle.is_some_and(Angle::archived) {
            "archived"
        } else if paths.iter().any(|path| path["qualified"] == true) {
            "formal"
        } else {
            "candidate"
        };
        let representative = lifecycle.unwrap_or(&self.angles[0]);
        let frame = &representative.row.payload;
        let angles = self.dispositions();
        let evidence = self.evidence(sources);
        let changes = self.changes(frame);
        let themes = self
            .themes
            .iter()
            .filter_map(|id| Some(json!({"theme_ref":id,"name":themes.get(&(*id,self.domain))?})))
            .collect::<Vec<_>>();
        let mut detail = json!({
            "topic_ref":self.id,"domain_ref":self.domain,
            "reader":frame["reader"],"scene":frame["scene"],"decision":frame["decision"],"answer_scope":frame["answer_scope"],
            "status":status,"paths":paths,"angles":angles,"evidence":evidence,"changes":changes,"themes":themes,
        });
        detail["revision"] = json!(content_hash(&detail.to_string()));
        // Derive list labels from the same proven angles without changing saved revision identities.
        detail["on_hold"] = json!(self.angles.iter().all(Angle::hold));
        detail["lead_source"] = if frame["origin"] == "original" {
            json!("original")
        } else if frame["origin"] == "independent" && frame["material_ref"].is_string() {
            json!("reader")
        } else {
            Value::Null
        };
        detail["bookmarked"] = json!(self.bookmarked);
        detail
    }

    fn current_angle(&self) -> Option<&Angle<'_>> {
        let Some(index) = self.angles.iter().rposition(Angle::archived) else {
            return self.angles.iter().rev().find(|angle| angle.may_sponsor());
        };
        let previous: BTreeSet<_> = self.angles[..=index]
            .iter()
            .flat_map(|angle| angle.proof.iter())
            .filter(|part| part.role == "support")
            .map(|part| part.evidence)
            .collect();
        self.angles[index + 1..]
            .iter()
            .rev()
            .find(|angle| {
                angle.may_sponsor()
                    && angle
                        .proof
                        .iter()
                        .any(|part| part.role == "support" && !previous.contains(&part.evidence))
            })
            .or(Some(&self.angles[index]))
    }

    fn dispositions(&self) -> Vec<Value> {
        let mut methods = BTreeMap::new();
        let mut first = None;
        self.angles
            .iter()
            .map(|angle| {
                let data = &angle.row.payload;
                let method = angle.method();
                let existing = methods.get(&method).copied();
                let (disposition, reason) = if angle.hold() {
                    ("hold", "现有材料可提出问题，结论还需要新的依据。")
                } else if angle.archived() {
                    ("attach", "该任务已归档，保留可核对的依据。")
                } else if first.is_none() && angle.may_sponsor() {
                    first = Some(angle.row.object_ref);
                    methods.insert(method, angle.row.object_ref);
                    ("propose", "当前依据支持独立的读者任务。")
                } else if existing.is_some() || method.is_none() || angle.counter() {
                    (
                        "attach",
                        "读者、场景、决定和回答范围一致，可与已有讲法对照。",
                    )
                } else {
                    methods.insert(method, angle.row.object_ref);
                    ("add_angle", "仍回答同一决定，可补充另一种观察或行动。")
                };
                json!({
                    "task_ref":angle.row.object_ref,"revision_ref":angle.row.reference,
                    "profile_ref":angle.profile,"decision":data["decision"],
                    "origin":data["origin"],"disposition":disposition,
                    "reason":data["reason"].as_str().unwrap_or(reason),
                    "comparison_reason":reason,"actor_ref":angle.actor,
                    "lifecycle":if angle.archived() { Some("archived") } else { None },
                    "next_check":data["next_check"],"editorial_use":data["editorial_use"],
                    "next_action":data["next_action"],"limits":data["limits"],
                    "matched_task_ref":existing.or(first).filter(|id| *id!=angle.row.object_ref),
                    "evidence_refs":Contribution::evidence_refs(&angle.proof),
                    "recorded_at":angle.row.recorded_at,
                })
            })
            .collect()
    }

    fn evidence(&self, sources: &BTreeMap<Uuid, Evidence>) -> Vec<Value> {
        self.roles
            .iter()
            .filter_map(|contribution| {
                let source = sources.get(&contribution.evidence)?;
                let mut item = source.details.clone();
                item["evidence_ref"] = json!(contribution.evidence);
                item["profile_ref"] = json!(source.profile);
                item["quote"] = source
                    .source
                    .text
                    .as_ref()
                    .map_or(Value::Null, |t| t["quote"].clone());
                item["role"] = json!(contribution.role);
                item["context"] = json!(source.source.context);
                if let Some(parent) = source
                    .source
                    .comment
                    .as_ref()
                    .and_then(|c| c.parent_excerpt.as_ref())
                {
                    item["context"]["parent_quote"] = json!(parent);
                }
                item["text_location"] = json!(source.source.text);
                item["image_location"] = json!(source.source.image);
                Some(item)
            })
            .collect()
    }

    fn changes(&self, frame: &Value) -> Vec<Value> {
        self.angles
            .iter()
            .filter(|angle| angle.row.reason.as_deref() == Some("source_withdrawn"))
            .map(|angle| {
                json!({
                    "task_ref":angle.row.object_ref,"before":null,"after":frame["decision"],
                    "reason":"部分依据已撤回，已按仍可核对的材料重算选题状态。",
                    "kept":angle.proof.iter().any(|part| part.role=="support"),
                    "gap":"source_unavailable","allowed_actions":["refresh"]
                })
            })
            .collect()
    }
}
