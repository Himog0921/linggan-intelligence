use super::{
    Need,
    recipe::{Candidate, Link, Plan},
};
use crate::{
    insights::research::{
        read,
        read_graph::{self, Graph},
        scope::SourceScope,
        write::{self, Dependency, EvidenceCommand, Projection, RevisionCommand, WriteOutcome},
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) type Fragments = BTreeMap<String, Value>;
const METHOD: &str = "insights-p13.projection.v1";

#[derive(Default)]
pub(super) struct Previous {
    pub(super) reference: Option<Uuid>,
    pub(super) object: Option<Uuid>,
    pub(super) fragments: Fragments,
    pub(super) attributed: BTreeSet<String>,
    pub(super) dependencies: Vec<Dependency>,
    pub(super) payload: Value,
    ready: bool,
    unpreserved_dependencies: bool,
    pub(super) withdrawals: Option<Withdrawals>,
}

impl Previous {
    pub fn revision(&self) -> Option<Uuid> {
        self.reference
    }

    pub(super) fn fully_preservable(&self) -> bool {
        self.payload["fragments"].as_array().map_or(0, Vec::len) == self.fragments.len()
            && !self.unpreserved_dependencies
    }

    pub fn admitted_fragments(&self) -> usize {
        self.fragments.len()
    }

    pub fn can_attach(&self, candidate: &Candidate, linked: bool) -> bool {
        can_attach(candidate, linked, &self.fragments, &self.attributed)
    }

    pub fn has_content(&self) -> bool {
        !self.fragments.is_empty()
    }

    pub fn satisfies(&self, slot: &str) -> bool {
        if slot == "expression" {
            return self.fragments.values().any(is_expression_suggestion);
        }
        satisfies(
            self.fragments
                .keys()
                .filter(|key| self.attributed.contains(*key))
                .map(String::as_str),
            slot,
        )
    }

    pub fn has_title_suggestion(&self) -> bool {
        self.fragments.values().any(|fragment| {
            is_expression_suggestion(fragment)
                && (fragment["expression_asset"]["asset_kind"] == "title"
                    || fragment["expression_asset"].is_null())
        })
    }

    pub fn uses_deep(&self, mode: &str, question: &str) -> bool {
        let prefix = format!("deep:{mode}:{question}:");
        self.fragments.keys().any(|key| key.starts_with(&prefix))
    }

    pub fn needs_attribution(&self, mode: &str, question: &str) -> bool {
        let prefix = format!("deep:{mode}:{question}:");
        self.fragments
            .keys()
            .any(|key| key.starts_with(&prefix) && !self.attributed.contains(key))
    }
}

pub(in crate::insights::research) fn satisfies<'a>(
    fragments: impl IntoIterator<Item = &'a str>,
    slot: &str,
) -> bool {
    let keys: BTreeSet<_> = fragments.into_iter().collect();
    match slot {
        "conclusion" => {
            (keys.contains("core_subject") && keys.contains("core_delivery"))
                || keys
                    .iter()
                    .any(|key| key.starts_with("deep:content_value:Q3:"))
        }
        "construction" => {
            keys.contains("core_construction")
                || keys
                    .iter()
                    .any(|key| key.starts_with("deep:content_design:Q2:"))
        }
        "expression" => keys
            .iter()
            .any(|key| key.starts_with("deep:creation_method:Q1:")),
        _ => false,
    }
}

fn is_expression_suggestion(fragment: &Value) -> bool {
    fragment["claim_kind"] == "editorial_suggestion"
}

fn can_attach(
    candidate: &Candidate,
    linked: bool,
    fragments: &Fragments,
    attributed: &BTreeSet<String>,
) -> bool {
    let present = fragments.contains_key(&candidate.key);
    if linked {
        !present || !attributed.contains(&candidate.key)
    } else {
        !present && candidate.asset.is_some()
    }
}

