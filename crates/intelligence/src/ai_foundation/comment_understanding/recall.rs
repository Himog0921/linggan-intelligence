//! T1 recall mode (G4): which Problems a unit sees when its domain's catalog is past the
//! full-catalog limit, and the reference-set gate that decides whether recall may be used.
//!
//! Plan §5.3: each target takes its `RECALL_TOP_K` most similar definitions; the union, plus
//! every Problem the work already supports, is shown, never more than `CATALOG_RECALL_CAP`.
//! Plan G4: recall is enabled only when a reference set reaches a top-`RECALL_TOP_K` hit rate
//! of at least 95%. The gate reads the checked-in qualification, which is bound to the pinned
//! model revision, the definition text version and K; any mismatch keeps recall off.
//!
//! Only an evaluation over real, labelled comments qualifies (decided 2026-11-30 in review):
//! the synthetic set and its record are regression fixtures. A real evaluation is produced
//! locally from a private set that never enters Git. The release record contains only
//! provenance, a hash, counts and ranks.
use super::vector::{DEFINITION_TEXT_VERSION, RECALL_TOP_K};
use crate::research_text::content_hash;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

pub const REFERENCE_CONTRACT: &str = "comment-recall-reference.v1";
pub const QUALIFICATION_CONTRACT: &str = "comment-recall-qualification.v1";
/// Plan G4 gate: share of reference comments whose labelled Problem is within the top K.
pub const RECALL_HIT_RATE_MIN: f64 = 0.95;
/// A real-comment evaluation must cover at least this many labelled comments (plan §7.4 sizes
/// the reference set at about 150); a smaller sample cannot show a 95% rate with any margin.
pub const REAL_EVALUATION_MIN_COMMENTS: usize = 150;
pub(crate) const REFERENCE_SET: &str = include_str!("recall_reference/reference_set.json");
pub(crate) const QUALIFICATION: &str = include_str!("recall_reference/qualification.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReferenceSet {
    pub contract: String,
    pub provenance: String,
    pub definitions: Vec<ReferenceDefinition>,
    pub comments: Vec<ReferenceComment>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReferenceDefinition {
    pub id: String,
    pub label: String,
    pub actor: Option<String>,
    pub goal: String,
    pub barrier: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReferenceComment {
    pub id: String,
    pub text: String,
    pub expected: Vec<String>,
}

/// The recorded result of running the reference set through the local runtime. `ranks[i]` is
/// the best 1-based rank any labelled definition of comment `i` reached among all reference
/// definitions; the gate recomputes the hit rate from these ranks.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Qualification {
    pub contract: String,
    /// Where the evaluated set came from. A value starting with `SYNTHETIC` never qualifies.
    pub provenance: String,
    pub reference_set_sha256: String,
    pub model_revision: String,
    pub text_version: String,
    pub top_k: usize,
    pub definition_count: usize,
    pub comment_count: usize,
    pub ranks: Vec<usize>,
    pub hits: usize,
    pub hit_rate: f64,
    pub top1_hits: usize,
    pub evaluated_on: String,
    pub note: String,
}

pub fn reference_set() -> ReferenceSet {
    serde_json::from_str(REFERENCE_SET).expect("the checked-in reference set parses")
}

/// Why recall is or is not qualified for `model_revision`. `Ok(rate)` means qualified.
pub fn qualification_status(model_revision: &str) -> Result<f64, &'static str> {
    #[cfg(test)]
    if let Some(record) = TEST_QUALIFICATION.with(|record| record.borrow().clone()) {
        return status_of(&record, model_revision);
    }
    status_of(QUALIFICATION, model_revision)
}

