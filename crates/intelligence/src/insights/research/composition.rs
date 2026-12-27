//! One shared task with independent member choices and live fragment-level proof.
mod plans;
mod store;
#[cfg(test)]
mod tests;

pub use plans::Pin;
pub(super) use plans::{
    PLAN_SCHEMA, preserve_unverified_relations, retain_plan_shape, validate_plan, verify_cross_work,
};
pub use store::{Request, Save, get, put, request};

pub(super) use store::writing_fragments;
