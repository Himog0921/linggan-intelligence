//! Saved comment semantics enter the topic assignment queue without another extraction.
use super::{AgeCursor, FoundationError, units};
use crate::ai_foundation::{
    batch_store::BatchKind, store::Command, topic_comment_source as semantic,
    topic_research::Receipt, topic_research_packet::assignment_unit,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Cursor {
    last_domain: Option<Uuid>,
    by_domain: BTreeMap<Uuid, AgeCursor>,
}

pub(super) async fn tick(db: &Database, positions: &mut Cursor) -> Result<usize, FoundationError> {
    let rows = sqlx::query(include_str!("comment_candidates.sql"))
        .bind(json!(positions.by_domain))
        .bind(positions.last_domain)
        .fetch_all(db.pool())
        .await?;
    let Some(first) = rows.first() else {
        return Ok(0);
    };
    let domain: Uuid = first.get("domain_ref");
    positions.last_domain = Some(domain);
    let works: Vec<Uuid> = rows.iter().map(|row| row.get("work_ref")).collect();
    let order = group_by_work(&works, first.get::<i32, _>("free_slots") as usize);
    let sources: Vec<Uuid> = order.iter().map(|&i| rows[i].get("request_ref")).collect();
    let mut consumed = 0;
    let mut queued = 0;
    while consumed < sources.len() {
        let end = (consumed + assignment_unit::MAX_SOURCES).min(sources.len());
        match enqueue_group(db, domain, &sources[consumed..end], None).await {
            Ok((receipt, seen)) => {
                queued += usize::from(receipt.is_some());
                consumed += seen;
            }
            Err(FoundationError::Database(e)) => return Err(e.into()),
            Err(FoundationError::AdmissionDenied(reasons))
                if reasons.iter().any(|r| r == "topic_automatic_queue_full") =>
            {
                break;
            }
            Err(_) => consumed = end,
        }
    }
    let cursor = positions.by_domain.entry(domain).or_default();
    let mut examined = vec![false; rows.len()];
    for &index in &order[..consumed] {
        examined[index] = true;
    }
    // The SQL page selects the balance between lanes. Advance each lane only
    // through its examined prefix, so grouping cannot skip an earlier source.
    for (recent, position) in [(true, &mut cursor.recent), (false, &mut cursor.historical)] {
        for (index, row) in rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.get::<bool, _>("recent") == recent)
        {
            if !examined[index] {
                break;
            }
            *position = Some(row.get("request_ref"));
        }
    }
    Ok(queued)
}

fn group_by_work(works: &[Uuid], free_slots: usize) -> Vec<usize> {
    if free_slots <= 1 {
        return (0..works.len()).collect();
    }
    // Select the lane-balanced prefix before optimizing its packing. When
    // only one item fits, preserve lane rank even if the token cap shrinks it.
    let prefix = works.len().min(free_slots * assignment_unit::MAX_SOURCES);
    let mut by_work = BTreeMap::<Uuid, Vec<usize>>::new();
    for (index, work) in works.iter().take(prefix).enumerate() {
        by_work.entry(*work).or_default().push(index);
    }
    let mut groups: Vec<_> = by_work.into_values().collect();
    groups.sort_by_key(|group| group[0]);
    let mut full = Vec::with_capacity(works.len());
    let mut remainder = Vec::new();
    for group in groups {
        let mut chunks = group.chunks_exact(assignment_unit::MAX_SOURCES);
        full.extend(chunks.by_ref().flatten().copied());
        remainder.extend_from_slice(chunks.remainder());
    }
    // Keep a full work together before filling groups from smaller remainders.
    full.extend(remainder);
    full.extend(prefix..works.len());
    full
}

#[cfg(test)]
#[test]
fn grouping_preserves_source_order_within_each_work() {
    let first = Uuid::from_u128(2);
    let second = Uuid::from_u128(1);
    let third = Uuid::from_u128(3);
    assert_eq!(
        group_by_work(&[first, second, first, third, second, first], 8),
        [0, 2, 5, 1, 4, 3],
    );
}

