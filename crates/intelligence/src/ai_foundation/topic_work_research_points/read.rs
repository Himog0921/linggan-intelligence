use super::super::{content_understanding, store::FoundationError};
use linggan_evidence::creator_discovery::Fragment;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

const READ: &str = "
 SELECT r.request_ref,r.domain_ref,r.work_ref,r.core_request_ref,r.core_revision_ref,
        r.method_version,p.research_points,p.created_at::text AS time,
        current_revision.revision_ref AS current_revision
 FROM linggan_topic_work_research_points_request r
 JOIN linggan_topic_work_research_points_result p USING(request_ref)
 JOIN observation_domain d USING(domain_ref)
 LEFT JOIN linggan_content_understanding_core_revision basis
    ON basis.revision_ref=r.core_revision_ref AND basis.base_request_ref=r.core_request_ref
 LEFT JOIN LATERAL (
    SELECT revision_ref FROM linggan_content_understanding_core_revision rev
    WHERE rev.base_request_ref=r.core_request_ref AND rev.created_at<=statement_timestamp()
    ORDER BY rev.created_at DESC,rev.revision_ref DESC LIMIT 1
 ) current_revision ON true
 WHERE d.status='active' AND p.research_points IS NOT NULL
   AND EXISTS(SELECT 1 FROM insights_research_usage u WHERE u.domain_ref=r.domain_ref AND u.content_public_ref=r.work_ref AND u.role='primary')
   AND ($1::uuid IS NULL OR r.domain_ref=$1) AND ($2::uuid IS NULL OR r.request_ref=$2)
   AND ($3::uuid[] IS NULL OR r.work_ref=ANY($3))
 ORDER BY r.domain_ref,r.work_ref,(r.core_revision_ref IS NOT DISTINCT FROM current_revision.revision_ref) DESC,
          basis.created_at DESC NULLS LAST,p.created_at DESC,r.request_ref DESC";

pub(crate) struct ResearchPoints {
    pub request_ref: Uuid,
    pub domain_ref: Uuid,
    pub work_ref: Uuid,
    pub core_ref: Uuid,
    pub revision_ref: Option<Uuid>,
    pub current_revision: bool,
    pub method: String,
    pub time: String,
    pub output: Value,
    pub fragments: Vec<Fragment>,
}

struct Source {
    domain_ref: Uuid,
    work_ref: Uuid,
    core_request_ref: Uuid,
    core_revision_ref: Option<Uuid>,
}

fn source(row: &sqlx::postgres::PgRow) -> Source {
    Source {
        domain_ref: row.get("domain_ref"),
        work_ref: row.get("work_ref"),
        core_request_ref: row.get("core_request_ref"),
        core_revision_ref: row.get("core_revision_ref"),
    }
}

async fn restore_in(
    tx: &mut Transaction<'_, Postgres>,
    row: &sqlx::postgres::PgRow,
    base: &Value,
) -> Result<Option<ResearchPoints>, FoundationError> {
    let source = source(row);
    let revision: Option<Value> = if let Some(reference) = source.core_revision_ref {
        sqlx::query_scalar(
            "SELECT result->'card' FROM linggan_content_understanding_core_revision
             WHERE revision_ref=$1 AND base_request_ref=$2",
        )
        .bind(reference)
        .bind(source.core_request_ref)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        Some(base.clone())
    };
    let Some(card) = revision else { return Ok(None) };
    let Some(fragments) = crate::topic_map_research::card_fragments(source.work_ref, &card) else {
        return Ok(None);
    };
    Ok(Some(ResearchPoints {
        request_ref: row.get("request_ref"),
        domain_ref: source.domain_ref,
        work_ref: source.work_ref,
        core_ref: source.core_request_ref,
        revision_ref: source.core_revision_ref,
        current_revision: source.core_revision_ref == row.get::<Option<Uuid>, _>("current_revision"),
        method: row.get("method_version"),
        time: row.get("time"),
        output: row.get("research_points"),
        fragments,
    }))
}

pub(crate) async fn read_reference_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    reference: Uuid,
) -> Result<Option<ResearchPoints>, FoundationError> {
    let Some(row) = sqlx::query(READ)
        .bind(domain)
        .bind(reference)
        .bind(Option::<&[Uuid]>::None)
        .fetch_optional(&mut **tx)
        .await?
    else {
        return Ok(None);
    };
    let source = source(&row);
    let cutoff = linggan_evidence::research_dossier::cutoff_in(tx, None).await?;
    let bases = content_understanding::core_cards_in(tx, domain, source.work_ref, &cutoff).await?;
    let Some(base) = bases.iter().find(|card| card["analysisRef"] == json!(source.core_request_ref)) else {
        return Ok(None);
    };
    restore_in(tx, &row, base).await
}

pub(crate) async fn read_current_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Option<Uuid>,
    works: &[Uuid],
) -> Result<HashMap<Uuid, Vec<ResearchPoints>>, FoundationError> {
    if works.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(READ).bind(domain).bind(Option::<Uuid>::None).bind(works)
        .fetch_all(&mut **tx).await?;
    let mut requested = BTreeMap::<Uuid, Vec<Uuid>>::new();
    for row in &rows {
        requested.entry(row.get("domain_ref")).or_default().push(row.get("work_ref"));
    }
    let cutoff = linggan_evidence::research_dossier::cutoff_in(tx, None).await?;
    let mut bases = HashMap::new();
    for (domain, mut works) in requested {
        works.sort_unstable();
        works.dedup();
        let cards = content_understanding::core_cards_for_works_in(tx, domain, &works, &cutoff).await?;
        for (work, cards) in cards {
            if let Some(card) = cards.into_iter().next() {
                bases.insert((domain, work), card);
            }
        }
    }
    let mut results = HashMap::<Uuid, Vec<ResearchPoints>>::new();
    let mut used = HashSet::new();
    for row in &rows {
        let source = source(row);
        let key = (source.domain_ref, source.work_ref);
        let Some(base) = bases.get(&key).filter(|card| card["analysisRef"] == json!(source.core_request_ref)) else {
            continue;
        };
        if !used.contains(&key)
            && let Some(points) = restore_in(tx, row, base).await?
        {
            used.insert(key);
            results.entry(source.work_ref).or_default().push(points);
        }
    }
    Ok(results)
}
