use crate::insights::research::{
    read,
    read_graph::{self, Evidence, Graph, Revision, core_key, payload_fragments},
    scope::SourceScope,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Frame {
    pub reader: String,
    pub scene: String,
    pub decision: String,
    pub answer_scope: String,
}

impl Frame {
    pub fn valid(&self) -> bool {
        [
            &self.reader,
            &self.scene,
            &self.decision,
            &self.answer_scope,
        ]
        .into_iter()
        .all(|text| super::contract::text_valid(text, 500))
    }

    fn from_payload(value: &Value) -> Option<Self> {
        Some(Self {
            reader: value["reader"].as_str()?.into(),
            scene: value["scene"].as_str()?.into(),
            decision: value["decision"].as_str()?.into(),
            answer_scope: value["answer_scope"].as_str()?.into(),
        })
    }
}

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(super) struct Topic {
    pub topic_ref: Uuid,
    pub frame: Frame,
}

fn topic_aliases(topics: &[Topic]) -> impl Iterator<Item = (String, &Topic)> {
    topics
        .iter()
        .enumerate()
        .map(|(index, topic)| (format!("topic_{}", index + 1), topic))
}

pub(super) fn match_alias<'a>(topics: &'a [Topic], alias: &str) -> Option<&'a Topic> {
    topic_aliases(topics).find_map(|(candidate, topic)| (candidate == alias).then_some(topic))
}

pub(super) fn topic_packet(topics: &[Topic]) -> Value {
    Value::Array(
        topic_aliases(topics)
            .map(|(alias, topic)| json!({"topic_ref": alias, "frame": topic.frame}))
            .collect(),
    )
}

pub(super) async fn topics(
    conn: &mut PgConnection,
    domain: Uuid,
    topic_refs: Option<&[Uuid]>,
    terms: &[String],
) -> sqlx::Result<Vec<Topic>> {
    let rows = sqlx::query(include_str!("../topics/tasks.sql"))
        .bind([domain].as_slice())
        .bind(topic_refs)
        .bind(None::<Uuid>)
        .bind(false)
        .bind(Uuid::nil())
        .bind(None::<Uuid>)
        .bind(topic_refs.map_or(32, |refs| refs.len() as i64))
        .bind(terms)
        .fetch_all(&mut *conn)
        .await?;
    let mut owners = BTreeMap::<Uuid, Uuid>::new();
    for row in rows {
        owners.insert(row.try_get("revision_ref")?, row.try_get("topic_ref")?);
    }
    if owners.is_empty() {
        return Ok(Vec::new());
    }

    let revisions =
        read_graph::load(conn, None, &owners.keys().copied().collect::<Vec<_>>()).await?;
    let evidence = evidence(conn, domain, &revisions).await?;
    let domains = [domain];
    let graph = graph(domain, &domains, &revisions, &evidence);
    let mut frames = BTreeMap::new();
    for revision in &revisions {
        let Some(topic_ref) = owners.get(&revision.reference).copied() else {
            continue;
        };
        if revision.payload["disposition"] == "hold"
            || revision.payload["stance"] == "counter"
            || revision.payload["counter"] == true
            || graph.proof(revision, core_key(revision), false).is_empty()
        {
            continue;
        }
        if let Some(frame) = Frame::from_payload(&revision.payload).filter(Frame::valid) {
            frames.insert(topic_ref, frame);
        }
    }
    Ok(frames
        .into_iter()
        .map(|(topic_ref, frame)| Topic { topic_ref, frame })
        .collect())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(super) struct Insight {
    slot: String,
    key: String,
    pub text: String,
}

pub(super) fn research_packet(insights: &[Insight]) -> Value {
    Value::Array(
        insights
            .iter()
            .map(|insight| json!({"slot": insight.slot, "text": insight.text}))
            .collect(),
    )
}

pub(super) async fn work(
    conn: &mut PgConnection,
    domain: Uuid,
    profile: Uuid,
) -> sqlx::Result<Vec<Insight>> {
    let revisions = read_graph::revisions(conn, profile).await?;
    let evidence = evidence(conn, domain, &revisions).await?;
    let domains = [domain];
    let graph = graph(domain, &domains, &revisions, &evidence);
    let mut insights = Vec::new();
    for revision in &revisions {
        let Some(slot @ ("conclusion" | "construction")) = revision.slot.as_deref() else {
            continue;
        };
        for fragment in payload_fragments(&revision.payload) {
            let proof = graph.proof(revision, fragment.key, false);
            if proof.is_empty()
                || !super::contract::text_valid(fragment.text, 500)
                || proof.iter().any(|edge| {
                    !evidence.get(&edge.evidence).is_some_and(|entry| {
                        entry.profile == Some(profile)
                            && entry.source.text.as_ref().is_some_and(|text| {
                                matches!(text["field"].as_str(), Some("title" | "body"))
                            })
                    })
                })
            {
                continue;
            }
            insights.push(Insight {
                slot: slot.into(),
                key: fragment.key.into(),
                text: fragment.text.into(),
            });
        }
    }
    Ok(insights)
}

async fn evidence(
    conn: &mut PgConnection,
    domain: Uuid,
    revisions: &[Revision],
) -> sqlx::Result<BTreeMap<Uuid, Evidence>> {
    let ids = revisions
        .iter()
        .flat_map(|revision| revision.edges.iter().filter_map(|edge| edge.evidence_ref))
        .collect::<BTreeSet<_>>();
    read::load_evidence(conn, &[domain], &ids.into_iter().collect::<Vec<_>>()).await
}

fn graph<'a>(
    domain: Uuid,
    domains: &'a [Uuid],
    revisions: &'a [Revision],
    evidence: &'a BTreeMap<Uuid, Evidence>,
) -> Graph<'a> {
    Graph {
        domain,
        scope: &OPERATING,
        domains,
        revisions: revisions.iter().map(|row| (row.reference, row)).collect(),
        evidence,
    }
}

