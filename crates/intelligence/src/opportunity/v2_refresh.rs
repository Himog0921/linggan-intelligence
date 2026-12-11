//! The demand-only v2 snapshot. The worker runs it after the mention projection commits.

use crate::{comment_cleaning::CLEANER_VERSION, comment_study_catalog};
use linggan_storage_postgres::Database;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

pub(super) const RECENT_WINDOW_DAYS: i32 = 30;
pub(super) const VOICES_PER_CARD: i64 = 3;

#[cfg(test)]
pub(super) mod tests;

/// Outcome of one atomic refresh; unchanged facts retain their original generation.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SnapshotRefresh {
    pub changed: bool,
    pub cards: i64,
}

/// A failed or deferred refresh preserves the previous generation.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SnapshotRefreshError {
    #[error("opportunity v2 snapshot waits for current mention projection")]
    ProjectionPending,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// Refresh the domain using PostgreSQL's clock after acquiring the writer lock.
///
/// # Errors
///
/// A database error or a pending mention projection leaves the previous generation intact.
pub(crate) async fn refresh_v2_snapshot(
    database: &Database,
    domain: Uuid,
) -> Result<SnapshotRefresh, SnapshotRefreshError> {
    refresh_at(database, domain, None).await
}

pub(crate) async fn mark_v2_projection_pending(
    database: &Database,
    domain: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_snapshot_validation(domain_ref, projection_pending, pending_since)
         VALUES($1, true, clock_timestamp())
         ON CONFLICT(domain_ref) DO UPDATE
           SET projection_pending = true,
               pending_since = COALESCE(linggan_opportunity_v2_snapshot_validation.pending_since, clock_timestamp())",
    )
    .bind(domain)
    .execute(database.pool())
    .await?;
    Ok(())
}

pub(super) async fn refresh_at(
    database: &Database,
    domain: Uuid,
    as_of: Option<&str>,
) -> Result<SnapshotRefresh, SnapshotRefreshError> {
    let mut tx = database.pool().begin().await?;
    // Serialize refresh writers and keep ordinary snapshot readers unblocked.
    sqlx::query("LOCK TABLE linggan_opportunity_v2_snapshot IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    let as_of: String =
        sqlx::query_scalar("SELECT coalesce($1::timestamptz, clock_timestamp())::text")
            .bind(as_of)
            .fetch_one(&mut *tx)
            .await?;
    let query = format!(
        "{}, {}, {}",
        comment_study_catalog::opportunity_facts_sql(),
        comment_study_catalog::like_heads_sql(),
        include_str!("v2_refresh.sql"),
    );
    let (ready, changed, cards): (bool, bool, i64) = sqlx::query_as(AssertSqlSafe(query))
        .bind(domain)
        .bind(as_of)
        .bind(CLEANER_VERSION)
        .bind(None::<Uuid>)
        .bind(None::<String>)
        .bind(RECENT_WINDOW_DAYS)
        .bind(VOICES_PER_CARD)
        .fetch_one(&mut *tx)
        .await?;
    if !ready {
        return Err(SnapshotRefreshError::ProjectionPending);
    }
    tx.commit().await?;
    Ok(SnapshotRefresh { changed, cards })
}
