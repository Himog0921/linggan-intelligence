use crate::{
    ai_foundation::{comment_understanding as old, content_understanding::shared_supply},
    comment_cleaning::CleanComment,
    comment_study_source::{StudySourceRole, context::read_parents},
    content_understanding::Snapshot,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

macro_rules! with_offline_comment_receipt {
    ($path:literal) => {
        concat!(
            "WITH verified_offline_comment_receipt AS NOT MATERIALIZED (",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/insights/research/schedule/comment_offline_receipt.sql"
            )),
            ") ",
            include_str!($path),
        )
    };
}
pub(in crate::insights::research) use with_offline_comment_receipt;

pub(in crate::insights::research) struct Current<'a> {
    pub source: Uuid,
    pub raw: &'a str,
    pub cleaned: &'a CleanComment,
    pub speaker: Option<&'a str>,
    pub confirmed_parent: Option<&'a str>,
    pub parent_text: Option<&'a str>,
    pub parent_source: Option<Uuid>,
    pub is_reply: bool,
}

pub(in crate::insights::research) struct Legacy {
    pub state: &'static str,
    pub reason: &'static str,
    pub detail: Value,
    pub request: Uuid,
    pub command: Uuid,
    pub batch: Uuid,
    pub item: Uuid,
    pub input_fingerprint: String,
    pub accepted: Option<Uuid>,
    pub result: Option<Value>,
}

/// Use the same qualification as P11 and relocate the accepted spans against
/// the current observation before handing a result to the asset consumer.
pub(in crate::insights::research) async fn find_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: Uuid,
    key: &str,
    current: Current<'_>,
) -> sqlx::Result<Option<Legacy>> {
    let candidates = sqlx::query(with_offline_comment_receipt!("comment_legacy.sql"))
        .bind(domain)
        .bind(work)
        .bind(key)
        .bind(current.source)
        // Anonymous observations can keep their own result, but cannot establish
        // the same speaker for a different physical observation.
        .bind(current.speaker.is_some())
        .fetch_all(&mut **tx)
        .await?;
    if candidates.is_empty() {
        return Ok(None);
    }
    let packet = match shared_supply::packet(tx, domain, work).await {
        Ok(packet) => packet,
        Err(crate::ai_foundation::store::FoundationError::Database(error)) => return Err(error),
        Err(_) => None,
    };
    let mut fallback = None;
    let mut offline = OfflineCandidates::default();
    for row in candidates {
        let request: Uuid = row.try_get("request_ref")?;
        let source: Uuid = row.try_get("source_ref")?;
        let l1: Uuid = row.try_get("l1_request_ref")?;
        let position: i32 = row.try_get("position")?;
        let legacy_parent: Option<&str> = row.try_get("legacy_parent")?;
        let provenance: Option<Value> = row.try_get("offline_provenance")?;
        let mut evidence = Legacy {
            state: "handed_off",
            reason: "legacy_result_unverified",
            detail: json!({"request_ref":request,"unit_ref":row.try_get::<Uuid,_>("unit_ref")?,
                "position":position,"target_alias":format!("t{position}"),"core_request_ref":l1}),
            request,
            command: row.try_get("command_ref")?,
            batch: row.try_get("batch_ref")?,
            item: row.try_get("item_ref")?,
            input_fingerprint: row.try_get("input_fingerprint")?,
            accepted: None,
            result: None,
        };
        if let Some(provenance) = provenance {
            evidence.detail["offline_provenance"] = provenance;
        }
        let is_offline = evidence.detail["offline_provenance"].is_object();
        let manifest: Value = row.try_get("core_manifest")?;
        if !packet
            .as_ref()
            .is_some_and(|packet| current_core_material(&manifest, &packet.snapshot))
        {
            remember(&mut fallback, evidence);
            continue;
        }
        let cutoff: &str = row.try_get("cutoff")?;
        let target =
            old::read_target_in(tx, domain, work, source, StudySourceRole::Primary, cutoff).await?;
        let Ok(target) = target else {
            remember(&mut fallback, evidence);
            continue;
        };
        if target.input_hash() != row.try_get::<String, _>("input_hash")?
            || target.fingerprint(l1) != evidence.input_fingerprint
            || target.raw_text != current.raw
            || target.cleaned.text != current.cleaned.text
            || target.author_external_id.as_deref() != current.speaker
            || !compatible_parent(&target.parent, legacy_parent, &current)
        {
            remember(&mut fallback, evidence);
            continue;
        }

        if !same_parent_source(tx, work, cutoff, &current).await? {
            remember(&mut fallback, evidence);
            continue;
        }

        let evidence = classify_result(&row, evidence, &target, &current)?;
        if evidence.state == "reused" {
            if is_offline {
                offline.record(evidence);
                continue;
            }
            return Ok(Some(evidence));
        }
        remember(&mut fallback, evidence);
    }
    Ok(offline.finish(fallback))
}