#[cfg(test)]
#[test]
fn one_free_slot_preserves_the_lane_prefix_across_works() {
    let recent = Uuid::from_u128(1);
    let old = Uuid::from_u128(2);
    let mut works = vec![recent, old, recent];
    works.extend([old; 6]);
    assert_eq!(group_by_work(&works, 1), (0..9).collect::<Vec<_>>());
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Retry {
    pub command_ref: Uuid,
    pub domain_ref: Uuid,
    pub window_ref: Uuid,
}

pub async fn retry(db: &Database, request: &Retry) -> Result<Receipt, FoundationError> {
    let source: Option<String> = sqlx::query_scalar(
        "SELECT w.input_refs->>'semanticRequestRef' FROM linggan_topic_research_window w
         JOIN linggan_topic_research_run r USING(run_ref)
         WHERE w.window_ref=$1 AND r.domain_ref=$2 AND w.input_refs->>'inputContract'=$3",
    )
    .bind(request.window_ref)
    .bind(request.domain_ref)
    .bind(semantic::CONTRACT)
    .fetch_optional(db.pool())
    .await?
    .flatten();
    let source = source
        .and_then(|s| s.parse().ok())
        .ok_or(FoundationError::NotFound)?;
    enqueue_group(db, request.domain_ref, &[source], Some(request))
        .await?
        .0
        .ok_or(FoundationError::Invalid)
}

// The existing single-source seam remains available to tests and explicit scope checks.
#[cfg(test)]
pub(crate) async fn enqueue(
    db: &Database,
    domain: Uuid,
    source: Uuid,
) -> Result<Option<Receipt>, FoundationError> {
    Ok(enqueue_group(db, domain, &[source], None).await?.0)
}

async fn enqueue_group(
    db: &Database,
    domain: Uuid,
    candidates: &[Uuid],
    retry: Option<&Retry>,
) -> Result<(Option<Receipt>, usize), FoundationError> {
    let mut tx = db.pool().begin().await?;
    let mut ordered_locks = candidates.to_vec();
    ordered_locks.sort_unstable();
    for source in ordered_locks {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("topic-comment:{domain}:{source}"))
            .execute(&mut *tx)
            .await?;
    }
    let mut manual = None;
    if let Some(retry) = retry {
        let mut command = Command::begin_in(tx, retry.command_ref, "topic_comment_assignment",
            &json!({"domainRef":domain,"semanticRequestRef":candidates[0],"retryWindowRef":retry.window_ref})
        ).await?;
        if let Some(receipt) = command.replay()? {
            return Ok((Some(receipt), 1));
        }
        let allowed: bool = sqlx::query_scalar(include_str!("comment_retry_eligible.sql"))
            .bind(retry.window_ref)
            .bind(domain)
            .bind(candidates[0].to_string())
            .fetch_one(&mut *command.tx)
            .await?;
        if !allowed {
            return Err(FoundationError::AdmissionDenied(vec![
                "topic_comment_retry_not_available".into(),
            ]));
        }
        let Command {
            tx: transaction, ..
        } = command;
        tx = transaction;
        manual = Some(retry.command_ref);
    }
    let config = units::active_config_in(&mut tx).await?;
    if retry.is_none() {
        units::check_domain_capacity(&mut tx, domain).await?;
    }
    let catalog = crate::topic_map_core::catalog_in(&mut tx, domain)
        .await
        .map_err(|e| match e {
            crate::model_settings::ModelError::Database(e) => FoundationError::Database(e),
            _ => FoundationError::Invalid,
        })?;
    let versions = semantic::catalog_versions(&catalog);
    let (system, instruction) = units::prompt_in(&mut tx, config).await?;
    let (mut sources, mut identities, consumed) = prepare_sources(
        &mut tx,
        domain,
        candidates,
        retry,
        &catalog,
        &versions,
        (&system, &instruction),
    )
    .await?;
    if sources.is_empty() {
        return Ok((None, consumed));
    }
    // Seal command identity without depending on scan order. Keep sources
    // from the same work adjacent inside the selected lane-balanced group.
    identities.sort_unstable();
    sources.sort_by_key(|(_, window)| window.work);
    let identity = json!({"contract":assignment_unit::CONTRACT,"domainRef":domain,
        "sources":identities,"catalogVersions":versions,"method":crate::topic_map_research_analysis::METHOD_VERSION});
    let key = linggan_evidence::creator_discovery::hash(&identity.to_string());
    let command_ref =
        manual.unwrap_or(Uuid::parse_str(&key[..32]).map_err(|_| FoundationError::Invalid)?);
    let payload = if let Some(r) = retry {
        json!({"domainRef":domain,"semanticRequestRef":candidates[0],"retryWindowRef":r.window_ref})
    } else {
        identity
    };
    let command = Command::begin_in(tx, command_ref, "topic_comment_assignment", &payload).await?;
    if let Some(receipt) = command.replay()? {
        return Ok((retry.map(|_| receipt), consumed));
    }
    let kind = if retry.is_some() {
        BatchKind::Interactive
    } else {
        BatchKind::Automatic
    };
    let receipt = units::insert(
        command,
        command_ref,
        domain,
        config,
        kind,
        "comment",
        &versions,
        sources,
    )
    .await?;
    Ok((Some(receipt), consumed))
}

