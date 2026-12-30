use super::super::{publish, recipe, status};
use super::{METHOD, PRODUCER, ReviewedSlot, Slot, fail};
use crate::{
    insights::research::{
        source::SourceSpec,
        write::{self, Dependency, EvidenceCommand, Projection, RevisionCommand, WriteOutcome},
    },
    research_text::content_hash,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeSet;
use uuid::Uuid;

pub(super) struct Approval<'a> {
    pub(super) actor: Uuid,
    pub(super) digest: &'a str,
    pub(super) manifest: &'a str,
}

impl Approval<'_> {
    pub(super) fn event_key(&self, slot: &Slot) -> String {
        format!(
            "{METHOD}:{}:{}:{}:{}",
            self.digest, self.manifest, slot.profile_ref, slot.slot
        )
    }
}

pub(super) struct Replay {
    pub(super) need_ref: Uuid,
    pub(super) revision: Uuid,
    attributed_keys: Vec<String>,
}

impl Replay {
    pub(super) fn verify(&self, slot: &Slot, previous: &publish::Previous) -> sqlx::Result<()> {
        if previous.reference != Some(self.revision)
            || !previous.fully_preservable()
            || self
                .attributed_keys
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<_>>()
                != slot
                    .fragments
                    .iter()
                    .map(|fragment| fragment.key.as_str())
                    .collect()
            || self
                .attributed_keys
                .iter()
                .any(|key| !previous.fragments.contains_key(key))
        {
            return Err(fail("direct_research_replay_changed"));
        }
        Ok(())
    }
}

pub(super) async fn recorded_replay(
    conn: &mut PgConnection,
    domain: Uuid,
    slot: &Slot,
    approval: &Approval<'_>,
) -> sqlx::Result<Option<Replay>> {
    let recorded: Option<(Uuid, Uuid, Vec<String>)> = sqlx::query_as(
        "SELECT n.need_ref,e.after_ref,array(SELECT p.fragment_key FROM insights_research_provenance p
            WHERE p.revision_ref=e.after_ref AND p.binding_ref=b.binding_ref
              AND p.result_ref=e.after_ref AND p.invocation_ref IS NULL)
         FROM insights_research_event e
         JOIN insights_research_binding b ON b.command_ref=e.event_ref AND b.accepted_result_ref=e.after_ref
         JOIN insights_research_need n ON n.need_ref=b.need_ref AND n.domain_ref=e.domain_ref
         WHERE e.event_key=$1 AND e.event_kind='revision_accepted' AND e.actor_ref=$2
           AND n.domain_ref=$3 AND n.profile_ref=$4 AND n.work_ref=$5 AND n.lane='A' AND n.question_key=$6
           AND e.before_ref IS NOT DISTINCT FROM $7
           AND b.producer_kind=$8 AND b.input_fingerprint=$9 AND b.method=$10",
    ).bind(approval.event_key(slot)).bind(approval.actor).bind(domain).bind(slot.profile_ref)
        .bind(slot.work_ref).bind(&slot.slot).bind(slot.expected_revision_ref)
        .bind(PRODUCER).bind(approval.digest).bind(METHOD).fetch_optional(conn).await?;
    Ok(
        recorded.map(|(need_ref, revision, attributed_keys)| Replay {
            need_ref,
            revision,
            attributed_keys,
        }),
    )
}

