//! In-process simulated responses for the isolated database proof. This
//! driver has no model configuration, AI invocation, or outbound transport.
use crate::ai_foundation::comment_understanding::{TargetFrame, TargetOutcome, accept_frozen_unit};
use linggan_storage_postgres::Database;
use uuid::Uuid;

use super::super::reader_assets::accept_discovery;
use super::{
    current::observe_in,
    packet::{Request, Stage, Unit, discovery_targets},
    plan_in, reader_assets, register_in,
    store::{self, TargetResult},
};

pub(in crate::insights::research) enum Reply {
    Output(String),
    Truncated,
    DispatchUnknown,
}

pub(in crate::insights::research) async fn tick_with_transport(
    db: &Database,
    domain: Option<Uuid>,
    mut transport: impl FnMut(&Request) -> Reply,
) -> sqlx::Result<usize> {
    let mut finished = 0;
    for stage in [Stage::Comment, Stage::Discovery] {
        let mut tx = db.pool().begin().await?;
        let units = plan_in(
            &mut tx,
            super::Scope {
                domain,
                profiles: None,
            },
            stage,
            "synthetic",
        )
        .await?;
        let mut running = Vec::new();
        for unit in units {
            let id = register_in(&mut tx, &unit, "synthetic").await?;
            if unit.fits {
                running.push((id, unit));
            } else {
                store::finish_unit_in(&mut tx, id, Some("input_over_limit")).await?;
            }
        }
        tx.commit().await?;
        for (id, unit) in running {
            let reply = transport(&unit.request);
            let (results, reason) = check(&unit, reply);
            let mut tx = db.pool().begin().await?;
            let mut accepted_needs = Vec::new();
            for (target, mut result) in unit.targets.iter().zip(results) {
                let need = &target.need;
                if result.result.is_some() {
                    let current = store::select_in(
                        &mut tx,
                        super::Scope {
                            domain,
                            profiles: None,
                        },
                        stage.key(),
                        "synthetic",
                        Some(need.id),
                        None,
                        1,
                    )
                    .await?
                    .pop();
                    let unchanged = match current {
                        Some(current) if current.source == need.source => {
                            observe_in(&mut tx, &current).await?.is_some()
                        }
                        _ => false,
                    };
                    if !unchanged {
                        result = TargetResult::withheld("basis_changed");
                    }
                }
                store::finish_target_in(&mut tx, id, need.id, &result, None).await?;
                if result.result.is_some() {
                    accepted_needs.push(need.id);
                }
            }
            store::finish_unit_in(&mut tx, id, reason).await?;
            for need in accepted_needs {
                reader_assets::publish_in(&mut tx, need).await?;
                finished += 1;
            }
            tx.commit().await?;
        }
    }
    Ok(finished)
}

fn check(unit: &Unit, reply: Reply) -> (Vec<TargetResult>, Option<&'static str>) {
    let fail = |reason| {
        (
            unit.targets
                .iter()
                .map(|_| TargetResult::failed(reason))
                .collect(),
            Some(reason),
        )
    };
    match reply {
        Reply::Truncated => fail("output_truncated"),
        Reply::DispatchUnknown => {
            let reason = "dispatch_unknown";
            (
                unit.targets
                    .iter()
                    .map(|_| TargetResult {
                        state: reason,
                        reason: Some(reason),
                        result: None,
                    })
                    .collect(),
                Some(reason),
            )
        }
        Reply::Output(output) => match unit.request.stage {
            Stage::Comment => match check_comment(unit, &output) {
                Ok(targets) => (targets, None),
                Err(reason) => fail(reason),
            },
            Stage::Discovery => match check_discovery(unit, &output) {
                Ok(targets) => (targets, None),
                Err(reason) => fail(reason),
            },
        },
    }
}

fn check_comment(unit: &Unit, output: &str) -> Result<Vec<TargetResult>, &'static str> {
    let frames: Vec<_> = unit
        .targets
        .iter()
        .zip(&unit.keys)
        .map(|(target, alias)| TargetFrame {
            alias: alias.clone(),
            raw_text: target.observation.raw.clone(),
            cleaned: target.observation.cleaned.clone(),
        })
        .collect();
    let mut sent: Vec<_> = frames
        .iter()
        .flat_map(|frame| [frame.raw_text.as_str(), frame.cleaned.text.as_str()])
        .collect();
    sent.extend(unit.targets.iter().filter_map(|target| {
        let observation = &target.observation;
        if observation.cleaned.state == "context" {
            observation
                .parent
                .as_ref()
                .map(|parent| parent.text.as_str())
        } else {
            None
        }
    }));
    let accepted =
        accept_frozen_unit(output, &frames, &sent).map_err(|failure| failure.failure_code())?;
    Ok(unit
        .targets
        .iter()
        .zip(accepted.targets)
        .map(|(target, outcome)| match outcome {
            TargetOutcome::Rejected { code, .. } => TargetResult::failed(code),
            TargetOutcome::Accepted(accepted) => {
                let result = accepted.result_json(target.need.source, &|_| None);
                TargetResult::from_comment(result)
            }
        })
        .collect())
}

fn check_discovery(unit: &Unit, output: &str) -> Result<Vec<TargetResult>, &'static str> {
    let targets = discovery_targets(&unit.targets, &unit.keys);
    let output = serde_json::from_str(output).map_err(|_| "discovery_output_invalid")?;
    let mut accepted = accept_discovery(&output, &targets)?;
    Ok(unit
        .keys
        .iter()
        .map(|key| {
            if let Some(result) = accepted.accepted.remove(key) {
                TargetResult {
                    state: "accepted",
                    reason: None,
                    result: Some(result),
                }
            } else {
                TargetResult::failed(
                    accepted
                        .rejected
                        .get(key)
                        .copied()
                        .unwrap_or("target_missing"),
                )
            }
        })
        .collect())
}
