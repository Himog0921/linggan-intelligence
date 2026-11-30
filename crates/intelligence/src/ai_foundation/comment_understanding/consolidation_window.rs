//! Bounded consolidation over a catalog that no longer fits one call.
//!
//! One `comment-problem-consolidation.v1` call shows the model at most
//! [`WINDOW_MAX_PROBLEMS`] Problems with at most [`WINDOW_MAX_CANDIDATES`] candidates; those are
//! the limits the whole-catalog mode always had. A larger catalog is cut, in catalog order
//! (oldest first), into spans of at most half of each limit. Each window is the union of two
//! spans and runs as one batch item, so every pair with a candidate is shown to the model in at
//! least one window and no window exceeds the per-call limits. A pair that is never shown stays
//! undecided; nothing is inferred from it.
//!
//! Spans are frozen as their first and last Problem when the batch is created. A Problem created
//! later belongs to no span and waits for the next consolidation; a Problem merged away by an
//! earlier window simply drops out of the later ones.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Most Problems one consolidation call shows the model.
pub const WINDOW_MAX_PROBLEMS: usize = 200;
/// Most candidates one consolidation call shows the model.
pub const WINDOW_MAX_CANDIDATES: usize = 150;
/// C(10, 2) = 45 windows, inside one executor round of 50 items. A catalog that needs more
/// spans is refused (`comment_catalog_too_large`) rather than partially covered.
pub const MAX_SPANS: usize = 10;

/// Inclusive range of the domain catalog in `(created_at, problem_ref)` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProblemSpan {
    pub first: Uuid,
    pub last: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowPlan {
    /// The whole catalog fits one call.
    Whole,
    /// One item per pair of spans that has at least one candidate.
    Windows(Vec<[ProblemSpan; 2]>),
    TooLarge,
}

/// `problems` is the live catalog in catalog order; `true` marks a candidate.
pub fn plan(problems: &[(Uuid, bool)]) -> WindowPlan {
    let candidates = problems.iter().filter(|(_, candidate)| *candidate).count();
    if problems.len() <= WINDOW_MAX_PROBLEMS && candidates <= WINDOW_MAX_CANDIDATES {
        return WindowPlan::Whole;
    }
    let mut spans: Vec<(ProblemSpan, usize)> = Vec::new();
    let (mut size, mut span_candidates) = (0, 0);
    for &(problem, candidate) in problems {
        let full = size == WINDOW_MAX_PROBLEMS / 2
            || (candidate && span_candidates == WINDOW_MAX_CANDIDATES / 2);
        match spans.last_mut() {
            Some((span, count)) if !full => {
                span.last = problem;
                *count += usize::from(candidate);
            }
            _ => {
                spans.push((
                    ProblemSpan {
                        first: problem,
                        last: problem,
                    },
                    usize::from(candidate),
                ));
                (size, span_candidates) = (0, 0);
            }
        }
        size += 1;
        span_candidates += usize::from(candidate);
    }
    if spans.len() > MAX_SPANS {
        return WindowPlan::TooLarge;
    }
    let mut windows = Vec::new();
    for (left_index, (left, left_candidates)) in spans.iter().enumerate() {
        for (right, right_candidates) in spans.iter().skip(left_index + 1) {
            if left_candidates + right_candidates > 0 {
                windows.push([*left, *right]);
            }
        }
    }
    WindowPlan::Windows(windows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashMap};

    fn catalog(states: &[bool]) -> Vec<(Uuid, bool)> {
        states
            .iter()
            .map(|candidate| (Uuid::new_v4(), *candidate))
            .collect()
    }

    fn members(problems: &[(Uuid, bool)], span: ProblemSpan) -> Vec<(Uuid, bool)> {
        let index: HashMap<Uuid, usize> = problems
            .iter()
            .enumerate()
            .map(|(i, (problem, _))| (*problem, i))
            .collect();
        problems[index[&span.first]..=index[&span.last]].to_vec()
    }

    #[test]
    fn a_catalog_within_the_call_limits_is_one_whole_call() {
        assert_eq!(plan(&catalog(&[true; 150])), WindowPlan::Whole);
        let mut mixed = vec![false; 50];
        mixed.extend([true; 150]);
        assert_eq!(plan(&catalog(&mixed)), WindowPlan::Whole);
    }

    #[test]
    fn every_pair_with_a_candidate_is_asked_and_no_window_exceeds_a_call() {
        // 207 Problems with 170 candidates, interleaved: the ADHD catalog on 2026-11-30.
        let states: Vec<bool> = (0..207).map(|i| i % 6 != 0).collect();
        for states in [
            states,
            vec![true; 321],
            vec![false; 30].into_iter().chain([true; 400]).collect(),
        ] {
            let problems = catalog(&states);
            let WindowPlan::Windows(windows) = plan(&problems) else {
                panic!("expected windows");
            };
            assert!(windows.len() <= 50, "one executor round");
            let mut asked = BTreeSet::new();
            for [left, right] in &windows {
                let mut shown = members(&problems, *left);
                shown.extend(members(&problems, *right));
                assert!(shown.len() <= WINDOW_MAX_PROBLEMS);
                assert!(shown.iter().filter(|(_, c)| *c).count() <= WINDOW_MAX_CANDIDATES);
                for (i, (a, a_candidate)) in shown.iter().enumerate() {
                    for (b, b_candidate) in shown.iter().skip(i + 1) {
                        if *a_candidate || *b_candidate {
                            asked.insert((*a.min(b), *a.max(b)));
                        }
                    }
                }
            }
            for (i, (a, a_candidate)) in problems.iter().enumerate() {
                for (b, b_candidate) in problems.iter().skip(i + 1) {
                    if *a_candidate || *b_candidate {
                        assert!(asked.contains(&(*a.min(b), *a.max(b))));
                    }
                }
            }
        }
    }

    #[test]
    fn spans_without_candidates_are_not_paired_and_huge_catalogs_are_refused() {
        let mut states = vec![false; 250];
        states.push(true);
        let WindowPlan::Windows(windows) = plan(&catalog(&states)) else {
            panic!("expected windows");
        };
        // Spans: 100 formal, 100 formal, 50 formal + 1 candidate. Only the last span has a
        // candidate, so the formal-only pair of spans is never sent.
        assert_eq!(windows.len(), 2);
        let WindowPlan::Windows(largest) = plan(&catalog(&[true; 75 * MAX_SPANS])) else {
            panic!("ten spans still fit");
        };
        assert_eq!(largest.len(), 45);
        assert_eq!(
            plan(&catalog(&[true; 75 * MAX_SPANS + 1])),
            WindowPlan::TooLarge
        );
    }
}