static OPERATING: std::sync::LazyLock<SourceScope> = std::sync::LazyLock::new(|| SourceScope {
    purpose: Some("operating".into()),
    role: "primary".into(),
    read_enabled: true,
});

pub(super) async fn current_topics(
    conn: &mut PgConnection,
    domain: Uuid,
    approved: &[Topic],
) -> sqlx::Result<Vec<Topic>> {
    if approved.is_empty() {
        return Ok(Vec::new());
    }
    let references = approved
        .iter()
        .map(|item| item.topic_ref)
        .collect::<Vec<_>>();
    topics(conn, domain, Some(&references), &[]).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outbound_context_uses_frozen_order_and_discards_internal_keys() {
        let frame = Frame {
            reader: "家长".into(),
            scene: "写作业".into(),
            decision: "怎样检查更正？".into(),
            answer_scope: "可核对的记录".into(),
        };
        let topics = [
            Topic {
                topic_ref: Uuid::from_u128(13),
                frame: frame.clone(),
            },
            Topic {
                topic_ref: Uuid::from_u128(2),
                frame: frame.clone(),
            },
        ];
        assert_eq!(
            topic_packet(&topics),
            json!([{"topic_ref":"topic_1","frame":frame}, {"topic_ref":"topic_2","frame":frame}])
        );
        assert_eq!(match_alias(&topics, "topic_1"), Some(&topics[0]));
        assert_eq!(match_alias(&topics, "topic_2"), Some(&topics[1]));
        for bad in [
            "topic_0",
            "topic_3",
            "topic_01",
            "topic_1 ",
            &topics[0].topic_ref.to_string(),
        ] {
            assert!(match_alias(&topics, bad).is_none());
        }
        assert_eq!(
            research_packet(&[Insight {
                slot: "construction".into(),
                key: "internal-fragment".into(),
                text: "逐步核对".into()
            }]),
            json!([{"slot":"construction","text":"逐步核对"}])
        );
    }
}
