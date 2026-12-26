use super::{
    super::{
        materials,
        write::{self, Dependency, Projection, RevisionCommand, WriteOutcome},
    },
    ReadError, Viewer, content_hash, promotion,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirm {
    pub revision_ref: Uuid,
    pub evidence_ref: Uuid,
    pub reader: String,
    pub scene: String,
    pub decision: String,
    pub answer_scope: String,
    pub reason: String,
}

pub async fn confirm(viewer: &Viewer, material: Uuid, body: &Confirm) -> Result<Value, ReadError> {
    let payload = body.payload()?;
    let mut tx = viewer.db.pool().begin().await?;
    let domain: Uuid = sqlx::query_scalar(
        "SELECT o.domain_ref FROM insights_research_object o
         JOIN linggan_ops_member m ON m.member_ref=$2 AND m.role='admin' AND m.state='active'
         WHERE o.object_ref=$1 AND o.kind='material' AND o.domain_ref=ANY($3)",
    )
    .bind(material)
    .bind(viewer.member)
    .bind(&viewer.domains)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ReadError::NotVisible)?;
    if !write::lock_domain(&mut tx, viewer.member, domain).await? {
        return Err(ReadError::NotVisible);
    }
    let (profile, utterance) = source(&mut tx, viewer, material, body).await?;
    let topic: Uuid = sqlx::query_scalar("SELECT insights_reading_task_topic($1,$2)")
        .bind(domain)
        .bind(&payload)
        .fetch_optional(&mut *tx)
        .await?
        .flatten()
        .ok_or(ReadError::Invalid)?;

    let business_key = format!(
        "reader-confirmed:{}",
        content_hash(&json!([profile, utterance, topic]).to_string()),
    );
    let command = RevisionCommand {
        event_key: format!("topic-confirm:{}", Uuid::new_v4()),
        actor_ref: viewer.member,
        profile_ref: profile,
        object_ref: Uuid::new_v4(),
        kind: "task".into(),
        business_key,
        previous_revision_ref: None,
        method_version: "insights-reader-task-review.v1".into(),
        schema_version: "insights-topic-reviewed-task.v1".into(),
        state: "ready".into(),
        reason_code: None,
        payload,
        origin: "reviewed".into(),
        projection: Some(Projection {
            slot: "task".into(),
            ordinal: 0,
        }),
        dependencies: vec![Dependency {
            fragment_key: "task".into(),
            group_key: "comment".into(),
            evidence_ref: Some(body.evidence_ref),
            upstream_revision_ref: None,
            role: "support".into(),
            use_kind: "fact".into(),
        }],
    };
    let (task, revision) = save(&mut tx, domain, body.evidence_ref, command).await?;
    tx.commit().await?;
    Ok(json!({"topic_ref":topic,"task_ref":task,"revision_ref":revision}))
}

impl Confirm {
    fn payload(&self) -> Result<Value, ReadError> {
        if [
            (&self.reader, 500),
            (&self.scene, 500),
            (&self.decision, 500),
            (&self.answer_scope, 500),
            (&self.reason, 1000),
        ]
        .into_iter()
        .any(|(text, max)| {
            text.trim().is_empty() || text.chars().count() > max || text.contains(['\0', '█', '�'])
        }) {
            return Err(ReadError::Invalid);
        }

        Ok(json!({
            "origin":"independent",
            "reader":self.reader.trim(),
            "scene":self.scene.trim(),
            "decision":self.decision.trim(),
            "answer_scope":self.answer_scope.trim(),
            "disposition":"propose",
            "reason":self.reason.trim(),
            "fragment_key":"task",
            "fragments":[],
            "evidence_refs":[self.evidence_ref]
        }))
    }
}

async fn source(
    conn: &mut PgConnection,
    viewer: &Viewer,
    material: Uuid,
    body: &Confirm,
) -> Result<(Uuid, String), ReadError> {
    let item = materials::current_in(&mut *conn, viewer, material, body.revision_ref).await?;
    let profile: Uuid =
        serde_json::from_value(item["profile_ref"].clone()).map_err(|_| ReadError::NotVisible)?;
    let is_counter: bool = sqlx::query_scalar(
        "SELECT r.payload->>'counter' IS NOT DISTINCT FROM 'true'
             OR EXISTS(SELECT FROM insights_research_dependency d
                       WHERE d.revision_ref=r.revision_ref AND d.role='counter')
         FROM insights_research_revision r WHERE r.revision_ref=$1",
    )
    .bind(body.revision_ref)
    .fetch_one(&mut *conn)
    .await?;
    if is_counter
        || item["counter"] == true
        || !item["quotes"].as_array().is_some_and(|quotes| {
            quotes
                .iter()
                .any(|entry| entry["evidence_ref"] == json!(body.evidence_ref))
        })
    {
        return Err(ReadError::Invalid);
    }
    let contribution = promotion::utterances(&mut *conn, &[body.evidence_ref])
        .await?
        .remove(&body.evidence_ref)
        .ok_or(ReadError::Invalid)?;

    Ok((profile, contribution.key))
}

async fn save(
    conn: &mut PgConnection,
    domain: Uuid,
    evidence_ref: Uuid,
    mut command: RevisionCommand,
) -> Result<(Uuid, Uuid), ReadError> {
    let current: Option<(Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT o.object_ref,r.revision_ref,
           r.state IN ('ready','partial') AND EXISTS(
               SELECT FROM insights_research_dependency d
               WHERE d.revision_ref=r.revision_ref AND d.evidence_ref=$3 AND d.role='support'
           )
         FROM insights_research_object o JOIN insights_research_revision r USING(object_ref)
         WHERE o.domain_ref=$1 AND o.kind='task' AND o.business_key=$2
         ORDER BY r.revision DESC LIMIT 1",
    )
    .bind(domain)
    .bind(&command.business_key)
    .bind(evidence_ref)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((task, previous, reused)) = current {
        if reused {
            return Ok((task, previous));
        }
        command.object_ref = task;
        command.previous_revision_ref = Some(previous);
    }
    match write::accept_in(conn, &command, None).await? {
        WriteOutcome::Accepted(revision) | WriteOutcome::Unchanged(revision) => {
            Ok((command.object_ref, revision))
        }
        WriteOutcome::Conflict => Err(ReadError::VersionChanged),
        _ => Err(ReadError::Invalid),
    }
}