#[derive(Default)]
struct OfflineCandidates {
    verified: Option<Legacy>,
    conflict: bool,
}

impl OfflineCandidates {
    fn record(&mut self, candidate: Legacy) {
        if let Some(previous) = self.verified.as_ref() {
            self.conflict |= previous.result != candidate.result;
        } else {
            self.verified = Some(candidate);
        }
    }

    fn finish(self, fallback: Option<Legacy>) -> Option<Legacy> {
        if fallback
            .as_ref()
            .is_some_and(|old| matches!(old.reason, "legacy_dispatch_unknown" | "legacy_in_flight"))
        {
            return fallback;
        }
        let Some(mut candidate) = self.verified else {
            return fallback;
        };
        if self.conflict {
            candidate.reason = "legacy_offline_result_conflict";
            candidate.state = "waiting";
            candidate.accepted = None;
            candidate.result = None;
            candidate.detail.as_object_mut()?.remove("outcome");
        }
        Some(candidate)
    }
}

fn remember(slot: &mut Option<Legacy>, candidate: Legacy) {
    let priority = |item: &Legacy| match item.reason {
        "legacy_dispatch_unknown" => 4,
        "legacy_in_flight" => 3,
        "legacy_needs_context" => 2,
        "legacy_execution_failed" => 1,
        _ => 0,
    };
    if slot
        .as_ref()
        .is_none_or(|saved| priority(saved) < priority(&candidate))
    {
        *slot = Some(candidate);
    }
}

fn classify_result(
    row: &PgRow,
    mut evidence: Legacy,
    target: &old::Target,
    current: &Current<'_>,
) -> sqlx::Result<Legacy> {
    let result: Option<Value> = row.try_get("result")?;
    if let Some(result) = result {
        let offline_provenance = evidence.detail["offline_provenance"].is_object();
        if (offline_provenance || row.try_get::<bool, _>("proven_result")?)
            && let Some(result) = relocate(result, target, current, current.source)
        {
            let waiting = result["outcome"] == "needs_context";
            evidence.state = if waiting { "waiting" } else { "reused" };
            evidence.reason = if waiting {
                "legacy_needs_context"
            } else if offline_provenance {
                "legacy_offline_result_verified"
            } else {
                "legacy_result_verified"
            };
            evidence.detail["outcome"] = result["outcome"].clone();
            evidence.detail["reason_code"] = result["reasonCode"].clone();
            evidence.detail["invocation_ref"] = json!(row.try_get::<Uuid, _>("invocation_ref")?);
            evidence.accepted = Some(evidence.request);
            evidence.result = Some(result);
            return Ok(evidence);
        }
    } else if row.try_get::<bool, _>("dispatch_unknown")? {
        evidence.state = "waiting";
        evidence.reason = "legacy_dispatch_unknown";
        return Ok(evidence);
    } else if matches!(row.try_get::<&str, _>("item_state")?, "pending" | "running") {
        evidence.state = "joined";
        evidence.reason = "legacy_in_flight";
        return Ok(evidence);
    } else if let Some(failure) =
        row.try_get::<Option<String>, _>("result_failure")?
            .or(row.try_get::<Option<String>, _>("item_failure")?)
    {
        evidence.state = "failed";
        evidence.reason = "legacy_execution_failed";
        evidence.detail["failure_code"] = json!(failure);
    }
    Ok(evidence)
}

async fn same_parent_source(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    cutoff: &str,
    current: &Current<'_>,
) -> sqlx::Result<bool> {
    let Some((parent, source)) = current.confirmed_parent.zip(current.parent_source) else {
        return Ok(current.parent_text.is_none());
    };
    let key = (work, parent.to_owned());
    let old_parents = read_parents(tx, std::slice::from_ref(&key), cutoff).await?;
    let historical = old_parents
        .get(&key)
        .and_then(|parent| parent["sourceRef"].as_str())
        .and_then(|value| value.parse::<Uuid>().ok());
    sqlx::query_scalar::<_, Option<bool>>("SELECT insights_comment_b_same_source($1,$2)")
        .bind(historical)
        .bind(source)
        .fetch_one(&mut **tx)
        .await
        .map(|same| same == Some(true))
}

