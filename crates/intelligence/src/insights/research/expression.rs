//! Typed boundary for reusable expressions. Public research does not expose
//! internal producer identifiers or internal input references.
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset<'a> {
    asset_kind: &'a str,
    observation: &'a str,
    operation: Option<&'a str>,
    steps: Vec<&'a str>,
    preserve: Option<&'a str>,
    replace: Option<&'a str>,
    avoid_when: Option<&'a str>,
    when_to_use: Option<&'a str>,
    method_ref: Option<&'a str>,
    origin_kind: &'a str,
    producer_ref: Option<Uuid>,
    basis_ref: Option<Uuid>,
    finding_ref: Option<&'a str>,
    basis_findings: Vec<&'a str>,
    extractor_version: &'a str,
    slot_candidates: Vec<&'a str>,
    use_scope: &'a str,
    limitations: Vec<&'a str>,
}

pub(super) fn valid(item: &Value) -> bool {
    let Some(raw) = item.get("expression_asset") else {
        return true;
    };
    let Ok(asset) = Asset::deserialize(raw) else {
        return false;
    };
    if !matches!(
        asset.asset_kind,
        "title" | "cover" | "cover_title" | "opening" | "structure" | "wording" | "ending"
    ) || asset.observation.trim().is_empty()
        || asset.use_scope != "expression"
        || asset.extractor_version.trim().is_empty()
        || asset.slot_candidates.is_empty()
        || asset.slot_candidates.iter().any(|slot| {
            !matches!(
                *slot,
                "title" | "visual" | "opening" | "body" | "contrast" | "ending" | "reference"
            )
        })
        || asset
            .steps
            .iter()
            .chain(&asset.limitations)
            .chain(&asset.basis_findings)
            .any(|s| s.trim().is_empty())
    {
        return false;
    }
    match asset.origin_kind {
        "reuse_deep"
            if asset.producer_ref.is_some()
                && asset.basis_ref.is_some()
                && asset.finding_ref.is_some_and(|id| !id.trim().is_empty()) =>
        {
            ()
        }
        "local_projection"
            if asset.producer_ref.is_none()
                && asset.basis_ref.is_none()
                && asset.finding_ref.is_none()
                && asset.basis_findings.is_empty() =>
        {
            ()
        }
        _ => return false,
    }
    if item["claim_kind"] == "editorial_suggestion" {
        !asset.steps.is_empty()
            && [
                asset.operation,
                asset.preserve,
                asset.replace,
                asset.avoid_when,
                asset.when_to_use,
            ]
            .into_iter()
            .all(|s| s.is_some_and(|s| !s.trim().is_empty()))
            && asset.method_ref.is_none_or(|s| !s.trim().is_empty())
    } else {
        asset.operation.is_none() && asset.method_ref.is_none() && asset.steps.is_empty()
    }
}

pub(super) fn public(raw: &Value) -> Value {
    let mut result = raw.clone();
    if let Some(fields) = result.as_object_mut() {
        for name in ["producer_ref", "basis_ref", "finding_ref", "basis_findings"] {
            fields.remove(name);
        }
    }
    result
}
