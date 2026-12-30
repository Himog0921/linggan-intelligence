//! Evidence-backed research on existing discovery profiles. Only the AI executor talks to the model.
pub mod accounting;
pub mod channel_b;
pub mod composition;
pub(crate) mod dispatch;
mod expression;
pub mod materials;
mod preview_sources;
pub mod read;
mod read_graph;
mod read_progress;
mod read_projection;
pub(super) mod reader_assets;
pub mod review;
pub mod schedule;
mod scope;
mod source;
mod supply;
pub use supply::direct as direct_research;
pub mod topics;
mod work_lane;
pub mod write;
pub mod writing_plans;

/// Run a bounded patrol pass. A reader can supply a task even when the
/// original has no eligible work research. Each lane validates its own scope.
pub async fn maintain(
    db: &linggan_storage_postgres::Database,
    domain: Option<uuid::Uuid>,
) -> sqlx::Result<()> {
    schedule::tick(db, domain).await?;
    let readers = channel_b::tick(db, domain).await;
    let works = work_lane::tick(db, domain).await;
    readers?;
    channel_b::dispatch_tick(db, domain).await?;
    works?;
    Ok(())
}