#[cfg(test)]
thread_local! {
    /// Isolated proofs of the recall path stand in a real-provenance record here; production code
    /// always reads the checked-in record.
    ///
    /// Per thread, so tests running in parallel never see each other's record. A `#[tokio::test]`
    /// runs its executor tasks on its own current-thread runtime, i.e. on the installing thread.
    pub(crate) static TEST_QUALIFICATION: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// A well-formed record with the given provenance and ranks, for tests.
#[cfg(test)]
pub(crate) fn test_record(provenance: &str, ranks: &[usize]) -> String {
    let hits = ranks.iter().filter(|r| **r <= RECALL_TOP_K).count();
    serde_json::json!({
        "contract": QUALIFICATION_CONTRACT, "provenance": provenance,
        "referenceSetSha256": "a".repeat(64),
        "modelRevision": crate::pi_adapter::WEMM_REVISION,
        "textVersion": DEFINITION_TEXT_VERSION, "topK": RECALL_TOP_K,
        "definitionCount": 300, "commentCount": ranks.len(), "ranks": ranks,
        "hits": hits, "hitRate": 0.0, "top1Hits": 0, "evaluatedOn": "", "note": "",
    })
    .to_string()
}

fn status_of(record: &str, model_revision: &str) -> Result<f64, &'static str> {
    let Ok(qualification) = serde_json::from_str::<Qualification>(record) else {
        return Err("recall_not_evaluated");
    };
    let synthetic = qualification
        .provenance
        .trim_start()
        .starts_with("SYNTHETIC");
    let hex = |value: &str| value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit());
    let bound_to_fixture = || {
        let reference = reference_set();
        qualification.reference_set_sha256 == content_hash(REFERENCE_SET)
            && qualification.definition_count == reference.definitions.len()
            && qualification.comment_count == reference.comments.len()
    };
    if qualification.contract != QUALIFICATION_CONTRACT
        || qualification.provenance.trim().is_empty()
        || !hex(&qualification.reference_set_sha256)
        || qualification.text_version != DEFINITION_TEXT_VERSION
        || qualification.comment_count == 0
        || qualification.ranks.len() != qualification.comment_count
        || (synthetic && !bound_to_fixture())
    {
        return Err("recall_reference_mismatch");
    }
    if qualification.model_revision != model_revision {
        return Err("recall_model_revision_mismatch");
    }
    if qualification.top_k != RECALL_TOP_K {
        return Err("recall_top_k_mismatch");
    }
    let hits = qualification
        .ranks
        .iter()
        .filter(|rank| (1..=RECALL_TOP_K).contains(*rank))
        .count();
    if hits != qualification.hits {
        return Err("recall_reference_mismatch");
    }
    if synthetic {
        return Err("recall_synthetic_only");
    }
    if qualification.comment_count < REAL_EVALUATION_MIN_COMMENTS {
        return Err("recall_sample_too_small");
    }
    let rate = hits as f64 / qualification.ranks.len() as f64;
    if rate < RECALL_HIT_RATE_MIN {
        return Err("recall_below_gate");
    }
    Ok(rate)
}

pub fn recall_qualified(model_revision: &str) -> bool {
    qualification_status(model_revision).is_ok()
}

