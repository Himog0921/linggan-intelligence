use crate::ai_foundation::comment_understanding::{TargetFrame, TargetOutcome, accept_frozen_unit};
use serde_json::Value;
use uuid::Uuid;

use super::{
    reader_assets::{DiscoveryTarget, accept_discovery},
    store::TargetResult,
};

pub(super) fn comment(
    output: &Value,
    frames: &[TargetFrame],
    sources: &[Uuid],
    sent: &[&str],
) -> Result<Vec<TargetResult>, &'static str> {
    let accepted = accept_frozen_unit(&output.to_string(), frames, sent)
        .map_err(|failure| failure.failure_code())?;
    Ok(accepted
        .targets
        .into_iter()
        .zip(sources)
        .map(|(outcome, source)| match outcome {
            TargetOutcome::Rejected { code, .. } => TargetResult::failed(code),
            TargetOutcome::Accepted(accepted) => {
                TargetResult::from_comment(accepted.result_json(*source, &|_| None))
            }
        })
        .collect())
}

pub(super) fn discovery(
    output: &Value,
    targets: &[DiscoveryTarget<'_>],
) -> Result<Vec<TargetResult>, &'static str> {
    let mut accepted = accept_discovery(output, targets)?;
    Ok(targets
        .iter()
        .map(|target| {
            if let Some(result) = accepted.accepted.remove(target.key) {
                TargetResult {
                    state: "accepted",
                    reason: None,
                    result: Some(result),
                }
            } else {
                TargetResult::failed(
                    accepted
                        .rejected
                        .get(target.key)
                        .copied()
                        .unwrap_or("target_missing"),
                )
            }
        })
        .collect())
}
