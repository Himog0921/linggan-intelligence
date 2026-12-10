//! Immutable acceptance of one verified discussion batch and exact definition versions.
use super::*;
use crate::model_settings::ModelError;
use crate::topic_map_research_analysis::{ResolutionOutput, UnitDecision};
use sqlx::{Postgres, Transaction};

pub(crate) struct Acceptance<'a> {
    pub input: &'a ResearchInput,
    pub task: Uuid,
    pub invocation: Uuid,
    pub units: &'a [(String, Discussion)],
    pub resolution: &'a ResolutionOutput,
    pub candidates: &'a Value,
    pub recall: &'a Value,
}

pub(crate) async fn accept_in(
    tx: &mut Transaction<'_, Postgres>,
    batch: Acceptance<'_>,
) -> Result<Vec<Value>, ModelError> {
    if batch
        .resolution
        .decisions
        .iter()
        .any(|decision| decision.status == "new" || decision.proposed_topic.is_some())
    {
        return Err(ModelError::InvalidOutput);
    }
    if crate::ai_foundation::topic_comment_source::is_comment(batch.input) {
        crate::ai_foundation::topic_comment_source::validate_matched_only(batch.resolution)
            .map_err(|_| ModelError::InvalidOutput)?;
    }
    let domain = batch.input.domain["domainRef"]
        .as_str()
        .and_then(|s| s.parse::<Uuid>().ok())
        .ok_or(ModelError::Source)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,120))")
        .bind(format!("topic-core:{domain}"))
        .execute(&mut **tx)
        .await?;
    // Manual binding and structure edits serialize on the command lock. Catalog publication
    // takes these two locks in this same order.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('topic-map:commands',0))")
        .execute(&mut **tx)
        .await?;
    let (current, _) = super::qualified_catalog_in(tx, domain).await?;
    let versions = |rows: &Value| -> Result<std::collections::BTreeSet<(Uuid, Uuid)>, ModelError> {
        rows.as_array()
            .ok_or(ModelError::InvalidOutput)?
            .iter()
            .map(|row| {
                let topic = serde_json::from_value(row["topicRef"].clone())
                    .map_err(|_| ModelError::InvalidOutput)?;
                let definition = serde_json::from_value(row["definitionRef"].clone())
                    .map_err(|_| ModelError::InvalidOutput)?;
                Ok((topic, definition))
            })
            .collect()
    };
    let frozen = versions(batch.candidates)?;
    let current = versions(&current)?;
    if batch.recall["assignmentContract"] == crate::ai_foundation::ASSIGNMENT_CONTRACT
        || batch.recall["assignmentContract"] == crate::ai_foundation::ASSIGNMENT_UNIT_CONTRACT
    {
        if frozen != current {
            return Err(ModelError::Conflict);
        }
    } else if !frozen.is_subset(&current) {
        return Err(ModelError::Source);
    }
    let mut projected = Vec::new();
    for decision in &batch.resolution.decisions {
        projected.push(accept_unit(tx, &batch, domain, decision).await?);
    }
    Ok(projected)
}

async fn accept_unit(
    tx: &mut Transaction<'_, Postgres>,
    batch: &Acceptance<'_>,
    domain: Uuid,
    decision: &UnitDecision,
) -> Result<Value, ModelError> {
    let input = batch.input;
    let candidates = batch.candidates;
    let (_, discussion) = batch
        .units
        .iter()
        .find(|(id, _)| id == &decision.unit_id)
        .ok_or(ModelError::InvalidOutput)?;
    let unit_ref = Uuid::parse_str(
        decision
            .unit_id
            .get(..32)
            .ok_or(ModelError::InvalidOutput)?,
    )
    .map_err(|_| ModelError::InvalidOutput)?;
    let refs:Vec<_>=discussion.evidence.iter().filter_map(|c|input.fragments.iter().find(|f|f.fragment_id==c.fragment_id)
            .map(|f|json!({"fragmentId":f.fragment_id,"sourceRef":f.source_ref,"sourceVersion":f.source_version,"field":f.field,"anchor":f.structure,"start":c.start,"end":c.end}))).collect();
    sqlx::query("INSERT INTO linggan_topic_map_discussion_unit(unit_ref,domain_ref,work_public_ref,unit_key,statement,speaker_role,evidence_role,evidence_refs,method_version) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)ON CONFLICT(domain_ref,work_public_ref,unit_key)DO NOTHING")
            .bind(unit_ref).bind(domain).bind(input.work.work_ref).bind(&decision.unit_id).bind(&discussion.statement)
            .bind(&discussion.speaker_role).bind(&discussion.evidence_role).bind(json!(refs)).bind(METHOD_VERSION).execute(&mut **tx).await?;
    let resolution_ref = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_topic_map_unit_resolution(resolution_ref,unit_ref,invocation_ref,task_ref,status,reason,candidate_manifest)VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(resolution_ref).bind(unit_ref).bind(batch.invocation).bind(batch.task).bind(&decision.status).bind(&decision.reason)
            .bind(json!({"topics":candidates.as_array().into_iter().flatten().map(|c|json!({"topicRef":c["topicRef"],"definitionRef":c["definitionRef"],"recallScore":c["recallScore"]})).collect::<Vec<_>>(),"recall":batch.recall})).execute(&mut **tx).await?;
    let mut assignments = Vec::new();
    for matched in &decision.matches {
        let row = candidates
            .as_array()
            .and_then(|rows| {
                rows.iter().find(|row| {
                    row["topicRef"] == json!(matched.topic_ref)
                        && row["definitionRef"] == json!(matched.definition_ref)
                })
            })
            .ok_or(ModelError::InvalidOutput)?;
        sqlx::query("INSERT INTO linggan_topic_map_unit_assignment(resolution_ref,topic_ref,definition_ref,reason)VALUES($1,$2,$3,$4)")
            .bind(resolution_ref).bind(matched.topic_ref).bind(matched.definition_ref).bind(&matched.reason).execute(&mut **tx).await?;
        assignments.push(
            json!({"topicRef":matched.topic_ref,"definitionRef":matched.definition_ref,
            "label":row["label"].as_str().unwrap_or(&discussion.label),"reason":matched.reason}),
        );
    }
    Ok(
        json!({"unitId":decision.unit_id,"unitRef":unit_ref,"resolutionRef":resolution_ref,
            "label":discussion.label,"statement":discussion.statement,"sourceUnitId":discussion.source_unit_id,"speakerRole":discussion.speaker_role,
            "evidenceRole":discussion.evidence_role,"rationale":discussion.rationale,"evidence":discussion.evidence,
            "status":decision.status,"reason":decision.reason,"hierarchy":null,"proposedTopic":null,"relations":decision.relations,"comparedDefinitionRefs":candidates.as_array().into_iter().flatten().map(|c|c["definitionRef"].clone()).collect::<Vec<_>>(),
            "assignments":assignments,
            "recall":batch.recall}),
    )
}

#[cfg(test)]
#[path = "acceptance/tests.rs"]
mod tests;
