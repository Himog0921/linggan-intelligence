use crate::{
    ai_foundation::{comment_understanding as old, content_understanding::shared_supply},
    comment_cleaning::CleanComment,
    comment_study_source::StudySourceRole,
    content_understanding::Snapshot,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

use super::Change;

pub(super) struct Current<'a> {
    pub raw: &'a str,
    pub cleaned: &'a CleanComment,
    pub speaker: Option<&'a str>,
    pub confirmed_parent: Option<&'a str>,
    pub parent_text: Option<&'a str>,
    pub is_reply: bool,
}

pub(super) struct Legacy {
    pub state: &'static str,
    pub reason: &'static str,
    pub detail: Value,
    pub request: Uuid,
    pub command: Uuid,
    pub batch: Uuid,
    pub item: Uuid,
    pub input_fingerprint: String,
    pub accepted: Option<Uuid>,
}

pub(super) async fn find(
    tx: &mut Transaction<'_, Postgres>,
    change: &Change,
    current: Current<'_>,
) -> sqlx::Result<Option<Legacy>> {
    let candidates = sqlx::query(include_str!("comment_legacy.sql"))
        .bind(change.domain)
        .bind(change.work)
        .bind(&change.target)
        .fetch_all(&mut **tx)
        .await?;
    if candidates.is_empty() {
        return Ok(None);
    }
    let packet = match shared_supply::packet(tx, change.domain, change.work).await {
        Ok(packet) => packet,
        Err(crate::ai_foundation::store::FoundationError::Database(error)) => return Err(error),
        Err(_) => None,
    };
    let mut fallback = None;
    for row in candidates {
        let request: Uuid = row.try_get("request_ref")?;
        let source: Uuid = row.try_get("source_ref")?;
        let l1: Uuid = row.try_get("l1_request_ref")?;
        let position: i32 = row.try_get("position")?;
        let legacy_parent: Option<&str> = row.try_get("legacy_parent")?;
        let evidence = Legacy {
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
        };
        let manifest: Value = row.try_get("core_manifest")?;
        if !packet
            .as_ref()
            .is_some_and(|packet| current_core_material(&manifest, &packet.snapshot))
        {
            remember(&mut fallback, evidence);
            continue;
        }
        let target = old::read_target_in(
            tx,
            change.domain,
            change.work,
            source,
            StudySourceRole::Primary,
            row.try_get::<&str, _>("cutoff")?,
        )
        .await?;
        let Ok(target) = target else {
            remember(&mut fallback, evidence);
            continue;
        };
        if target.input_hash() != row.try_get::<String, _>("input_hash")?
            || target.fingerprint(l1) != evidence.input_fingerprint
            || target.cleaned.text != current.cleaned.text
            || target.author_external_id.as_deref() != current.speaker
            || !compatible_parent(&target.parent, legacy_parent, &current)
        {
            remember(&mut fallback, evidence);
            continue;
        }

        let evidence = classify_result(&row, evidence, &target, &current)?;
        if evidence.state == "reused" {
            return Ok(Some(evidence));
        }
        remember(&mut fallback, evidence);
    }
    Ok(fallback)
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
        if row.try_get("proven_result")? && accepted_spans(&result, target, current) {
            let waiting = result["outcome"] == "needs_context";
            evidence.state = if waiting { "waiting" } else { "reused" };
            evidence.reason = if waiting {
                "legacy_needs_context"
            } else {
                "legacy_result_verified"
            };
            evidence.detail["outcome"] = result["outcome"].clone();
            evidence.detail["reason_code"] = result["reasonCode"].clone();
            evidence.detail["invocation_ref"] = json!(row.try_get::<Uuid, _>("invocation_ref")?);
            evidence.accepted = Some(evidence.request);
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

fn compatible_parent(
    old: &old::ParentContext,
    legacy_parent: Option<&str>,
    current: &Current<'_>,
) -> bool {
    if legacy_parent != current.confirmed_parent {
        return false;
    }
    match old {
        old::ParentContext::None => !current.is_reply,
        old::ParentContext::Unavailable => {
            current.confirmed_parent.is_some() && current.parent_text.is_none()
        }
        old::ParentContext::Available { research_text } => {
            current.confirmed_parent.is_some()
                && current.parent_text == Some(research_text.as_str())
        }
    }
}

fn accepted_spans(result: &Value, old: &old::Target, current: &Current<'_>) -> bool {
    let Some(signals) = result["signals"].as_array() else {
        return false;
    };
    if result["contract"] != old::RESULT_CONTRACT || signals.len() > old::MAX_SIGNALS_PER_TARGET {
        return false;
    }
    match result["outcome"].as_str() {
        Some("no_signal" | "needs_context") => return signals.is_empty(),
        Some("signals") if !signals.is_empty() => {}
        _ => return false,
    }
    signals.iter().all(|signal| {
        if signal["sourceRef"] != json!(old.source_ref) {
            return false;
        }
        let Some((start, end)) = signal["evidenceSpan"]["start"]
            .as_u64()
            .zip(signal["evidenceSpan"]["end"].as_u64())
        else {
            return false;
        };
        let quote: String = old
            .cleaned
            .text
            .chars()
            .zip(&old.cleaned.offsets)
            .filter(|(_, (from, to))| start <= *from as u64 && *to as u64 <= end)
            .map(|(ch, _)| ch)
            .collect();
        old.cleaned
            .resolve(&quote, &old.raw_text)
            .is_ok_and(|(from, to, _)| from as u64 == start && to as u64 == end)
            && current.cleaned.resolve(&quote, current.raw).is_ok()
    })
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
                && old.structure == now.structure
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
