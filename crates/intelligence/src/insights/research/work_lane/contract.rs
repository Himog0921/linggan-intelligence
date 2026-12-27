use crate::ai_foundation::transport::ResponseSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::context::Frame;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Output {
    pub outcome: Outcome,
    pub reason: String,
    pub tasks: Vec<Value>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Outcome {
    Tasks,
    NoNew,
    Hold,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Task {
    pub disposition: Disposition,
    pub match_id: Option<Uuid>,
    pub frame: Frame,
    pub citations: Vec<Citation>,
    pub reason: String,
    pub next_action: String,
    pub editorial_use: String,
    pub limits: Vec<String>,
    pub next_check: Option<String>,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Disposition {
    Propose,
    Attach,
    AddAngle,
    Hold,
}

impl Disposition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Propose => "propose",
            Self::Attach => "attach",
            Self::AddAngle => "add_angle",
            Self::Hold => "hold",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Citation {
    pub id: String,
    pub quote: String,
}

impl Task {
    pub fn valid(&self) -> bool {
        let mapping = match self.disposition {
            Disposition::Propose => self.match_id.is_none(),
            Disposition::Attach | Disposition::AddAngle => self.match_id.is_some(),
            Disposition::Hold => {
                self.match_id.is_none()
                    && self
                        .next_check
                        .as_ref()
                        .is_some_and(|text| text_valid(text, 500))
            }
        };
        mapping
            && self.frame.valid()
            && text_valid(&self.reason, 500)
            && text_valid(&self.next_action, 500)
            && text_valid(&self.editorial_use, 500)
            && !self.limits.is_empty()
            && self.limits.iter().all(|text| text_valid(text, 500))
            && self
                .next_check
                .as_ref()
                .is_none_or(|text| text_valid(text, 500))
            && self.citations.iter().any(|citation| citation.id == "body")
            && self
                .citations
                .iter()
                .all(|citation| text_valid(&citation.quote, 500))
    }
}

pub(super) fn text_valid(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.contains(['\0', '█', '�'])
}

pub(super) fn schema() -> ResponseSchema {
    let text = json!({"type":"string"});
    let nullable = json!({"type":["string","null"]});
    let frame = object(json!({
        "reader":text,"scene":text,"decision":text,"answer_scope":text,
    }));
    let citation = object(json!({
        "id":{"type":"string","enum":["title","body"]},"quote":text,
    }));
    let task = object(json!({
        "disposition":{"type":"string","enum":["propose","attach","add_angle","hold"]},
        "match_id":nullable,"frame":frame,"citations":{"type":"array","items":citation},
        "reason":text,"next_action":text,"editorial_use":text,"limits":{"type":"array","items":text,"minItems":1},
        "next_check":nullable
    }));
    ResponseSchema {
        name: "insights_work_reader_tasks".into(),
        schema: object(json!({
            "outcome":{"type":"string","enum":["tasks","no_new","hold"]},
            "reason":text,"tasks":{"type":"array","items":task},
        })),
    }
}

fn object(properties: Value) -> Value {
    let required = properties
        .as_object()
        .expect("schema fields")
        .keys()
        .collect::<Vec<_>>();
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
