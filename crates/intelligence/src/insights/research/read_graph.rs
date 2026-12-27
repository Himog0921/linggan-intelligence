use super::scope::{SourceScope, permits_use};
use super::source::VerifiedSource;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Deserialize)]
pub(super) struct Edge {
    pub fragment_key: String,
    pub group_key: String,
    pub role: String,
    pub use_kind: String,
    pub evidence_ref: Option<Uuid>,
    pub upstream_revision_ref: Option<Uuid>,
}

pub(super) struct Revision {
    pub reference: Uuid,
    pub object_ref: Uuid,
    pub domain: Uuid,
    pub kind: String,
    pub previous: Option<Uuid>,
    pub previous_payload: Option<Value>,
    pub previous_evidence: Vec<Uuid>,
    pub state: String,
    pub reason: Option<String>,
    pub payload: Value,
    pub recorded_at: String,
    pub slot: Option<String>,
    current: bool,
    policy_enabled: bool,
    purpose: Option<String>,
    profile_role: Option<String>,
    pub edges: Vec<Edge>,
}

pub(super) async fn revisions(
    conn: &mut PgConnection,
    profile: Uuid,
) -> sqlx::Result<Vec<Revision>> {
    load(conn, Some(profile), &[]).await
}

pub(super) async fn load(
    conn: &mut PgConnection,
    profile: Option<Uuid>,
    roots: &[Uuid],
) -> sqlx::Result<Vec<Revision>> {
    let rows = sqlx::query(include_str!("read_graph.sql"))
        .bind(profile)
        .bind(roots)
        .fetch_all(conn)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(Revision {
                reference: row.try_get("revision_ref")?,
                object_ref: row.try_get("object_ref")?,
                domain: row.try_get("domain_ref")?,
                kind: row.try_get("kind")?,
                previous: row.try_get("previous_revision_ref")?,
                previous_payload: row.try_get("previous_payload")?,
                previous_evidence: row
                    .try_get::<sqlx::types::Json<_>, _>("previous_evidence")?
                    .0,
                state: row.try_get("state")?,
                reason: row.try_get("reason_code")?,
                payload: row.try_get("payload")?,
                recorded_at: row.try_get("recorded_at")?,
                slot: row.try_get("slot")?,
                current: row.try_get("is_current")?,
                policy_enabled: row.try_get("policy_enabled")?,
                purpose: row.try_get("purpose")?,
                profile_role: row.try_get("profile_role")?,
                edges: row.try_get::<sqlx::types::Json<_>, _>("dependencies")?.0,
            })
        })
        .collect()
}

pub(super) struct Evidence {
    pub source: VerifiedSource,
    pub scope: SourceScope,
    pub domain: Uuid,
    pub profile: Option<Uuid>,
    pub details: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Contribution {
    pub evidence: Uuid,
    pub role: String,
    pub label: &'static str,
}

impl Contribution {
    pub fn evidence_refs(all: &BTreeSet<Self>) -> Vec<Uuid> {
        all.iter()
            .map(|c| c.evidence)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

pub(super) struct Graph<'a> {
    pub domain: Uuid,
    pub scope: &'a SourceScope,
    pub revisions: BTreeMap<Uuid, &'a Revision>,
    pub evidence: &'a BTreeMap<Uuid, Evidence>,
    pub domains: &'a [Uuid],
}

impl Graph<'_> {
    pub fn proof(
        &self,
        revision: &Revision,
        fragment: &str,
        expression: bool,
    ) -> BTreeSet<Contribution> {
        self.proof_in(revision, fragment, expression, &mut BTreeSet::new())
    }

    fn proof_in(
        &self,
        revision: &Revision,
        fragment: &str,
        expression: bool,
        active: &mut BTreeSet<Uuid>,
    ) -> BTreeSet<Contribution> {
        self.proof_groups_in(revision, fragment, expression, active, false)
            .into_values()
            .flatten()
            .collect()
    }