pub(super) async fn current(
    conn: &mut PgConnection,
    need: &Need<'_>,
    scope: &SourceScope,
) -> sqlx::Result<Previous> {
    let revisions = read_graph::revisions(conn, need.profile).await?;
    let Some(row) = revisions
        .iter()
        .find(|row| row.domain == need.domain && row.slot.as_deref() == Some(need.slot))
    else {
        return Ok(Previous::default());
    };
    let attributed = sqlx::query_scalar(
        "SELECT DISTINCT fragment_key FROM insights_research_provenance WHERE revision_ref=$1",
    )
    .bind(row.reference)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    let evidence_refs: Vec<_> = revisions
        .iter()
        .flat_map(|revision| revision.edges.iter().filter_map(|edge| edge.evidence_ref))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let domains: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT source_domain_ref FROM insights_research_source_version WHERE evidence_ref=ANY($1)
         UNION SELECT $2",
    ).bind(&evidence_refs).bind(need.domain).fetch_all(&mut *conn).await?;
    let evidence = read::load_evidence(conn, &domains, &evidence_refs).await?;
    let graph = Graph {
        domain: need.domain,
        scope,
        revisions: revisions.iter().map(|row| (row.reference, row)).collect(),
        evidence: &evidence,
        domains: &domains,
    };
    let mut fragments = BTreeMap::new();
    let mut dependencies = Vec::new();
    for fragment in row.payload["fragments"].as_array().into_iter().flatten() {
        let Some(key) = fragment["fragment_key"].as_str() else {
            continue;
        };
        let groups = graph.proven_groups(row, key, need.slot == "expression");
        if groups.is_empty() {
            continue;
        }
        fragments.insert(key.to_owned(), fragment.clone());
        dependencies.extend(
            row.edges
                .iter()
                .filter(|edge| edge.fragment_key == key && groups.contains(edge.group_key.as_str()))
                .map(|edge| Dependency {
                    fragment_key: edge.fragment_key.clone(),
                    group_key: edge.group_key.clone(),
                    evidence_ref: edge.evidence_ref,
                    upstream_revision_ref: edge.upstream_revision_ref,
                    role: edge.role.clone(),
                    use_kind: edge.use_kind.clone(),
                }),
        );
    }
    let mut previous = Previous {
        reference: Some(row.reference),
        object: Some(row.object_ref),
        fragments,
        attributed,
        unpreserved_dependencies: dependencies.len() != row.edges.len(),
        dependencies,
        payload: row.payload.clone(),
        ready: row.state == "ready",
        withdrawals: None,
    };
    if previous.fully_preservable() && matches!(need.slot, "conclusion" | "construction") {
        previous.withdrawals =
            Withdrawals::current(&previous.payload, row.previous_payload.as_ref());
    }
    Ok(previous)
}

// The existing block payload carries the remaining keys across partial repairs.
#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Withdrawals {
    keys: BTreeSet<String>,
    exact: bool,
}

const WITHDRAWAL_KEYS: &str = "withdrawn_fragment_keys";

impl Withdrawals {
    fn current(payload: &Value, prior: Option<&Value>) -> Option<Self> {
        if !has_withdrawal_gap(payload) {
            return None;
        }
        Self::stored(payload).or_else(|| {
            let prior = prior?;
            let keys = &fragment_keys(prior) - &fragment_keys(payload);
            (!keys.is_empty()).then_some(Self {
                keys,
                exact: !has_withdrawal_gap(prior),
            })
        })
    }

    fn stored(payload: &Value) -> Option<Self> {
        serde_json::from_value(payload["gaps"][WITHDRAWAL_KEYS].clone()).ok()
    }

    pub(super) fn after_research<'a>(
        mut self,
        newly_attributed: impl IntoIterator<Item = &'a str>,
    ) -> Option<Self> {
        let mut newly_attributed = newly_attributed.into_iter().peekable();
        newly_attributed.peek()?;
        for key in newly_attributed {
            self.keys.remove(key);
        }
        Some(self)
    }

    fn settled(&self) -> bool {
        self.exact && self.keys.is_empty()
    }

    fn store(&self, fields: &mut serde_json::Map<String, Value>) {
        let gaps = fields.entry("gaps").or_insert_with(|| json!({}));
        if let Some(gaps) = gaps.as_object_mut() {
            gaps.insert(WITHDRAWAL_KEYS.into(), json!(self));
        }
    }
}

