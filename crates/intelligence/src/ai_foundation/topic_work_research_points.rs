//! Read previously accepted research points and their exact references.
mod read;
pub(crate) use read::{ResearchPoints, read_current_in, read_reference_in};
pub(crate) const METHOD: &str = "topic-map.work-research-points.v1";
