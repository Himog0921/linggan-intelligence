//! Publish an explicitly reviewed catalog into the existing versioned Topic Map.
use crate::{
    research_text::{content_hash, valid_text},
    topic_map::TopicMapError,
    topic_map_core,
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

/// Identity is supplied by the frozen catalog. A revision retains its topicRef
/// and has a different definitionRef, even when only a boundary changes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    topic_ref: Uuid,
    definition_ref: Uuid,
    label: String,
    definition: String,
    inclusion_criteria: Vec<String>,
    exclusion_criteria: Vec<String>,
    concept_role: String,
    quality_state: String,
}

fn parse_file(file: &str, sha: &str) -> Result<Vec<Definition>, TopicMapError> {
    if content_hash(file) != sha {
        return Err(TopicMapError::Invalid("catalog file sha256 mismatch"));
    }
    let mut rows: Vec<Definition> =
        serde_json::from_str(file).map_err(|_| TopicMapError::Invalid("invalid catalog fields"))?;
    let mut topics = BTreeSet::new();
    let mut definitions = BTreeSet::new();
    let mut labels = BTreeSet::new();
    let criteria_valid = |items: &[String]| {
        (1..=8).contains(&items.len()) && items.iter().all(|s| valid_text(s, 2000))
    };
    if rows.is_empty()
        || rows.iter().any(|r| {
            r.topic_ref.is_nil()
                || r.definition_ref.is_nil()
                || !topics.insert(r.topic_ref)
                || !definitions.insert(r.definition_ref)
                || !labels.insert(r.label.trim().to_owned())
                || !valid_text(&r.label, 120)
                || !valid_text(&r.definition, 2000)
                || !criteria_valid(&r.inclusion_criteria)
                || !criteria_valid(&r.exclusion_criteria)
                || r.concept_role != "topic"
                || r.quality_state != "current"
        })
    {
        return Err(TopicMapError::Invalid(
            "invalid or duplicate catalog definition",
        ));
    }
    rows.sort_by_key(|r| r.topic_ref);
    Ok(rows)
}

