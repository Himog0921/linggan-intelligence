use super::FoundationError;
use crate::ai_foundation::{selected_collection_scope, topic_work_research_points as owner};
use linggan_storage_postgres::Database;
use sqlx::Row;
use uuid::Uuid;

pub(super) async fn tick(
    db: &Database,
    scope: &selected_collection_scope::Filter,
    cursor: &mut Option<(Uuid, Uuid)>,
) -> Result<usize, FoundationError> {
    let rows = sqlx::query(include_str!("research_points_candidates.sql"))
        .bind(scope.domain)
        .bind(scope.works.as_deref())
        .bind(owner::METHOD)
        .bind(owner::QUEUE_LIMIT)
        .bind(cursor.map(|(domain, _)| domain))
        .bind(cursor.map(|(_, core)| core))
        .fetch_all(db.pool())
        .await?;
    let mut queued = 0;
    for row in rows {
        let source = owner::Source {
            domain_ref: row.get("domain_ref"),
            work_ref: row.get("work_ref"),
            core_request_ref: row.get("core_request_ref"),
            core_revision_ref: row.get("core_revision_ref"),
        };
        match owner::enqueue(db, row.get("command_ref"), &source).await {
            Ok(true) => queued += 1,
            Ok(false) | Err(FoundationError::AdmissionDenied(_)) => {}
            Err(error) => return Err(error),
        }
        *cursor = Some((source.domain_ref, source.core_request_ref));
    }
    Ok(queued)
}
