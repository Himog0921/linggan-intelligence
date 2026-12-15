//! D-076 / Q-53 evaluation over the rolling windows supplied by C1.
use serde::{Deserialize, Serialize};

const MIN_PUBLISHED: u32 = 20;
const ZERO_HIT_MINIMUM: u32 = 15;
const GAP_PERCENTAGE_POINTS: i128 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(in crate::opportunity) enum AutoProtection {
    NotEvaluable { reason: NotEvaluable },
    NotTriggered,
    WaitingForSecondWeek,
    Triggered { rule: ProtectionRule },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::opportunity) enum NotEvaluable {
    NoPublishedData,
    BelowMinPublished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::opportunity) enum ProtectionRule {
    #[serde(rename = "gap_10pp_two_weeks")]
    GapTwoWeeks,
    #[serde(rename = "zero_hits_15")]
    ZeroHits15,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::opportunity) struct MaturePublications {
    pub(in crate::opportunity) hits: u32,
    pub(in crate::opportunity) published: u32,
}

/// C1 excludes withdrawn and unknown-read publications and applies the 7-day maturity gate.
#[derive(Clone, Copy, Debug)]
pub(in crate::opportunity) struct Window {
    pub(in crate::opportunity) opportunity: MaturePublications,
    pub(in crate::opportunity) other_sources: Option<MaturePublications>,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::opportunity) struct WeekEvaluation {
    pub(in crate::opportunity) lifetime_published: u32,
    pub(in crate::opportunity) window: Option<Window>,
}

fn gap(window: Window) -> Option<bool> {
    let own = window.opportunity;
    let other = window.other_sources?;
    if own.published == 0 || other.published == 0 {
        return None;
    }
    let (own_total, other_total) = (i128::from(own.published), i128::from(other.published));
    Some(
        100 * (i128::from(other.hits) * own_total - i128::from(own.hits) * other_total)
            >= GAP_PERCENTAGE_POINTS * own_total * other_total,
    )
}

/// previous is the immediately preceding weekly evaluation, where available.
pub(in crate::opportunity) fn evaluate(
    current: Option<WeekEvaluation>,
    previous: Option<WeekEvaluation>,
) -> AutoProtection {
    let Some(WeekEvaluation {
        lifetime_published: lifetime @ 1..,
        window: current,
    }) = current
    else {
        return AutoProtection::NotEvaluable {
            reason: NotEvaluable::NoPublishedData,
        };
    };
    if lifetime < MIN_PUBLISHED {
        return AutoProtection::NotEvaluable {
            reason: NotEvaluable::BelowMinPublished,
        };
    }
    let Some(window) = current.filter(|window| window.opportunity.published > 0) else {
        return AutoProtection::NotEvaluable {
            reason: NotEvaluable::NoPublishedData,
        };
    };
    if window.opportunity.published >= ZERO_HIT_MINIMUM && window.opportunity.hits == 0 {
        return AutoProtection::Triggered {
            rule: ProtectionRule::ZeroHits15,
        };
    }
    let previous_gap = previous.and_then(|previous| {
        if previous.lifetime_published < MIN_PUBLISHED {
            Some(false)
        } else {
            previous.window.and_then(gap)
        }
    });
    match (gap(window), previous_gap) {
        (Some(true), Some(true)) => AutoProtection::Triggered {
            rule: ProtectionRule::GapTwoWeeks,
        },
        (Some(false), _) | (Some(true), Some(false)) => AutoProtection::NotTriggered,
        (Some(true), None) => AutoProtection::WaitingForSecondWeek,
        _ => AutoProtection::NotEvaluable {
            reason: NotEvaluable::NoPublishedData,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn window(hits: u32, own: u32, other_hits: u32, other: u32) -> Window {
        Window {
            opportunity: MaturePublications {
                hits,
                published: own,
            },
            other_sources: Some(MaturePublications {
                hits: other_hits,
                published: other,
            }),
        }
    }

    fn evaluated(lifetime_published: u32, window: Window) -> Option<WeekEvaluation> {
        Some(WeekEvaluation {
            lifetime_published,
            window: Some(window),
        })
    }

    #[test]
    fn empty_is_not_evaluable_and_twenty_is_the_global_gate() {
        assert_eq!(
            evaluate(None, None),
            AutoProtection::NotEvaluable {
                reason: NotEvaluable::NoPublishedData
            }
        );
        assert_eq!(
            evaluate(evaluated(19, window(0, 15, 5, 15)), None),
            AutoProtection::NotEvaluable {
                reason: NotEvaluable::BelowMinPublished
            }
        );
        assert_eq!(
            evaluate(
                Some(WeekEvaluation {
                    lifetime_published: 20,
                    window: None
                }),
                None
            ),
            AutoProtection::NotEvaluable {
                reason: NotEvaluable::NoPublishedData
            }
        );
    }

    #[test]
    fn gap_requires_two_consecutive_weeks_and_includes_exact_ten_points() {
        let bad = window(1, 10, 2, 10);
        assert_eq!(
            evaluate(evaluated(20, bad), None),
            AutoProtection::WaitingForSecondWeek
        );
        assert_eq!(
            evaluate(evaluated(20, bad), evaluated(19, bad)),
            AutoProtection::NotTriggered
        );
        assert_eq!(
            evaluate(evaluated(20, bad), evaluated(20, bad)),
            AutoProtection::Triggered {
                rule: ProtectionRule::GapTwoWeeks
            }
        );
        assert_eq!(
            evaluate(evaluated(20, bad), evaluated(20, window(11, 100, 20, 100))),
            AutoProtection::NotTriggered
        );
    }

    #[test]
    fn zero_hits_uses_only_the_mature_window_and_takes_priority() {
        let bad = window(0, 15, 5, 15);
        assert_eq!(
            serde_json::to_value(evaluate(evaluated(20, bad), evaluated(20, bad))).unwrap(),
            serde_json::json!({"state":"triggered","rule":"zero_hits_15"})
        );
        assert_eq!(
            evaluate(evaluated(20, bad), evaluated(20, bad)),
            AutoProtection::Triggered {
                rule: ProtectionRule::ZeroHits15
            }
        );
        assert_eq!(
            evaluate(evaluated(20, window(0, 14, 0, 15)), evaluated(20, bad)),
            AutoProtection::NotTriggered
        );
    }
}
