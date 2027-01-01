// The synthetic ledger export used by the title-label proof is a large JSON literal.
#![cfg_attr(test, recursion_limit = "256")]
//! Domain intelligence interfaces. Topic workspaces are explicit, versioned human research
//! decisions over Work Resource identities; they never manufacture Evidence or source facts.

#[cfg(test)]
extern crate self as linggan_intelligence;

pub mod ai_foundation;
pub mod automation_readiness;
pub mod research_text;

pub const INTELLIGENCE_IMPLEMENTED: bool = true;

pub mod ops_content_lens;
pub mod ops_ledger;
pub mod ops_team;

pub mod content_workbench;
pub mod content_workbench_sources;
pub mod creation_assets;

pub mod model_secrets;
pub mod model_settings;
pub mod pi_adapter;
mod pi_offline;
mod pi_request;
mod pi_skills;

pub mod model_invocation;

pub mod model_worker_drain;

pub(crate) mod comment_cleaning;
pub mod comment_study_catalog;
pub mod comment_study_semantic;
pub mod comment_study_source;

pub mod ocr_recognition_schema;

pub mod content_understanding;

mod statistics;
pub mod insights;
