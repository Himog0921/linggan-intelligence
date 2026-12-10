use super::{AgeCursor, FoundationError};
use crate::{
    ai_foundation::{selected_collection_scope, topic_research},
    topic_map_research_analysis::{AUTHOR_ASSIGNMENT_METHOD, METHOD_VERSION},
};
use linggan_storage_postgres::Database;
use sqlx::Row;
use std::collections::BTreeMap;
use serde_json::json;
use uuid::Uuid;

/// A scan position only, not a second task ledger. Restarting safely rescans existing command IDs.
#[derive(Default)]
pub struct CursorState {
    collection_run_ref: Option<Uuid>,
    cores: BTreeMap<Uuid, AgeCursor>,
    definitions: Option<(Uuid, Uuid)>,
    comments: super::comments::Cursor,
    research_points: Option<(Uuid, Uuid)>,
    retries: Option<Uuid>,
    retry_first: bool,
}
pub type Cursor = Option<CursorState>;
/// Queue a bounded page of existing Core versions; no model or collection call happens here.
pub async fn tick(db: &Database, cursor: &mut Cursor) -> Result<usize, FoundationError> {
    let Some(selected) = selected_collection_scope::filter(db).await? else {
        *cursor = None;
        return Ok(0);
    };
    let position = cursor.get_or_insert_with(CursorState::default);
    if position.collection_run_ref != selected.collection_run_ref {
        *position = CursorState {
            collection_run_ref: selected.collection_run_ref,
            ..CursorState::default()
        };
    }
    let repaired = if selected.collection_run_ref.is_none() {
        super::definition_repair::tick(db, &mut position.definitions).await?
            + super::comments::tick(db, &mut position.comments).await?
    } else {
        0
    };
    // When a single slot opens, alternate the first producer that sees it.
    // A full queue leaves the preference intact until something can be admitted.
    let mut retried = 0;
    if position.retry_first {
        retried = retry_eligible_windows(db, &mut position.retries, &selected).await?;
    }
    let new = queue_new_cores(db, position, &selected).await?;
    if !position.retry_first {
        retried = retry_eligible_windows(db, &mut position.retries, &selected).await?;
    }
    if retried + new > 0 {
        position.retry_first = !position.retry_first;
    }
    let points = super::research_points::tick(db, &selected, &mut position.research_points).await?;
    Ok(repaired + retried + new + points)
}

async fn queue_new_cores(
    db: &Database,
    position: &mut CursorState,
    selected: &selected_collection_scope::Filter,
) -> Result<usize, FoundationError> {
    let rows = sqlx::query(include_str!("candidates.sql"))
        .bind(serde_json::json!(&position.cores))
        .bind(AUTHOR_ASSIGNMENT_METHOD)
        .bind(selected.domain)
        .bind(selected.works.as_deref())
        .bind(selected.collection_run_ref)
        .bind(METHOD_VERSION)
        .fetch_all(db.pool())
        .await?;
    let mut domains: BTreeMap<Uuid, Vec<(Uuid, Uuid, bool)>> = BTreeMap::new();
    for row in rows {
        domains.entry(row.get("domain_ref")).or_default().push((
            row.get("work_ref"), row.get("request_ref"), row.get("recent"),
        ));
    }
    let mut queued = 0;
    for (domain, sources) in domains {
        let expected: Vec<_> = sources.iter().map(|(work, core, _)| (*work, *core)).collect();
        let mut identity = expected.clone();
        identity.sort_unstable();
        let command_key = json!([domain, AUTHOR_ASSIGNMENT_METHOD, selected.collection_run_ref, identity]);
        let hash = linggan_evidence::creator_discovery::hash(&command_key.to_string());
        let command_ref = Uuid::parse_str(&hash[..32]).map_err(|_| FoundationError::Invalid)?;
        let request = topic_research::Start {
            command_ref,
            domain_ref: domain,
            work_refs: expected.iter().map(|(work, _)| *work).collect(),
        };
        match topic_research::start_author_group(db, &request, &expected).await {
            Ok(receipt) => queued += receipt.stage_count,
            Err(FoundationError::AdmissionDenied(reasons))
                if reasons.iter().any(|reason| reason == "topic_automatic_queue_full") =>
            {
                continue;
            }
            Err(FoundationError::Database(error)) => return Err(error.into()),
            Err(_) => {}
        }
        let cursor = position.cores.entry(domain).or_default();
        for (_, core, recent) in sources {
            if recent {
                cursor.recent = Some(core);
            } else {
                cursor.historical = Some(core);
            }
        }
    }
    Ok(queued)
}

async fn retry_eligible_windows(
    db: &Database,
    position: &mut Option<Uuid>,
    selected: &selected_collection_scope::Filter,
) -> Result<usize, FoundationError> {
    let repairs = sqlx::query(super::RETRY_CANDIDATES)
        .bind(Option::<Uuid>::None)
        .bind(AUTHOR_ASSIGNMENT_METHOD)
        .bind(*position)
        .bind(selected.collection_run_ref)
        .bind(selected.domain)
        .bind(selected.works.as_deref())
        .fetch_all(db.pool())
        .await?;
    if repairs.is_empty() {
        *position = None;
    }
    let mut queued = 0;
    for row in repairs {
        let window = row.get("window_ref");
        let request = topic_research::Start {
            command_ref: row.get("command_ref"),
            domain_ref: row.get("domain_ref"),
            work_refs: vec![row.get("work_ref")],
        };
        match topic_research::retry_automatic(db, &request, row.get("core_ref"), window).await {
            Ok(_) => queued += 1,
            Err(FoundationError::AdmissionDenied(reasons))
                if reasons
                    .iter()
                    .any(|reason| reason == "topic_automatic_queue_full") =>
            {
                continue;
            }
            Err(FoundationError::Database(error)) => return Err(error.into()),
            Err(_) => {}
        }
        *position = Some(window);
    }
    Ok(queued)
}
