//! Comment Understanding V2: one model call reads the comments of one work and places their
//! problem and need signals in the domain's problem catalog.
//!
//! The model proposes meaning only. Which evidence is accepted, which catalog entries exist, who
//! counts as a distinct author and whether a Problem is formal are decided by this crate.
mod accept;
pub mod automation;
pub mod catalog;
mod consolidation;
pub(crate) mod consolidation_queue;
mod context;
mod contract;
#[cfg(test)]
mod execution_tests;
#[cfg(test)]
pub(crate) use execution_tests::support as comment_fixture;
mod plan;
pub mod publish;
pub(super) mod read;
pub mod recall;
pub(crate) mod redirect;
mod run;
mod start;
mod target;
pub mod unit;
pub mod vector;

#[cfg(test)]
pub(crate) use accept::accept_frozen_unit;
pub use accept::{
    AcceptedSignal, AcceptedTarget, AcceptedUnit, Assignment, NewProblem, Outcome, TargetFrame,
    TargetOutcome, UnitRejection, accept_unit,
};
pub(crate) use consolidation::{
    CONSOLIDATION_CONTRACT, CONSOLIDATION_WIRE, JUDGMENT_INSTRUCTION, assess_consolidation,
    consolidation_schema,
};
pub use context::work_context;
pub use contract::{
    CONTRACT, CatalogEntry, MAX_SIGNALS_PER_TARGET, RESULT_CONTRACT, TargetInput, catalog_alias,
    payload, response_schema, target_alias,
};
pub use plan::{
    OUTPUT_TOKENS_PER_TARGET, PlannedTarget, PlannedUnit, UNIT_MAX_OUTPUT_ESTIMATE,
    UNIT_MAX_TARGETS, WorkGroup, capacity, plan_hash, split,
};
pub use read::{read_latest, read_problem, read_problems};
pub use run::{Cancel, cancel, read_run, read_runs};
pub use start::{MAX_SELECTIONS, Receipt, Selection, Start, preview, start};
pub(crate) use target::qualify_saved_source_in;
pub use target::{
    CurrentSource, ParentContext, Target, current_source_in, read_in as read_target_in,
};
pub(super) use target::{SOURCE_SQL, eligible_text, work_title_at};

pub use consolidation_queue::{StartConsolidation, start_consolidation};
pub use redirect::{ApproveConsolidation, RevokeRedirect, approve_consolidation, revoke_redirect};
