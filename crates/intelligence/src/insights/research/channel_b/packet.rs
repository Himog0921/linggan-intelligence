use crate::{
    ai_foundation::{comment_understanding as comments, transport::estimate_input_tokens},
    research_text::content_hash,
};
use serde_json::{Value, json};

use super::super::reader_assets::{
    DISCOVERY_METHOD, DiscoveryTarget, discovery_payload, discovery_schema,
};
use super::current::{Need, Observation};

const SYSTEM: &str =
    include_str!("../../../ai_foundation/content_understanding/frozen_r21/system.md");
const COMMENT: &str =
    include_str!("../../../ai_foundation/content_understanding/frozen_r21/comment.md");
const DISCOVERY: &str =
    include_str!("../../../ai_foundation/content_understanding/frozen_r21/discovery.md");
// The admitted model may impose a lower limit.
const MAX_INPUT_ESTIMATE: u64 = 8_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::insights::research) enum Stage {
    Comment,
    Discovery,
}

impl Stage {
    pub fn key(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::Discovery => "discovery",
        }
    }

    pub fn dispatch_lane(self) -> super::super::dispatch::Lane {
        use super::super::dispatch::Lane;
        match self {
            Self::Comment => Lane::CommentUnit,
            Self::Discovery => Lane::CommentDiscovery,
        }
    }

    pub fn method(self) -> &'static str {
        match self {
            Self::Comment => comments::CONTRACT,
            Self::Discovery => DISCOVERY_METHOD,
        }
    }
}

pub(super) struct Target {
    pub need: Need,
    pub observation: Observation,
}

impl Target {
    pub(super) fn needs_contact_review(&self, stage: Stage) -> bool {
        use super::super::dispatch::requires_contact_review;
        let o = &self.observation;
        match stage {
            Stage::Discovery => requires_contact_review(&o.raw),
            Stage::Comment => {
                requires_contact_review(&o.cleaned.text)
                    || (o.cleaned.state == "context"
                        && o.parent
                            .as_ref()
                            .is_some_and(|p| requires_contact_review(&p.text)))
            }
        }
    }

    pub fn ready(&self, stage: Stage) -> bool {
        stage == Stage::Discovery
            || self.observation.cleaned.state == "direct"
            || (self.need.detail["context"]["type"] == "parent"
                && self.observation.parent.is_some())
    }
}

pub(in crate::insights::research) struct Request {
    pub stage: Stage,
    pub system: &'static str,
    pub instruction: &'static str,
    pub payload: Value,
    pub schema: Value,
}

impl Request {
    fn assemble(stage: Stage, targets: &[Target], keys: &[String]) -> Self {
        let (instruction, payload, schema) = match stage {
            Stage::Comment => {
                let targets: Vec<_> = targets
                    .iter()
                    .zip(keys)
                    .map(|(target, alias)| comments::TargetInput {
                        alias: alias.clone(),
                        research_text: target.observation.cleaned.text.clone(),
                        parent_context: target.observation.comment_context().payload(),
                    })
                    .collect();
                let mut payload = comments::payload(&Value::Null, &[], &targets);
                // The frozen comment instruction already contains these constraints.
                if let Some(packet) = payload.as_object_mut() {
                    packet.remove("responseRequirements");
                }
                (COMMENT, payload, comments::response_schema())
            }
            Stage::Discovery => (
                DISCOVERY,
                discovery_payload(&discovery_targets(targets, keys)),
                discovery_schema(),
            ),
        };
        Self {
            stage,
            system: SYSTEM,
            instruction,
            payload,
            schema,
        }
    }

    fn fits(&self) -> bool {
        let stable = format!("{}\n\n{}\n{}", self.system, self.instruction, self.schema);
        estimate_input_tokens(&stable, &self.payload.to_string()) <= MAX_INPUT_ESTIMATE
    }
}

pub(super) fn discovery_targets<'a>(
    targets: &'a [Target],
    keys: &'a [String],
) -> Vec<DiscoveryTarget<'a>> {
    targets
        .iter()
        .zip(keys)
        .map(|(target, key)| DiscoveryTarget {
            key,
            raw: &target.observation.raw,
            clean_state: &target.observation.cleaned.state,
        })
        .collect()
}

pub(super) struct Unit {
    pub targets: Vec<Target>,
    #[cfg(test)]
    pub keys: Vec<String>,
    pub request: Request,
    pub fingerprint: String,
    pub fits: bool,
}