fn compatible_parent(
    old: &old::ParentContext,
    legacy_parent: Option<&str>,
    current: &Current<'_>,
) -> bool {
    if legacy_parent != current.confirmed_parent {
        return false;
    }
    match old {
        old::ParentContext::None => {
            current.confirmed_parent.is_none()
                && current.parent_text.is_none()
                && (!current.is_reply || current.cleaned.state == "direct")
        }
        old::ParentContext::Unavailable => {
            current.confirmed_parent.is_some() && current.parent_text.is_none()
        }
        old::ParentContext::Available { research_text } => {
            current.confirmed_parent.is_some()
                && current.parent_text == Some(research_text.as_str())
        }
    }
}

fn relocate(
    mut result: Value,
    old: &old::Target,
    current: &Current<'_>,
    current_source: Uuid,
) -> Option<Value> {
    let (contract, outcome) = (result["contract"].clone(), result["outcome"].clone());
    let signals = result.get_mut("signals")?.as_array_mut()?;
    if contract != old::RESULT_CONTRACT || signals.len() > old::MAX_SIGNALS_PER_TARGET {
        return None;
    }
    match outcome.as_str() {
        Some("no_signal" | "needs_context") => return signals.is_empty().then_some(result),
        Some("signals") if !signals.is_empty() => {}
        _ => return None,
    }
    for signal in signals {
        if signal["sourceRef"] != json!(old.source_ref) {
            return None;
        }
        let (start, end) = signal["evidenceSpan"]["start"]
            .as_u64()
            .zip(signal["evidenceSpan"]["end"].as_u64())?;
        let quote: String = old
            .cleaned
            .text
            .chars()
            .zip(&old.cleaned.offsets)
            .filter(|(_, (from, to))| start <= *from as u64 && *to as u64 <= end)
            .map(|(ch, _)| ch)
            .collect();
        let (old_start, old_end, _) = old.cleaned.resolve(&quote, &old.raw_text).ok()?;
        if (old_start as u64, old_end as u64) != (start, end) {
            return None;
        }
        let (start, end, _) = current.cleaned.resolve(&quote, current.raw).ok()?;
        signal["sourceRef"] = json!(current_source);
        signal["evidenceSpan"] = json!({"start":start,"end":end});
    }
    Some(result)
}

/// A recaptured source receives a new local citation ID. Only the fragment's
/// own pointer may move. Parent references, layout and every other field stay exact.
fn same_structure(
    old: &crate::content_understanding::TextSource,
    now: &crate::content_understanding::TextSource,
) -> bool {
    if old.structure == now.structure {
        return true;
    }
    if !matches!(old.kind.as_str(), "title" | "body" | "tags")
        || old.structure["ref"].as_str() != Some(old.citation_id.as_str())
        || now.structure["ref"].as_str() != Some(now.citation_id.as_str())
    {
        return false;
    }
    let mut relocated = old.structure.clone();
    relocated["ref"] = now.structure["ref"].clone();
    relocated == now.structure
}

/// Compare the input of the Core that actually supplied context. Added material
/// and a newer Core identifier leave old context usable while its inputs still
/// match. Changed text, attachment bytes, or their relative order fail closed.
fn current_core_material(manifest: &Value, current: &Snapshot) -> bool {
    let Ok(saved) = serde_json::from_value::<Snapshot>(manifest["snapshot"].clone()) else {
        return false;
    };
    if saved.work_ref != current.work_ref || (saved.texts.is_empty() && saved.images.is_empty()) {
        return false;
    }
    let mut texts = current.texts.iter();
    let text_available = saved.texts.iter().all(|old| {
        texts.any(|now| {
            old.kind == now.kind
                && old.text == now.text
                && old.speaker == now.speaker
                && old.start == now.start
                && same_structure(old, now)
                && old.issues == now.issues
        })
    });
    let mut images = current.images.iter();
    text_available
        && saved
            .images
            .iter()
            .all(|old| images.any(|now| old.blob_sha256 == now.blob_sha256))
}

#[cfg(test)]
#[path = "comment_legacy_tests.rs"]
mod tests;