    pub fn proven_groups<'a>(
        &self,
        revision: &'a Revision,
        fragment: &str,
        expression: bool,
    ) -> BTreeSet<&'a str> {
        self.proof_groups_in(revision, fragment, expression, &mut BTreeSet::new(), false)
            .into_keys()
            .collect()
    }

    /// A member may keep a pinned fragment across shared edits. Only the
    /// root revision can be historical; its dependencies still use live proof.
    pub fn pinned_proof(
        &self,
        revision: &Revision,
        fragment: &str,
        expression: bool,
    ) -> BTreeSet<Contribution> {
        self.proof_groups_in(revision, fragment, expression, &mut BTreeSet::new(), true)
            .into_values()
            .flatten()
            .collect()
    }

    fn proof_groups_in<'a>(
        &self,
        revision: &'a Revision,
        fragment: &str,
        expression: bool,
        active: &mut BTreeSet<Uuid>,
        historical: bool,
    ) -> BTreeMap<&'a str, BTreeSet<Contribution>> {
        if !revision.current && !historical
            || !revision.policy_enabled
            || !matches!(
                revision.purpose.as_deref(),
                Some("operating" | "expression")
            )
            || !self.domains.contains(&revision.domain)
            || !matches!(revision.state.as_str(), "ready" | "partial" | "stale")
            || !active.insert(revision.reference)
        {
            return BTreeMap::new();
        }
        let mut groups: BTreeMap<&str, Vec<&Edge>> = BTreeMap::new();
        for edge in revision
            .edges
            .iter()
            .filter(|edge| edge.fragment_key == fragment)
        {
            groups.entry(&edge.group_key).or_default().push(edge);
        }
        let result = groups
            .into_iter()
            .filter_map(|(key, edges)| {
                let is_support = |edge: &&Edge| {
                    (edge.role == "support" && matches!(edge.use_kind.as_str(), "quote" | "fact"))
                        || (expression
                            && edge.role == "expression"
                            && edge.use_kind == "expression")
                };
                if !edges.iter().any(is_support) {
                    return None;
                }
                let mut available = BTreeSet::new();
                for edge in edges {
                    let verified = self.edge_sources(revision, edge, expression, active);
                    if verified.is_empty() {
                        return None;
                    }
                    available.extend(verified);
                }
                Some((key, available))
            })
            .collect();
        active.remove(&revision.reference);
        result
    }

    pub fn all_sources_visible(&self, revision: &Revision, expression: bool) -> bool {
        !revision.edges.is_empty()
            && revision.edges.iter().all(|edge| {
                !self
                    .edge_sources(revision, edge, expression, &mut BTreeSet::new())
                    .is_empty()
            })
    }

    fn edge_sources(
        &self,
        revision: &Revision,
        edge: &Edge,
        expression: bool,
        active: &mut BTreeSet<Uuid>,
    ) -> BTreeSet<Contribution> {
        let is_expression = edge.role == "expression" || edge.use_kind == "expression";
        if !expression && is_expression {
            return BTreeSet::new();
        }
        let mut contributions = BTreeSet::new();
        if let Some(id) = edge.evidence_ref {
            contributions.insert(edge_contribution(edge, id));
        } else if let Some(upstream) = edge
            .upstream_revision_ref
            .and_then(|id| self.revisions.get(&id))
        {
            // The edge names a whole revision. All of its declared statements
            // must still be supported before that revision can support another.
            let mut fragments: BTreeSet<_> = upstream
                .edges
                .iter()
                .map(|e| e.fragment_key.as_str())
                .collect();
            fragments.extend(payload_fragments(&upstream.payload).map(|fragment| fragment.key));
            if upstream.kind == "task" {
                fragments.insert(core_key(upstream));
            }
            let upstream_expression = upstream.purpose.as_deref() == Some("expression")
                || upstream.profile_role.as_deref() == Some("reference");
            if upstream_expression && !is_expression {
                return BTreeSet::new();
            }
            for fragment in fragments {
                let proof = self.proof_in(
                    upstream,
                    fragment,
                    upstream_expression || expression,
                    active,
                );
                if proof.is_empty() {
                    return BTreeSet::new();
                }
                contributions.extend(proof.into_iter().map(|item| {
                    let outer = edge_contribution(edge, item.evidence);
                    if is_positive_role(&outer.role) && !is_positive_role(&item.role) {
                        item
                    } else {
                        outer
                    }
                }));
            }
        }
        for contribution in &contributions {
            let Some(source) = self.evidence.get(&contribution.evidence) else {
                return BTreeSet::new();
            };
            let same_profile_scope = revision.slot.is_some() && revision.domain == self.domain;
            let owning_scope = SourceScope {
                purpose: revision.purpose.clone(),
                role: revision
                    .profile_role
                    .clone()
                    .unwrap_or_else(|| source.scope.role.clone()),
                read_enabled: revision.policy_enabled,
            };
            let target = if same_profile_scope {
                self.scope
            } else {
                &owning_scope
            };
            if !permits_use(
                revision.domain,
                target,
                source.domain,
                &source.scope,
                &edge.use_kind,
                &edge.role,
            ) {
                return BTreeSet::new();
            }
        }
        contributions
    }
}

fn edge_contribution(edge: &Edge, evidence: Uuid) -> Contribution {
    let role = match (edge.role.as_str(), edge.use_kind.as_str()) {
        ("support", use_kind @ ("limit" | "context" | "expression")) => use_kind,
        (role, _) => role,
    };
    let label = match role {
        "limit" => "适用限制",
        "counter" => "反例",
        "context" => "必要语境",
        "expression" => "表达参照",
        _ if edge.use_kind == "quote" => "原话依据",
        _ => "事实依据",
    };
    Contribution {
        evidence,
        role: role.to_owned(),
        label,
    }
}

fn is_positive_role(role: &str) -> bool {
    matches!(role, "support" | "expression")
}

pub(super) fn core_key(revision: &Revision) -> &str {
    revision.payload["fragment_key"].as_str().unwrap_or("task")
}

pub(super) struct Fragment<'a> {
    pub key: &'a str,
    pub claim_kind: &'a str,
    pub text: &'a str,
    asset: Option<&'a Value>,
}

impl Fragment<'_> {
    pub fn project(&self, proof: &BTreeSet<Contribution>) -> Value {
        let label = proof
            .iter()
            .find(|edge| matches!(edge.role.as_str(), "support" | "expression"))
            .map_or("依据", |edge| edge.label);
        let mut result = json!({
            "fragment_key":self.key,"claim_kind":self.claim_kind,"text":self.text,
            "evidence_refs":Contribution::evidence_refs(proof),"use_label":label
        });
        if let Some(asset) = self.asset {
            result["expression_asset"] = super::expression::public(asset);
        }
        result
    }
}

pub(super) fn payload_fragments(payload: &Value) -> impl Iterator<Item = Fragment<'_>> {
    payload["fragments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|fragment| {
            let key = fragment["fragment_key"].as_str()?;
            let claim_kind = fragment["claim_kind"].as_str()?;
            let text = fragment["text"]
                .as_str()
                .filter(|text| !text.trim().is_empty())?;
            Some(Fragment {
                key,
                claim_kind,
                asset: fragment.get("expression_asset"),
                text,
            })
        })
}