pub(super) async fn append(
    conn: &mut PgConnection,
    reviewed: &ReviewedSlot<'_>,
    actor: Uuid,
    event_key: &str,
    approval: &str,
) -> sqlx::Result<Uuid> {
    let slot = reviewed.slot;
    let (payload, ready) = reviewed.projection();
    let publication = publish::Publication::for_projection(
        &slot.slot,
        reviewed.satisfied,
        ready,
        &payload,
        &reviewed.plan,
    );
    let mut dependencies = reviewed.previous.dependencies.clone();
    for (fragment, citations) in slot.fragments.iter().zip(&reviewed.sources) {
        for spec in citations {
            let evidence = register(conn, spec, actor, event_key).await?;
            dependencies.push(Dependency {
                fragment_key: fragment.key.clone(),
                group_key: "direct".into(),
                evidence_ref: Some(evidence),
                upstream_revision_ref: None,
                role: "support".into(),
                use_kind: "fact".into(),
            });
        }
    }
    let command = RevisionCommand {
        event_key: event_key.into(),
        actor_ref: actor,
        profile_ref: slot.profile_ref,
        object_ref: reviewed.previous.object.unwrap_or_else(Uuid::new_v4),
        kind: "block".into(),
        business_key: format!("{}:{}", slot.profile_ref, slot.slot),
        previous_revision_ref: slot.expected_revision_ref,
        method_version: METHOD.into(),
        schema_version: "insights-research.block.v1".into(),
        state: if ready { "ready" } else { "partial" }.into(),
        reason_code: None,
        payload,
        origin: "reviewed".into(),
        projection: Some(Projection {
            slot: slot.slot.clone(),
            ordinal: 0,
        }),
        dependencies,
    };
    let WriteOutcome::Accepted(revision) = write::accept_in(conn, &command, None).await? else {
        return Err(fail("direct_research_revision_rejected"));
    };
    trace(conn, reviewed, revision, event_key, approval).await?;
    refresh_need(conn, reviewed, publication).await?;
    Ok(revision)
}

async fn register(
    conn: &mut PgConnection,
    spec: &SourceSpec,
    actor: Uuid,
    approved_event: &str,
) -> sqlx::Result<Uuid> {
    let command = EvidenceCommand {
        event_key: content_hash(
            &json!([
                approved_event,
                "text",
                spec.kind,
                spec.source_ref,
                spec.source_version,
                spec.locator
            ])
            .to_string(),
        ),
        actor_ref: actor,
        source: spec.clone(),
        semantic_digest: None,
        occurred_at: None,
    };
    let evidence = publish::accepted(write::accept_evidence(conn, &command, None).await?)
        .ok_or_else(|| fail("direct_research_evidence_rejected"))?;
    if !write::evidence_matches(conn, evidence, spec).await? {
        return Err(fail("direct_research_evidence_version_mismatch"));
    }
    Ok(evidence)
}

async fn trace(
    conn: &mut PgConnection,
    reviewed: &ReviewedSlot<'_>,
    revision: Uuid,
    event_key: &str,
    approval: &str,
) -> sqlx::Result<()> {
    if let Some(previous) = reviewed.previous.reference {
        let retained: Vec<_> = reviewed
            .previous
            .fragments
            .keys()
            .map(String::as_str)
            .collect();
        publish::copy_provenance(conn, previous, revision, &retained).await?;
    }
    let binding: Uuid = sqlx::query_scalar(
        "INSERT INTO insights_research_binding(need_ref,producer_kind,command_ref,method,input_fingerprint,
                disposition,accepted_result_ref)
         SELECT $1,$2,event_ref,$3,$4,'produced',$5 FROM insights_research_event
         WHERE event_key=$6 AND event_kind='revision_accepted' AND after_ref=$5 RETURNING binding_ref",
    ).bind(reviewed.need.reference).bind(PRODUCER).bind(METHOD).bind(approval).bind(revision).bind(event_key)
        .fetch_one(&mut *conn).await?;
    let link = recipe::Link {
        binding,
        result: revision,
        invocation: None,
    };
    for key in reviewed.keys() {
        publish::add_provenance(conn, revision, key, &link).await?;
    }
    Ok(())
}

async fn refresh_need(
    conn: &mut PgConnection,
    reviewed: &ReviewedSlot<'_>,
    publication: publish::Publication,
) -> sqlx::Result<()> {
    let (state, reason) = reviewed.plan.status(publication);
    let mut detail = reviewed
        .need_detail
        .as_object()
        .cloned()
        .unwrap_or_default();
    detail.remove("text_satisfied_visual_pending");
    if let Value::Object(current) = reviewed.plan.publication_detail(publication) {
        detail.extend(current);
    }
    status(conn, &reviewed.need, state, reason, Value::Object(detail)).await
}
