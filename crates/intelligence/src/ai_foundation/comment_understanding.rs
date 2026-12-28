//! Comment Understanding V2: one model call reads the comments of one work and places their
//! problem and need signals in the domain's problem catalog.
//!
//! The model proposes meaning only. Which evidence is accepted, which catalog entries exist, who
//! counts as a distinct author and whether a Problem is formal are decided by this crate.
mod accept;
pub mod automation;
mod context;
mod contract;
#[cfg(test)]
#[path = "../topic_map_research/tests/saved_source_fixture.rs"]
pub(crate) mod comment_fixture;
mod plan;
pub(super) mod read;
mod run;
mod target;
pub mod unit;

pub(crate) use accept::accept_frozen_unit;
pub use accept::{
    AcceptedSignal, AcceptedTarget, AcceptedUnit, Assignment, NewProblem, Outcome, TargetFrame,
    TargetOutcome, UnitRejection, accept_unit,
};
pub use context::work_context;
pub use contract::{
    CONTRACT, CatalogEntry, MAX_SIGNALS_PER_TARGET, RESULT_CONTRACT, TargetInput, catalog_alias,
    payload, response_schema, target_alias,
};
pub use plan::{UNIT_MAX_TARGETS, capacity};
pub use read::{read_latest, read_problem, read_problems};
pub use run::{read_run, read_runs};
pub(crate) use target::qualify_saved_source_in;
pub use target::{
    CurrentSource, ParentContext, Target, current_source_in, read_in as read_target_in,
};
pub(super) use target::{SOURCE_SQL, eligible_text, work_title_at};

pub(super) const CONSOLIDATION_CONTRACT: &str = "comment-problem-consolidation-review.v1";

async fn read_only_tx(
    db: &linggan_storage_postgres::Database,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, super::store::FoundationError> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