type PreparedSources = (Vec<(Uuid, units::Window)>, Vec<(Uuid, Option<Uuid>)>, usize);
async fn prepare_sources(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    candidates: &[Uuid],
    retry: Option<&Retry>,
    catalog: &Value,
    versions: &Value,
    prompt: (&str, &str),
) -> Result<PreparedSources, FoundationError> {
    let (system, instruction) = prompt;
    let mut sources = Vec::new();
    let mut identities = Vec::new();
    let mut consumed = 0;
    for source in candidates.iter().copied() {
        let recovery = if retry.is_none() {
            match previous(tx, domain, source, catalog, versions).await? {
                Prior::Skip => {
                    consumed += 1;
                    continue;
                }
                Prior::Queue(window) => window,
            }
        } else {
            retry.map(|request| request.window_ref)
        };
        let conflict: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM linggan_topic_research_window w
              JOIN linggan_topic_research_run r USING(run_ref)
              JOIN linggan_topic_research_window_outcome c USING(window_ref)
              WHERE r.domain_ref=$1 AND w.input_refs->>'semanticRequestRef'=$2
               AND (c.state IN('pending','running') OR c.failure_code='ai_dispatch_unknown'))",
        )
        .bind(domain)
        .bind(source.to_string())
        .fetch_one(&mut **tx)
        .await?;
        if conflict {
            if retry.is_some() {
                return Err(FoundationError::AdmissionDenied(vec![
                    "ai_prior_dispatch_unresolved".into(),
                ]));
            }
            consumed += 1;
            continue;
        }
        let input = match semantic::load_in(tx, source).await {
            Ok(input) => input,
            Err(FoundationError::AdmissionDenied(_)) if retry.is_none() => {
                consumed += 1;
                continue;
            }
            Err(error) => return Err(error),
        };
        if input.domain["domainRef"] != json!(domain) || input.fragments.is_empty() {
            return Err(FoundationError::Invalid);
        }
        let window = Uuid::new_v4();
        let packet = assignment_unit::source_packet(tx, window, &input, catalog).await?;
        let cutoff = input.coverage["asOf"]
            .as_str()
            .ok_or(FoundationError::Invalid)?
            .to_owned();
        let manifest = json!({"executionMode":"single_pass","inputContract":semantic::CONTRACT,
            "semanticRequestRef":source,"inputHash":input.hash,"catalogVersions":versions,
            "methodVersion":crate::topic_map_research_analysis::METHOD_VERSION});
        sources.push((
            window,
            units::Window {
                work: input.work.work_ref,
                cutoff,
                hash: input.hash,
                manifest,
                packet,
            },
        ));
        if units::fit_count(&sources, system, instruction)? < sources.len() {
            sources.pop();
            if sources.is_empty() {
                if retry.is_some() {
                    return Err(FoundationError::AdmissionDenied(vec![
                        "ai_input_limit_before_dispatch".into(),
                    ]));
                }
                consumed += 1;
                continue;
            }
            break;
        }
        identities.push((source, recovery));
        consumed += 1;
    }
    Ok((sources, identities, consumed))
}

enum Prior {
    Queue(Option<Uuid>),
    Skip,
}

async fn previous(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    source: Uuid,
    catalog: &Value,
    versions: &Value,
) -> Result<Prior, FoundationError> {
    let row = sqlx::query(concat!(
        "WITH reentry AS (",
        include_str!("assignment_reentry.sql"),
        ")
        SELECT w.window_ref,w.input_refs,result.core_json,dispatch.context,reentry.reason,
               outcome.failure_code AS prior_failure
        FROM linggan_topic_research_window w JOIN linggan_topic_research_run r USING(run_ref)
        LEFT JOIN linggan_topic_research_result result USING(window_ref)
        LEFT JOIN linggan_topic_research_window_outcome outcome USING(window_ref)
        LEFT JOIN linggan_topic_research_dispatch dispatch ON dispatch.item_ref=outcome.item_ref
        LEFT JOIN reentry ON reentry.item_ref=outcome.item_ref AND outcome.stage_number=0
        WHERE r.domain_ref=$1 AND w.input_refs->>'semanticRequestRef'=$2
        ORDER BY r.created_at DESC,r.run_ref DESC LIMIT 1",
    ))
    .bind(domain)
    .bind(source.to_string())
    .fetch_optional(&mut **tx)
    .await?;
    let Some(row) = row else {
        return Ok(Prior::Queue(None));
    };
    let core: Option<Value> = row.get("core_json");
    let manifest: Value = row.get("input_refs");
    let context: Option<Value> = row.get("context");
    let frozen = context
        .as_ref()
        .map(|context| semantic::catalog_versions(&context["candidates"]))
        .unwrap_or_else(|| manifest["catalogVersions"].clone());
    let recovery: Option<String> = row.get("reason");
    let failure: Option<String> = row.get("prior_failure");
    if core.is_none() && recovery.is_some() {
        return Ok(Prior::Queue(Some(row.get("window_ref"))));
    }
    if core.is_none()
        && matches!(
            failure.as_deref(),
            Some("task_retired" | "ai_dispatch_unknown" | "topic_catalog_changed")
        )
    {
        return Ok(Prior::Skip);
    }
    let current = core
        .as_ref()
        .and_then(|json| json["units"].as_array())
        .is_some_and(|entries| {
            entries
                .iter()
                .all(|entry| semantic::assignment_current(entry, &frozen, catalog))
        });
    if (current || (core.is_none() && frozen == *versions))
        && manifest["methodVersion"] == crate::topic_map_research_analysis::METHOD_VERSION
    {
        return Ok(Prior::Skip);
    }
    Ok(Prior::Queue(None))
}