fn fragment_keys(payload: &Value) -> BTreeSet<String> {
    payload["fragments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|fragment| fragment["fragment_key"].as_str())
        .map(str::to_owned)
        .collect()
}

fn has_withdrawal_gap(payload: &Value) -> bool {
    payload["gap_codes"]
        .as_array()
        .is_some_and(|gaps| gaps.iter().any(|gap| gap == "source_withdrawn"))
}

pub(in crate::insights::research) fn remember_work_withdrawals(prior: &Value, next: &mut Value) {
    if !matches!(next["slot"].as_str(), Some("conclusion" | "construction")) {
        return;
    }
    let lost = &fragment_keys(prior) - &fragment_keys(next);
    let Some(fields) = next.as_object_mut() else {
        return;
    };
    if let Some(mut pending) = Withdrawals::stored(prior) {
        pending.keys.extend(lost);
        pending.store(fields);
    } else if !lost.is_empty() {
        Withdrawals {
            keys: lost,
            exact: !has_withdrawal_gap(prior),
        }
        .store(fields);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Publication {
    Satisfied,
    Partial,
    TextCompleteVisualPending,
    SourceWithdrawn,
    Unverified,
}

impl Publication {
    pub(super) fn for_projection(
        slot: &str,
        text_satisfied: bool,
        ready: bool,
        payload: &Value,
        plan: &Plan,
    ) -> Self {
        if !matches!(slot, "conclusion" | "construction") {
            return if text_satisfied {
                Self::Satisfied
            } else {
                Self::Partial
            };
        }
        if ready && text_satisfied {
            return Self::Satisfied;
        }
        if has_withdrawal_gap(payload) {
            return Self::SourceWithdrawn;
        }
        if slot == "construction"
            && text_satisfied
            && plan.has_material_or_visual_gap()
            && payload["gap_codes"].as_array().is_none_or(|gaps| {
                gaps.iter().all(|gap| {
                    matches!(
                        gap.as_str(),
                        Some("missing_image" | "missing_material" | "insufficient_evidence")
                    )
                })
            })
        {
            return Self::TextCompleteVisualPending;
        }
        Self::Partial
    }
}

pub(super) async fn apply(
    db: &Database,
    need: &Need<'_>,
    previous: Previous,
    plan: &Plan,
    candidates: Vec<Candidate>,
) -> sqlx::Result<Publication> {
    let mut fragments = previous.fragments;
    let mut dependencies = previous.dependencies;
    let (changed, links) = attach_candidates(
        db,
        need,
        candidates,
        &previous.attributed,
        &mut fragments,
        &mut dependencies,
    )
    .await?;
    let satisfied = if need.slot == "expression" {
        fragments.values().any(is_expression_suggestion)
    } else {
        satisfies(
            fragments
                .keys()
                .filter(|key| previous.attributed.contains(*key) || links.contains_key(*key))
                .map(String::as_str),
            need.slot,
        )
    };
    if !changed {
        let ready = previous.ready
            && !plan.has_material_or_visual_gap()
            && previous.payload["gap_codes"]
                .as_array()
                .is_none_or(Vec::is_empty);
        return Ok(Publication::for_projection(
            need.slot,
            satisfied,
            ready,
            &previous.payload,
            plan,
        ));
    }
    let withdrawals = previous
        .withdrawals
        .and_then(|pending| pending.after_research(links.keys().map(String::as_str)));
    let (payload, ready) = projection_payload(
        &previous.payload,
        &fragments,
        need.slot,
        plan,
        satisfied,
        withdrawals,
    );
    let disposition = Publication::for_projection(need.slot, satisfied, ready, &payload, plan);
    dependencies.sort();
    let revision = write_revision(
        db,
        need,
        previous.object,
        previous.reference,
        ready,
        payload,
        dependencies,
    )
    .await?;
    let Some(revision) = revision else {
        return Ok(Publication::Unverified);
    };
    record_provenance(db, need, previous.reference, revision, &fragments, &links).await?;
    Ok(disposition)
}

pub(super) fn projection_payload(
    previous: &Value,
    fragments: &Fragments,
    slot: &str,
    plan: &Plan,
    satisfied: bool,
    withdrawals: Option<Withdrawals>,
) -> (Value, bool) {
    let mut payload = previous.as_object().cloned().unwrap_or_default();
    let mut gaps: BTreeSet<String> = payload
        .get("gap_codes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|reason| {
            !matches!(
                *reason,
                "missing_image" | "missing_material" | "insufficient_evidence"
            )
        })
        .map(str::to_owned)
        .collect();
    if let Some(pending) = withdrawals {
        if pending.settled()
            && satisfied
            && !plan.missing_image
            && !plan.missing_text
            && !plan.visual_pending()
        {
            gaps.remove("source_withdrawn");
            if let Some(tracked) = payload.get_mut("gaps").and_then(Value::as_object_mut) {
                tracked.remove(WITHDRAWAL_KEYS);
                if tracked.is_empty() {
                    payload.remove("gaps");
                }
            }
        } else {
            pending.store(&mut payload);
        }
    }
    if plan.missing_image {
        gaps.insert("missing_image".into());
    }
    if plan.missing_text {
        gaps.insert("missing_material".into());
    }
    if !satisfied || plan.visual_pending() && !plan.missing_image {
        gaps.insert("insufficient_evidence".into());
    }
    // Preserve order from the preceding projection, appending only genuinely new statements.
    let mut fragment_keys = Vec::new();
    for fragment in previous["fragments"].as_array().into_iter().flatten() {
        if let Some(key) = fragment["fragment_key"]
            .as_str()
            .filter(|key| fragments.contains_key(*key))
        {
            fragment_keys.push(key);
        }
    }
    fragment_keys.extend(fragments.keys().map(String::as_str).filter(|key| {
        !previous["fragments"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|fragment| fragment["fragment_key"].as_str() == Some(*key))
    }));
    payload.insert("slot".into(), json!(slot));
    payload.insert(
        "fragments".into(),
        json!(
            fragment_keys
                .iter()
                .map(|key| &fragments[*key])
                .collect::<Vec<_>>()
        ),
    );
    if !gaps.is_empty() || payload.contains_key("gap_codes") {
        payload.insert("gap_codes".into(), json!(gaps));
    }
    let payload = Value::Object(payload);
    (payload, gaps.is_empty() && satisfied)
}

async fn attach_candidates(
    db: &Database,
    need: &Need<'_>,
    candidates: Vec<Candidate>,
    attributed: &BTreeSet<String>,
    fragments: &mut Fragments,
    dependencies: &mut Vec<Dependency>,
) -> sqlx::Result<(bool, BTreeMap<String, Link>)> {
    let mut links = BTreeMap::new();
    let mut changed = false;
    let expression = need.slot == "expression";
    for candidate in candidates {
        if !can_attach(&candidate, candidate.link.is_some(), fragments, attributed) {
            continue;
        }
        let mut edges = BTreeSet::new();
        for spec in &candidate.sources {
            let event_key = content_hash(
                &json!([
                    "p13.source",
                    spec.source_domain_ref,
                    spec.content_public_ref,
                    spec.kind,
                    spec.stable_key,
                    spec.source_version,
                    spec.locator
                ])
                .to_string(),
            );
            let outcome = write::worker_evidence(
                db,
                need.change,
                &EvidenceCommand {
                    event_key,
                    actor_ref: Uuid::nil(),
                    source: spec.clone(),
                    semantic_digest: None,
                    occurred_at: None,
                },
            )
            .await?;
            let Some(evidence) = accepted(outcome) else {
                edges.clear();
                break;
            };
            edges.insert(Dependency {
                fragment_key: candidate.key.clone(),
                group_key: "direct".into(),
                evidence_ref: Some(evidence),
                upstream_revision_ref: None,
                role: if expression { "expression" } else { "support" }.into(),
                use_kind: if expression { "expression" } else { "fact" }.into(),
            });
        }
        if edges.is_empty() {
            continue;
        }
        let key = candidate.key;
        dependencies.retain(|edge| edge.fragment_key != key);
        dependencies.extend(edges);
        let mut fragment = json!({
            "fragment_key":key, "text":candidate.text, "claim_kind":candidate.claim_kind,
        });
        if let Some(asset) = candidate.asset {
            fragment["expression_asset"] = asset;
        }
        fragments.insert(key.clone(), fragment);
        if let Some(link) = candidate.link {
            links.insert(key, link);
        }
        changed = true;
    }
    Ok((changed, links))
}

async fn write_revision(
    db: &Database,
    need: &Need<'_>,
    object: Option<Uuid>,
    previous: Option<Uuid>,
    ready: bool,
    payload: Value,
    dependencies: Vec<Dependency>,
) -> sqlx::Result<Option<Uuid>> {
    // A stable object identity lets a writer retry the same work after an interruption.
    let object = object.unwrap_or_else(Uuid::new_v4);
    let state = if ready { "ready" } else { "partial" };
    let event_key = content_hash(
        &json!([
            "p13.projection",
            need.profile,
            need.slot,
            previous,
            state,
            payload,
            dependencies,
        ])
        .to_string(),
    );
    let outcome = write::worker_revision(
        db,
        need.change,
        &RevisionCommand {
            event_key,
            actor_ref: Uuid::nil(),
            profile_ref: need.profile,
            object_ref: object,
            kind: "block".into(),
            business_key: format!("{}:{}", need.profile, need.slot),
            previous_revision_ref: previous,
            method_version: METHOD.into(),
            schema_version: "insights-research.block.v1".into(),
            state: state.into(),
            reason_code: None,
            payload,
            origin: "computed".into(),
            projection: Some(Projection {
                slot: need.slot.into(),
                ordinal: 0,
            }),
            dependencies,
        },
    )
    .await?;
    if outcome == WriteOutcome::Conflict {
        return Err(sqlx::Error::Protocol(
            "research projection changed during resolution".into(),
        ));
    }
    Ok(accepted(outcome))
}

#[cfg(test)]
#[test]
fn a_cover_comparison_or_legacy_fragment_does_not_settle_a_text_commitment() {
    assert!(!satisfies(["legacy"], "conclusion"));
    assert!(!satisfies(["core_subject"], "conclusion"));
    assert!(satisfies(["core_subject", "core_delivery"], "conclusion"));
    assert!(!satisfies(
        ["deep:content_design:cover_title:F1"],
        "construction"
    ));
    assert!(satisfies(["deep:content_design:Q2:F1"], "construction"));
    assert!(!satisfies(["core_construction"], "expression"));
    assert!(satisfies(["deep:creation_method:Q1:F1"], "expression"));
}

pub(super) fn accepted(outcome: WriteOutcome) -> Option<Uuid> {
    match outcome {
        WriteOutcome::Accepted(reference)
        | WriteOutcome::Unchanged(reference)
        | WriteOutcome::Duplicate(Some(reference)) => Some(reference),
        _ => None,
    }
}

async fn record_provenance(
    db: &Database,
    need: &Need<'_>,
    previous: Option<Uuid>,
    revision: Uuid,
    fragments: &Fragments,
    links: &BTreeMap<String, Link>,
) -> sqlx::Result<()> {
    let mut tx = db.pool().begin().await?;
    let current: Option<Uuid> = sqlx::query_scalar(
        "SELECT revision_ref FROM insights_research_brief_item WHERE profile_ref=$1 AND slot=$2",
    )
    .bind(need.profile)
    .bind(need.slot)
    .fetch_optional(&mut *tx)
    .await?;
    if current != Some(revision) {
        return Err(sqlx::Error::Protocol(
            "research revision was superseded before attribution".into(),
        ));
    }
    if let Some(previous) = previous.filter(|previous| *previous != revision) {
        let retained: Vec<_> = fragments
            .keys()
            .filter(|key| !links.contains_key(*key))
            .map(String::as_str)
            .collect();
        copy_provenance(&mut tx, previous, revision, &retained).await?;
    }
    for (key, link) in links {
        add_provenance(&mut tx, revision, key, link).await?;
    }
    tx.commit().await
}

pub(super) async fn copy_provenance(
    conn: &mut PgConnection,
    previous: Uuid,
    revision: Uuid,
    retained: &[&str],
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO insights_research_provenance
           (revision_ref,fragment_key,binding_ref,result_ref,invocation_ref,relation)
         SELECT $1,fragment_key,binding_ref,result_ref,invocation_ref,relation
         FROM insights_research_provenance WHERE revision_ref=$2 AND fragment_key=ANY($3)
         ON CONFLICT DO NOTHING",
    )
    .bind(revision)
    .bind(previous)
    .bind(retained)
    .execute(conn)
    .await?;
    Ok(())
}

pub(super) async fn add_provenance(
    conn: &mut PgConnection,
    revision: Uuid,
    key: &str,
    link: &Link,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO insights_research_provenance
           (revision_ref,fragment_key,binding_ref,result_ref,invocation_ref,relation)
         SELECT $1,$2,$3,$4,$5,'supports'
         WHERE EXISTS (SELECT FROM insights_research_dependency
                       WHERE revision_ref=$1 AND fragment_key=$2)
         ON CONFLICT DO NOTHING",
    )
    .bind(revision)
    .bind(key)
    .bind(link.binding)
    .bind(link.result)
    .bind(link.invocation)
    .execute(conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod withdrawal_tests {
    use super::*;

    fn statements(keys: &[&str]) -> Fragments {
        keys.iter()
            .map(|key| (key.to_string(), json!({"fragment_key":key})))
            .collect()
    }

    #[test]
    fn two_research_revisions_restore_two_withdrawn_fragments() {
        let prior = json!({"slot":"conclusion","fragments":statements(&["core_subject","core_delivery"]).values().collect::<Vec<_>>()});
        let mut withdrawn =
            json!({"slot":"conclusion","fragments":[],"gap_codes":["source_withdrawn"]});
        remember_work_withdrawals(&prior, &mut withdrawn);
        let first = Withdrawals::current(&withdrawn, Some(&prior))
            .unwrap()
            .after_research(["core_subject"]);
        let (partial, ready) = projection_payload(
            &withdrawn,
            &statements(&["core_subject"]),
            "conclusion",
            &Plan::default(),
            false,
            first,
        );
        assert!(!ready);
        assert_eq!(
            partial["gaps"][WITHDRAWAL_KEYS]["keys"],
            json!(["core_delivery"])
        );
        let second = Withdrawals::current(&partial, Some(&withdrawn))
            .unwrap()
            .after_research(["core_delivery"]);
        let (ready_payload, ready) = projection_payload(
            &partial,
            &statements(&["core_subject", "core_delivery"]),
            "conclusion",
            &Plan::default(),
            true,
            second,
        );
        assert!(ready);
        assert_eq!(ready_payload["gap_codes"], json!([]));
        assert!(ready_payload.get("gaps").is_none());
    }

    #[test]
    fn unknown_or_additional_withdrawals_and_visual_gaps_remain_visible() {
        let prior = json!({"slot":"construction","fragments":statements(&["core_construction","deep:content_design:cover_title:F1"]).values().collect::<Vec<_>>()});
        let mut withdrawn = json!({"slot":"construction","fragments":[{"fragment_key":"core_construction"}],"gap_codes":["source_withdrawn"]});
        remember_work_withdrawals(&prior, &mut withdrawn);
        let mut second =
            json!({"slot":"construction","fragments":[],"gap_codes":["source_withdrawn"]});
        remember_work_withdrawals(&withdrawn, &mut second);
        assert_eq!(
            second["gaps"][WITHDRAWAL_KEYS]["keys"],
            json!(["core_construction", "deep:content_design:cover_title:F1"])
        );
        let remaining = Withdrawals::current(&second, Some(&withdrawn))
            .unwrap()
            .after_research(["core_construction"]);
        let (partial, ready) = projection_payload(
            &second,
            &statements(&["core_construction"]),
            "construction",
            &Plan::default(),
            true,
            remaining,
        );
        assert!(!ready);
        assert_eq!(partial["gap_codes"], json!(["source_withdrawn"]));
        let mut plan = Plan::default();
        plan.questions.push(super::super::recipe::cover_question());
        let keys = ["core_construction", "deep:content_design:cover_title:F1"];
        let resolved = Withdrawals::current(&partial, Some(&second))
            .unwrap()
            .after_research([keys[1]]);
        let (visual, ready) = projection_payload(
            &partial,
            &statements(&keys),
            "construction",
            &plan,
            true,
            resolved,
        );
        assert!(!ready);
        assert_eq!(
            visual["gap_codes"],
            json!(["insufficient_evidence", "source_withdrawn"])
        );
        let unknown = json!({"slot":"construction","fragments":[{"fragment_key":"core_construction"}],"gap_codes":["source_withdrawn"]});
        assert!(Withdrawals::current(&unknown, None).is_none());
    }
}

#[cfg(test)]
#[test]
fn need_publication_distinguishes_text_completion_visual_work_and_withdrawal() {
    let mut plan = Plan::default();
    plan.missing_image = true;
    let gap = json!({"gap_codes":["missing_image"]});
    let visual = Publication::for_projection("construction", true, false, &gap, &plan);
    assert_eq!(plan.status(visual), ("waiting", Some("missing_image")));
    assert_eq!(
        plan.publication_detail(visual)["text_satisfied_visual_pending"],
        true
    );
    let not_proven = Publication::for_projection("construction", false, false, &gap, &plan);
    assert!(
        plan.publication_detail(not_proven)
            .get("text_satisfied_visual_pending")
            .is_none()
    );
    let withdrawn = Publication::for_projection(
        "construction",
        true,
        false,
        &json!({"gap_codes":["source_withdrawn"]}),
        &plan,
    );
    assert_eq!(
        plan.status(withdrawn),
        ("waiting", Some("source_withdrawn"))
    );
    assert!(
        plan.publication_detail(withdrawn)
            .get("text_satisfied_visual_pending")
            .is_none()
    );
    let cover = super::recipe::cover_question();
    plan.questions.push(cover.clone());
    plan.wait_for(&cover, "ai_prior_dispatch_unresolved");
    assert_eq!(
        plan.status(visual),
        ("waiting", Some("ai_prior_dispatch_unresolved"))
    );
    assert!(
        plan.publication_detail(visual)
            .get("text_satisfied_visual_pending")
            .is_none()
    );
    let expression = Publication::for_projection("expression", true, false, &gap, &plan);
    assert_eq!(plan.status(expression), ("reused", None));
}
