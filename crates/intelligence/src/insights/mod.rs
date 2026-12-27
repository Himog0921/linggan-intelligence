//! Daily discovery. Evaluation and intent do not run a model or dispatch a capture.
mod admin;
pub mod discovery;
mod evaluate;
pub mod plans;
mod projection;
pub mod research;
pub mod rules;
pub mod work_summary;
pub use projection::advance;
#[cfg(test)]
mod tests;