pub async fn publish_catalog(
    db: &Database,
    domain: Uuid,
    file: &str,
    expected_sha256: &str,
) -> Result<Value, TopicMapError> {
    let definitions = parse_file(file, expected_sha256)?;
    let mut tx = db.pool().begin().await?;
    // The acceptor holds this lock while checking exact definitions and writing assignments.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,120))")
        .bind(format!("topic-core:{domain}"))
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('topic-map:commands',0))")
        .execute(&mut *tx)
        .await?;
    let active_domain: Option<Uuid> = sqlx::query_scalar(
        "SELECT domain_ref FROM observation_domain WHERE domain_ref=$1 AND status='active' FOR SHARE")
        .bind(domain).fetch_optional(&mut *tx).await?;
    if active_domain.is_none() {
        return Err(TopicMapError::NotFound);
    }

    if let Some(receipt) = sqlx::query_scalar::<_, Value>(
        "SELECT receipt - 'directionHistory' FROM linggan_topic_map_structure_receipt
         WHERE domain_ref=$1 AND kind='catalog_publish' AND request_hash=$2",
    )
    .bind(domain)
    .bind(expected_sha256)
    .fetch_optional(&mut *tx)
    .await?
    {
        // A replay cannot resurrect superseded definitions or silently undo a later release.
        verify_catalog_in(&mut tx, domain, &definitions).await?;
        tx.commit().await?;
        return Ok(receipt);
    }

    let ids: Vec<Uuid> = definitions.iter().map(|r| r.topic_ref).collect();
    let replaced: Vec<(Uuid,Uuid)> = sqlx::query_as(
        "SELECT b.topic_ref,d.definition_ref FROM
         (SELECT DISTINCT ON(topic_ref) topic_ref,domain_ref FROM linggan_topic_map_binding ORDER BY topic_ref,version DESC)b
         JOIN LATERAL(SELECT definition_ref FROM linggan_topic_definition WHERE topic_ref=b.topic_ref ORDER BY version DESC LIMIT 1)d ON true
         WHERE b.domain_ref=$1 AND b.topic_ref<>ALL($2)
         AND NOT EXISTS(SELECT FROM linggan_topic_map_structure_source s WHERE s.topic_ref=b.topic_ref)
         ORDER BY b.topic_ref")
        .bind(domain).bind(&ids).fetch_all(&mut *tx).await?;
    let mut changed: BTreeSet<Uuid> = replaced.iter().map(|(topic, _)| *topic).collect();
    let active = topic_map_core::qualified_catalog_in(&mut tx, domain)
        .await
        .map_err(|e| TopicMapError::Source(e.to_string()))?
        .0;
    for row in active.as_array().into_iter().flatten() {
        if let Some(entry) = definitions.iter().find(|r| {
            row["topicRef"] == json!(r.topic_ref) && row["definitionRef"] != json!(r.definition_ref)
        }) {
            changed.insert(entry.topic_ref);
        }
    }
    let history =
        crate::topic_map::direction_history::capture_in(&mut tx, domain, &changed).await?;
    let release = Uuid::new_v4();
    let receipt = json!({"requestRef":release,"domainRef":domain,"kind":"catalog_publish",
        "catalogSha256":expected_sha256,"definitionCount":definitions.len(),"supersededCount":replaced.len()});
    let mut stored_receipt = receipt.clone();
    stored_receipt["directionHistory"] = history;
    sqlx::query("INSERT INTO linggan_topic_map_structure_receipt(request_ref,domain_ref,request_hash,preview_hash,kind,receipt)
        VALUES($1,$2,$3,$3,'catalog_publish',$4)")
        .bind(release).bind(domain).bind(expected_sha256).bind(&stored_receipt).execute(&mut *tx).await?;
    for r in &definitions {
        publish_definition(&mut tx, domain, release, r).await?;
        sqlx::query("INSERT INTO linggan_topic_map_structure_destination(request_ref,topic_ref,definition_ref) VALUES($1,$2,$3)")
            .bind(release).bind(r.topic_ref).bind(r.definition_ref).execute(&mut *tx).await?;
    }
    for (topic, definition) in replaced {
        sqlx::query("INSERT INTO linggan_topic_map_structure_source(request_ref,topic_ref,definition_ref) VALUES($1,$2,$3)")
            .bind(release).bind(topic).bind(definition).execute(&mut *tx).await?;
    }
    verify_catalog_in(&mut tx, domain, &definitions).await?;
    tx.commit().await?;
    Ok(receipt)
}

async fn publish_definition(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    release: Uuid,
    r: &Definition,
) -> Result<(), TopicMapError> {
    let current=sqlx::query("SELECT b.domain_ref,d.version,d.definition_ref,
        EXISTS(SELECT FROM linggan_topic_map_structure_source s WHERE s.topic_ref=w.topic_ref) AS replaced,
        c.catalog_receipt_ref FROM linggan_topic_workspace w
        LEFT JOIN LATERAL(SELECT * FROM linggan_topic_definition WHERE topic_ref=w.topic_ref ORDER BY version DESC LIMIT 1)d ON true
        LEFT JOIN LATERAL(SELECT domain_ref FROM linggan_topic_map_binding WHERE topic_ref=w.topic_ref ORDER BY version DESC LIMIT 1)b ON true
        LEFT JOIN linggan_topic_map_concept_rule c USING(definition_ref)
        WHERE w.topic_ref=$1 FOR UPDATE OF w")
        .bind(r.topic_ref).fetch_optional(&mut **tx).await?;
    let version = if let Some(row) = current {
        if row.get::<Option<Uuid>, _>("domain_ref") != Some(domain)
            || row.get::<bool, _>("replaced")
            || row.get::<Option<Uuid>, _>("catalog_receipt_ref").is_none()
        {
            return Err(TopicMapError::Conflict);
        }
        if row.get::<Uuid, _>("definition_ref") == r.definition_ref {
            return Ok(());
        }
        row.get::<i32, _>("version")
            .checked_add(1)
            .ok_or(TopicMapError::Conflict)?
    } else {
        sqlx::query("INSERT INTO linggan_topic_workspace(topic_ref,domain_key,canonical_key) VALUES($1,$2,$3)")
            .bind(r.topic_ref).bind(format!("domain-{}",domain.simple()))
            .bind(format!("catalog-{}",r.topic_ref.simple())).execute(&mut **tx).await?;
        1
    };
    let identity = topic_map_core::concept_identity(
        &r.definition,
        &r.inclusion_criteria,
        &r.exclusion_criteria,
    );
    let definition_hash = content_hash(
        &serde_json::to_string(r).map_err(|_| TopicMapError::Invalid("catalog definition"))?,
    );
    sqlx::query(include_str!("topic_catalog/publish_definition.sql"))
        .bind(r.definition_ref)
        .bind(r.topic_ref)
        .bind(version)
        .bind(&r.label)
        .bind(&r.definition)
        .bind(release)
        .bind(domain)
        .bind(identity)
        .bind(&r.inclusion_criteria)
        .bind(&r.exclusion_criteria)
        .bind(definition_hash)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Read the exact current catalog that assignment consumes, including the normal
/// qualification of machine-induced sources.
pub async fn read_catalog(db: &Database, domain: Uuid) -> Result<Value, TopicMapError> {
    let mut tx = db.pool().begin().await?;
    let (rows, _) = topic_map_core::qualified_catalog_in(&mut tx, domain)
        .await
        .map_err(|e| TopicMapError::Source(e.to_string()))?;
    tx.commit().await?;
    Ok(rows)
}

async fn verify_catalog_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    expected: &[Definition],
) -> Result<(), TopicMapError> {
    let (rows, _) = topic_map_core::qualified_catalog_in(tx, domain)
        .await
        .map_err(|e| TopicMapError::Source(e.to_string()))?;
    let rows = rows.as_array().ok_or(TopicMapError::Conflict)?;
    if rows.len() != expected.len() {
        return Err(TopicMapError::Conflict);
    }
    for (actual, r) in rows.iter().zip(expected) {
        let target = json!(r);
        if target
            .as_object()
            .unwrap()
            .iter()
            .any(|(k, v)| actual.get(k) != Some(v))
        {
            return Err(TopicMapError::Conflict);
        }
    }
    Ok(())
}
