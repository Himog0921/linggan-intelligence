//! Exact cosine order over the complete, already-qualified directory.
use crate::pi_adapter::WEMM_DIMENSION;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Candidate {
    pub topic_ref: Uuid,
    pub definition_ref: Uuid,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScoredCandidate {
    #[serde(flatten)]
    candidate: Candidate,
    similarity: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SignalRanking {
    discussion_index: usize,
    catalog_order: Vec<ScoredCandidate>,
    recorded_match_rank: Option<usize>,
}

pub(super) fn valid_vector(vector: &[f32]) -> bool {
    vector.len() == WEMM_DIMENSION
        && vector.iter().all(|v| v.is_finite())
        && (norm_squared(vector).sqrt() - 1.0).abs() <= 0.001
}

fn norm_squared(vector: &[f32]) -> f64 {
    vector.iter().map(|&v| f64::from(v).powi(2)).sum()
}

pub(super) fn rank(
    index: usize,
    query: &[f32],
    catalog: &[(Candidate, Vec<f32>)],
    recorded: Option<Candidate>,
) -> Option<SignalRanking> {
    if catalog.is_empty() || !valid_vector(query) {
        return None;
    }
    let query_norm = norm_squared(query).sqrt();
    let mut order = Vec::with_capacity(catalog.len());
    let mut seen = BTreeSet::new();
    for (candidate, embedding) in catalog {
        if !seen.insert(*candidate) || !valid_vector(embedding) {
            return None;
        }
        let dot = query
            .iter()
            .zip(embedding)
            .map(|(&x, &y)| f64::from(x) * f64::from(y))
            .sum::<f64>();
        let similarity = (dot / (query_norm * norm_squared(embedding).sqrt())).clamp(-1.0, 1.0);
        order.push(ScoredCandidate {
            candidate: *candidate,
            similarity,
        });
    }
    order.sort_by(|a, b| {
        b.similarity
            .total_cmp(&a.similarity)
            .then_with(|| a.candidate.cmp(&b.candidate))
    });
    let recorded_match_rank = recorded
        .and_then(|expected| order.iter().position(|r| r.candidate == expected))
        .map(|i| i + 1);
    Some(SignalRanking {
        discussion_index: index,
        catalog_order: order,
        recorded_match_rank,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(i: usize) -> Vec<f32> {
        let mut vector = vec![0.0; WEMM_DIMENSION];
        vector[i] = 1.0;
        vector
    }

    fn candidate(i: u128) -> Candidate {
        Candidate {
            topic_ref: Uuid::from_u128(i),
            definition_ref: Uuid::from_u128(10 + i),
        }
    }

    #[test]
    fn ranks_every_version_and_breaks_ties_by_identity() {
        let ranked = rank(
            0,
            &axis(1),
            &[
                (candidate(2), axis(2)),
                (candidate(1), axis(2)),
                (candidate(3), axis(1)),
            ],
            Some(candidate(1)),
        )
        .unwrap();
        let order: Vec<_> = ranked.catalog_order.iter().map(|r| r.candidate).collect();
        assert_eq!(order, [candidate(3), candidate(1), candidate(2)]);
        assert_eq!(ranked.recorded_match_rank, Some(2));
        assert_eq!(ranked.catalog_order[0].similarity, 1.0);
    }

    #[test]
    fn an_incomplete_or_unusable_index_has_no_order() {
        assert!(rank(0, &axis(0), &[], None).is_none());
        assert!(
            rank(
                0,
                &axis(0),
                &[(candidate(1), vec![0.0; WEMM_DIMENSION])],
                None
            )
            .is_none()
        );
        assert!(
            rank(
                0,
                &axis(0),
                &[(candidate(1), axis(0)), (candidate(1), axis(0))],
                None
            )
            .is_none()
        );
        assert!(!valid_vector(&[f32::NAN]));
    }
}
