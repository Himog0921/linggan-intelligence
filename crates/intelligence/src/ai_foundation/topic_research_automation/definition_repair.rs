//! Reclassify published author sources against a new catalog without regenerating research.
use super::{FoundationError, units};
use crate::ai_foundation::{
    batch_store::BatchKind, store::Command, topic_comment_source, topic_research as owner,
    topic_research_packet::assignment_unit,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

pub(super) const CANDIDATES_SQL: &str = concat!(
    "WITH reentry AS (",
    include_str!("assignment_reentry.sql"),
    "), ",
    include_str!("definition_candidates.sql"),
);

pub(super) async fn tick(
    db: &Database,
    cursor: &mut Option<(Uuid, Uuid)>,
) -> Result<usize, FoundationError> {
    let rows = sqlx::query(CANDIDATES_SQL)
        .bind([
            crate::topic_map_research_analysis::METHOD_VERSION,
            crate::topic_map_research_analysis::AUTHOR_ASSIGNMENT_METHOD,
        ].as_slice())
        .bind(cursor.map(|v| v.0))
        .bind(cursor.map(|v| v.1))
        .fetch_all(db.pool())
        .await?;
    if rows.is_empty() {
        *cursor = None;
    }
    let mut offset = 0;
    let mut queued = 0;
    while offset < rows.len() {
        let domain = rows[offset].get::<Uuid, _>("domain_ref");
        let method: String = rows[offset].get("method_version");
        let end = offset
            + rows[offset..]
                .iter()
                .take(assignment_unit::MAX_SOURCES)
                .take_while(|row| row.get::<Uuid, _>("domain_ref") == domain
                    && row.get::<&str, _>("method_version") == method)
                .count();
        match enqueue(db, domain, &method, &rows[offset..end]).await {
            Ok((stored, examined)) => {
                offset += examined;
                queued += usize::from(stored);
            }
            Err(FoundationError::Database(error)) => return Err(error.into()),
            Err(FoundationError::AdmissionDenied(reasons))
                if reasons.iter().any(|r| r == "topic_automatic_queue_full") =>
            {
                offset = end;
            }
            Err(_) => offset = end,
        }
        *cursor = Some((domain, rows[offset - 1].get("window_ref")));
    }
    Ok(queued)
}

async fn enqueue(
    db: &Database,
    domain: Uuid,
    method: &str,
    rows: &[PgRow],
) -> Result<(bool, usize), FoundationError> {
    let mut tx = db.pool().begin().await?;
    let config = units::active_config_in(&mut tx).await?;
    units::check_domain_capacity(&mut tx, domain).await?;
    sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1,120))")
        .bind(format!("topic-core:{domain}"))
        .execute(&mut *tx)
        .await?;
    let catalog = crate::topic_map_core::catalog_in(&mut tx, domain)
        .await
        .map_err(|error| match error {
            crate::model_settings::ModelError::Database(error) => FoundationError::Database(error),
            _ => FoundationError::Invalid,
        })?;
    let versions = topic_comment_source::catalog_versions(&catalog);
    let (system, instruction) = units::prompt_in(&mut tx, config).await?;
    let mut sources = Vec::new();
    let mut identity = Vec::new();
    let mut examined = 0;
    for row in rows {
        let source: Uuid = row.get("window_ref");
        match source_window(&mut tx, domain, source, row.get("versions"), &catalog).await {
            Ok(window) => sources.push((Uuid::new_v4(), window)),
            Err(FoundationError::AdmissionDenied(_)) => {
                examined += 1;
                continue;
            }
            Err(error) => return Err(error),
        }
        if units::fit_count(&sources, &system, &instruction)? < sources.len() {
            sources.pop();
            if sources.is_empty() {
                examined += 1;
                continue;
            }
            break;
        }
        identity.push(source);
        examined += 1;
    }
    if sources.is_empty() {
        return Ok((false, examined));
    }
    identity.sort_unstable();
    let identity = json!({"contract":assignment_unit::CONTRACT,"domainRef":domain,"sources":identity,
        "catalogVersions":versions,"kind":"reassignment","method":method});
    let hash = linggan_evidence::creator_discovery::hash(&identity.to_string());
    let command_ref = Uuid::parse_str(&hash[..32]).map_err(|_| FoundationError::Invalid)?;
    let command =
        Command::begin_in(tx, command_ref, "topic_definition_repair_unit", &identity).await?;
    if command.replay::<owner::Receipt>()?.is_some() {
        return Ok((false, examined));
    }
    units::insert(
        command,
        command_ref,
        domain,
        config,
        BatchKind::Automatic,
        "reassignment",
        &versions,
        sources,
    )
    .await?;
    Ok((true, examined))
}