/// The Problems a recalled catalog shows. Problems the work already supports come first and
/// are all kept; the per-target rankings then fill the remaining room rank by rank (every
/// target's first choice before any target's second), so no single target crowds out the rest.
/// Each ranking is cut at `RECALL_TOP_K`; the result never exceeds `cap`.
pub fn select(work_supported: &[Uuid], rankings: &[Vec<Uuid>], cap: usize) -> BTreeSet<Uuid> {
    let mut chosen = BTreeSet::new();
    for problem in work_supported {
        if chosen.len() == cap {
            return chosen;
        }
        chosen.insert(*problem);
    }
    for rank in 0..RECALL_TOP_K {
        for ranking in rankings {
            if let Some(problem) = ranking.get(rank) {
                if chosen.len() == cap {
                    return chosen;
                }
                chosen.insert(*problem);
            }
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_foundation::comment_understanding::vector::definition_text;
    use std::collections::HashSet;

    fn ids(n: u128) -> Vec<Uuid> {
        (1..=n).map(Uuid::from_u128).collect()
    }

    #[test]
    fn work_support_is_kept_and_rankings_fill_rank_by_rank_to_the_cap() {
        let supported = vec![Uuid::from_u128(900)];
        let a = ids(30);
        let b: Vec<Uuid> = (101..=130).map(Uuid::from_u128).collect();
        let chosen = select(&supported, &[a.clone(), b.clone()], 7);
        assert_eq!(chosen.len(), 7);
        assert!(chosen.contains(&Uuid::from_u128(900)));
        // Three ranks from each ranking after the supported Problem.
        for problem in a[..3].iter().chain(&b[..3]) {
            assert!(chosen.contains(problem));
        }
        // Nothing past RECALL_TOP_K is ever taken, however large the cap.
        let all = select(&[], std::slice::from_ref(&a), 1000);
        assert_eq!(all.len(), RECALL_TOP_K);
        assert!(!all.contains(&a[RECALL_TOP_K]));
        // Overlapping rankings take the union.
        assert_eq!(select(&[], &[a.clone(), a], 1000).len(), RECALL_TOP_K);
    }

    #[test]
    fn work_support_alone_never_exceeds_the_cap() {
        assert_eq!(select(&ids(10), &[], 4).len(), 4);
    }

    #[test]
    fn reference_set_is_well_formed_and_larger_than_the_full_catalog() {
        let reference = reference_set();
        assert_eq!(reference.contract, REFERENCE_CONTRACT);
        assert!(reference.provenance.starts_with("SYNTHETIC."));
        assert!(reference.definitions.len() > super::super::catalog::CATALOG_FULL_MAX);
        assert!(reference.comments.len() >= 150);
        let definitions: HashSet<_> = reference.definitions.iter().map(|d| &d.id).collect();
        assert_eq!(definitions.len(), reference.definitions.len());
        for comment in &reference.comments {
            assert!(!comment.text.trim().is_empty() && !comment.expected.is_empty());
            assert!(comment.expected.iter().all(|e| definitions.contains(e)));
        }
    }

    #[test]
    fn the_synthetic_record_remains_bound_to_its_fixture_and_never_qualifies() {
        let revision = crate::pi_adapter::WEMM_REVISION;
        let synthetic = include_str!("recall_reference/synthetic_qualification.json");
        assert_eq!(status_of(synthetic, revision), Err("recall_synthetic_only"));
        assert_eq!(
            status_of(synthetic, "0000000000000000000000000000000000000000"),
            Err("recall_model_revision_mismatch")
        );
    }

    #[test]
    fn the_release_record_qualifies_the_pinned_model() {
        let revision = crate::pi_adapter::WEMM_REVISION;
        assert!(recall_qualified(revision));
        assert_eq!(
            qualification_status("0000000000000000000000000000000000000000"),
            Err("recall_model_revision_mismatch")
        );
    }

    fn record(provenance: &str, ranks: &[usize]) -> String {
        test_record(provenance, ranks)
    }

    #[test]
    fn only_a_real_evaluation_at_or_above_the_gate_qualifies() {
        let revision = crate::pi_adapter::WEMM_REVISION;
        let real = "REAL: private labelled comments";
        let mut ranks = vec![1; 143];
        ranks.extend([26; 7]);
        assert_eq!(ranks.len(), REAL_EVALUATION_MIN_COMMENTS);
        assert_eq!(
            status_of(&record(real, &ranks), revision),
            Ok(143.0 / 150.0)
        );
        ranks[0] = 30;
        assert_eq!(
            status_of(&record(real, &ranks), revision),
            Err("recall_below_gate")
        );
        // A perfect but too small real sample does not qualify.
        assert_eq!(
            status_of(&record(real, &[1; 149]), revision),
            Err("recall_sample_too_small")
        );
        // A synthetic record not bound to the checked-in fixture is a mismatch, never a pass.
        assert_eq!(
            status_of(&record("SYNTHETIC elsewhere", &[1; 20]), revision),
            Err("recall_reference_mismatch")
        );
        let mut forged: serde_json::Value =
            serde_json::from_str(&record("REAL: x", &[1; 150])).unwrap();
        forged["hits"] = serde_json::json!(149);
        assert_eq!(
            status_of(&forged.to_string(), revision),
            Err("recall_reference_mismatch")
        );
    }

    fn cosine(a: &[f32], b: &[f32]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (*x as f64) * (*y as f64))
            .sum()
    }

    /// Offline gate evaluation through the local WeMM runtime; writes the qualification record
    /// to `G4_RECALL_QUALIFICATION_OUT`. It reads the checked-in SYNTHETIC set, or the private
    /// set at `G4_RECALL_REFERENCE_IN` (same schema, kept outside Git). The record holds only
    /// provenance, the set's hash, counts and ranks, never a comment. No database is opened and
    /// nothing leaves the machine.
    #[tokio::test]
    #[ignore = "local WeMM runtime over a reference set file only"]
    async fn evaluate_recall_reference_set_with_the_local_runtime() {
        let out = std::env::var("G4_RECALL_QUALIFICATION_OUT").expect("output path");
        let adapter = crate::pi_adapter::PiAdapter::configured();
        let source = match std::env::var_os("G4_RECALL_REFERENCE_IN") {
            Some(path) => std::fs::read_to_string(path).expect("private reference set"),
            None => REFERENCE_SET.to_owned(),
        };
        let reference: ReferenceSet = serde_json::from_str(&source).expect("reference set");
        assert_eq!(reference.contract, REFERENCE_CONTRACT);
        let definition_texts: Vec<String> = reference
            .definitions
            .iter()
            .map(|d| definition_text(&d.label, d.actor.as_deref(), &d.goal, &d.barrier))
            .collect();
        let comment_texts: Vec<String> =
            reference.comments.iter().map(|c| c.text.clone()).collect();
        let embed = async |texts: &[String]| {
            let mut vectors = Vec::new();
            for chunk in texts.chunks(crate::pi_adapter::WEMM_MAX_TEXTS) {
                vectors.extend(adapter.embed_wemm_documents(chunk).await.unwrap());
            }
            vectors
        };
        let definitions = embed(&definition_texts).await;
        let comments = embed(&comment_texts).await;
        let mut ranks = Vec::new();
        for (comment, vector) in reference.comments.iter().zip(&comments) {
            let mut order: Vec<(usize, f64)> = definitions
                .iter()
                .enumerate()
                .map(|(i, d)| (i, cosine(vector, d)))
                .collect();
            order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let rank = order
                .iter()
                .position(|(i, _)| comment.expected.contains(&reference.definitions[*i].id))
                .unwrap()
                + 1;
            ranks.push(rank);
        }
        let hits = ranks.iter().filter(|r| **r <= RECALL_TOP_K).count();
        let qualification = Qualification {
            contract: QUALIFICATION_CONTRACT.into(),
            provenance: reference.provenance.clone(),
            reference_set_sha256: content_hash(&source),
            model_revision: adapter.wemm_revision().into(),
            text_version: DEFINITION_TEXT_VERSION.into(),
            top_k: RECALL_TOP_K,
            definition_count: reference.definitions.len(),
            comment_count: ranks.len(),
            hits,
            hit_rate: (hits as f64 / ranks.len() as f64 * 10_000.0).round() / 10_000.0,
            top1_hits: ranks.iter().filter(|r| **r == 1).count(),
            ranks,
            evaluated_on: std::env::var("G4_RECALL_EVALUATED_ON").unwrap_or_default(),
            note: "Local WeMM document mode; comments are encoded as raw text exactly as T1 \
                   recall encodes researchText. Ranks are recorded, texts are not."
                .into(),
        };
        std::fs::write(
            out,
            serde_json::to_string_pretty(&qualification).unwrap() + "\n",
        )
        .unwrap();
    }
}