impl Unit {
    fn new(stage: Stage, targets: Vec<Target>) -> Self {
        let keys: Vec<_> = (0..targets.len()).map(comments::target_alias).collect();
        let request = Request::assemble(stage, &targets, &keys);
        let fits = request.fits();
        let inputs: Vec<_> = targets
            .iter()
            .map(|target| {
                let need = &target.need;
                json!([need.id, need.source, need.basis, need.context])
            })
            .collect();
        let fingerprint = content_hash(
            &json!([
                stage.method(),
                request.system,
                request.instruction,
                request.payload,
                request.schema,
                inputs
            ])
            .to_string(),
        );
        Self {
            targets,
            #[cfg(test)]
            keys,
            request,
            fingerprint,
            fits,
        }
    }
}

/// Group only a single work in its domain and keep same-thread targets
/// adjacent. Split on actual frozen payload size as well as the existing
/// output estimate and the previous cut-off depth of each target.
pub(super) fn split(stage: Stage, mut targets: Vec<Target>) -> Vec<Unit> {
    targets.sort_by(|a, b| {
        (
            &a.need.domain,
            &a.need.work,
            a.need.truncations,
            &a.observation.thread,
            &a.need.key,
        )
            .cmp(&(
                &b.need.domain,
                &b.need.work,
                b.need.truncations,
                &b.observation.thread,
                &b.need.key,
            ))
    });
    let mut units = Vec::new();
    let mut group = Vec::new();
    for target in targets {
        let same_group = group.first().is_none_or(|first: &Target| {
            first.need.domain == target.need.domain
                && first.need.work == target.need.work
                && first.need.truncations == target.need.truncations
        });
        if !same_group || group.len() >= comments::capacity(target.need.truncations) {
            units.push(Unit::new(stage, std::mem::take(&mut group)));
        }
        group.push(target);
        let keys: Vec<_> = (0..group.len()).map(comments::target_alias).collect();
        if group.len() > 1 && !Request::assemble(stage, &group, &keys).fits() {
            let last = group.pop().expect("pushed target");
            units.push(Unit::new(stage, std::mem::take(&mut group)));
            group.push(last);
        }
    }
    if !group.is_empty() {
        units.push(Unit::new(stage, group));
    }
    units
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comment_cleaning::clean;
    use uuid::Uuid;

    fn target(id: u128, work: u128, raw: String, parent: Option<&str>) -> Target {
        let mut cleaned = clean(&raw);
        if parent.is_some() {
            cleaned.state = "context".to_owned();
        }
        Target {
            need: Need {
                id: Uuid::from_u128(id),
                domain: Uuid::from_u128(900),
                work: Uuid::from_u128(work),
                key: format!("c{id:02}"),
                source: Uuid::from_u128(id + 200),
                policy_revision: 1,
                truncations: 0,
                basis: "basis".to_owned(),
                context: "context".to_owned(),
                detail: Value::Null,
            },
            observation: Observation {
                source_ref: Uuid::from_u128(2),
                raw,
                cleaned,
                speaker: None,
                parent_key: parent.map(|_| "parent".to_owned()),
                parent: parent.map(clean),
                parent_source: parent.map(|_| Uuid::from_u128(99)),
                readable_parent_source: parent.map(|_| Uuid::from_u128(99)),
                is_reply: parent.is_some(),
                thread: "root".to_owned(),
            },
        }
    }

    #[test]
    fn real_payload_length_splits_context_and_records_an_oversized_target() {
        let context = "能够解释指代的父评细节。".repeat(340);
        let oversize = "这条输入会超过候选长度预算。".repeat(700);
        let units = split(
            Stage::Comment,
            vec![
                target(1, 10, "我家也是".into(), Some(&context)),
                target(2, 10, "我们也是".into(), Some(&context)),
                target(3, 10, oversize, None),
                target(4, 20, "另一篇作品的独立发言".into(), None),
            ],
        );
        assert_eq!(
            units
                .iter()
                .map(|unit| unit.targets.len())
                .collect::<Vec<_>>(),
            [1, 1, 1, 1]
        );
        assert_eq!(
            units.iter().map(|unit| unit.fits).collect::<Vec<_>>(),
            [true, true, false, true]
        );
        assert_eq!(
            units[0].request.payload["targets"][0]["parentContext"]["text"],
            context
        );
        assert_eq!(
            units[3].request.payload["targets"][0]["parentContext"]["state"],
            "none"
        );
    }
}