async fn source_window(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    source: Uuid,
    versions: Value,
    catalog: &Value,
) -> Result<units::Window, FoundationError> {
    let row=sqlx::query(
        "SELECT w.input_refs,w.input_hash,w.work_ref,
          COALESCE(w.input_refs->>'assignmentSourceCutoff',to_char(r.knowledge_cutoff AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')) AS cutoff,result.core_json
         FROM linggan_topic_research_window w JOIN linggan_topic_research_run r USING(run_ref)
         JOIN linggan_topic_research_result result USING(window_ref)
         WHERE w.window_ref=$1 AND r.domain_ref=$2 AND NOT EXISTS (
          SELECT FROM linggan_topic_map_structure_receipt publication
          WHERE publication.domain_ref=$2 AND publication.kind='catalog_publish'
            AND publication.created_at>result.created_at
            AND EXISTS (SELECT FROM linggan_topic_map_structure_source retired WHERE retired.request_ref=publication.request_ref))",
    ).bind(source).bind(domain).fetch_optional(&mut **tx).await?
        .ok_or_else(||FoundationError::AdmissionDenied(vec!["topic_dependency_failed".into()]))?;
    let mut manifest: Value = row.get("input_refs");
    let method = manifest["methodVersion"].as_str().ok_or(FoundationError::Invalid)?;
    let hash: String = row.get("input_hash");
    let conflict: bool = sqlx::query_scalar(
        "SELECT EXISTS(
         SELECT FROM linggan_topic_research_window w
         JOIN linggan_topic_research_run r USING(run_ref)
         JOIN linggan_topic_research_window_outcome c USING(window_ref)
         LEFT JOIN linggan_topic_assignment_unit_window link USING(window_ref)
         LEFT JOIN linggan_topic_assignment_unit unit USING(unit_ref)
         WHERE r.domain_ref=$1 AND w.input_hash=$2
           AND (c.state IN('pending','running') OR c.failure_code='ai_dispatch_unknown'
             OR (unit.source_kind='reassignment' AND unit.catalog_versions=$3 AND unit.method_version=$4)))",
    )
    .bind(domain)
    .bind(&hash)
    .bind(topic_comment_source::catalog_versions(catalog))
    .bind(method)
    .fetch_one(&mut **tx)
    .await?;
    if conflict {
        return Err(FoundationError::AdmissionDenied(vec![
            "ai_prior_dispatch_unresolved".into(),
        ]));
    }
    let core: Value = row.get("core_json");
    if versions
        .as_array()
        .is_some_and(|rows| rows.iter().all(|d| d["previous"].is_null()))
        && !catalog.as_array().into_iter().flatten().any(|definition| {
            core["units"].as_array().into_iter().flatten().any(|unit| {
                matches!(unit["status"].as_str(), Some("unmatched" | "uncertain"))
                    && unit["comparedDefinitionRefs"]
                        .as_array()
                        .is_some_and(|refs| !refs.contains(&definition["definitionRef"]))
            })
        })
    {
        return Err(FoundationError::AdmissionDenied(vec![
            "topic_assignment_not_required".into(),
        ]));
    }
    let root = manifest
        .get("reusedExtractionWindow")
        .and_then(Value::as_str)
        .and_then(|value| value.parse().ok())
        .unwrap_or(source);
    let mut frozen = owner::frozen_in(tx, source).await?;
    frozen.coverage["reusedExtractionWindow"] = json!(root);
    let packet = assignment_unit::source_packet(tx, source, &frozen, catalog).await?;
    manifest["executionMode"] = json!("single_pass");
    manifest["reusedExtractionWindow"] = json!(root);
    manifest["definitionReassessment"] = json!({"sourceWindow":source,"versions":versions});
    Ok(units::Window {
        work: row.get("work_ref"),
        cutoff: row.get("cutoff"),
        hash,
        manifest,
        packet,
    })
}
