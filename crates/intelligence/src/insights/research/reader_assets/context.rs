//! Only the comment supports its own claims. Sources used by the historical
//! Core are carried as context edges so a withdrawn context can invalidate the
//! proposition while its independent source quote stays readable.
use super::{discovery::unique_span, publish::Target};
use crate::{
    ai_foundation::comment_understanding::work_context,
    content_understanding::Snapshot,
    insights::research::source::{SourceSpec, context_version, observation_version},
    research_text::content_hash,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(super) async fn legacy_context(
    conn: &mut PgConnection,
    target: &mut Target,
) -> sqlx::Result<Option<Vec<Uuid>>> {
    let Some(receipt) = target.receipt else {
        return Ok(Some(Vec::new()));
    };
    let relation = sqlx::query(include_str!("../source_comment.sql"))
        .bind(target.work)
        .bind(target.source)
        .bind(&target.key)
        .fetch_optional(&mut *conn)
        .await?;
    let Some(relation) = relation else {
        return Ok(None);
    };
    let parent: Option<String> = relation.try_get("target_id")?;
    let parent_text: Option<String> = relation.try_get("parent_text")?;
    let parent_speaker: Option<String> = relation.try_get("parent_speaker")?;
    if let Some((parent, raw)) = parent.zip(parent_text).filter(|(_, raw)| {
        !raw.contains(['█', '�'])
            && matches!(
                crate::comment_cleaning::clean(raw).state.as_str(),
                "direct" | "context"
            )
    }) {
        target.context = Some(context_version(
            &parent,
            &raw,
            parent_speaker.as_deref().unwrap_or_default(),
        ));
    }

    let core: Option<(Value, Value)> = sqlx::query_as(
        "SELECT req.input_manifest,saved.result->'card' FROM linggan_comment_research_unit_target t
         JOIN linggan_comment_research_unit u USING(unit_ref)
         JOIN linggan_content_understanding_request req ON req.request_ref=u.l1_request_ref
         JOIN linggan_content_understanding_saved_core saved ON saved.request_ref=req.request_ref
         WHERE t.request_ref=$1 AND u.domain_ref=$2 AND u.work_ref=$3
           AND saved.result->'card'->>'analysisRef'=req.request_ref::text",
    )
    .bind(receipt.result)
    .bind(target.domain)
    .bind(target.work)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((manifest, card)) = core else {
        return Ok(None);
    };
    let Ok(snapshot) = serde_json::from_value::<Snapshot>(manifest["snapshot"].clone()) else {
        return Ok(None);
    };
    let Some(work_context) = work_context(&card) else {
        return Ok(None);
    };
    if snapshot.work_ref != target.work {
        return Ok(None);
    }

    let mut context_units: BTreeSet<_> = array(&work_context["knowledgeUnits"])
        .iter()
        .map(|unit| unit["id"].as_str())
        .collect();
    context_units.extend(
        array(&card["core"]["summary"]["unitIds"])
            .iter()
            .map(Value::as_str),
    );
    let mut ids = BTreeSet::new();
    for unit in array(&card["core"]["knowledgeUnits"])
        .iter()
        .filter(|unit| context_units.contains(&unit["id"].as_str()))
    {
        let refs = array(&unit["evidenceRefs"]);
        if refs.is_empty() {
            return Ok(None);
        }
        for id in refs {
            let Some(entry) = array(&card["evidence"])
                .iter()
                .find(|item| item["id"] == *id)
            else {
                return Ok(None);
            };
            let Some(source) = spec(conn, target, &snapshot, entry).await? else {
                return Ok(None);
            };
            let Some(evidence) = target.evidence(conn, source).await? else {
                return Ok(None);
            };
            ids.insert(evidence);
        }
    }
    Ok((!ids.is_empty()).then(|| ids.into_iter().collect()))
}

async fn spec(
    conn: &mut PgConnection,
    target: &Target,
    snapshot: &Snapshot,
    entry: &Value,
) -> sqlx::Result<Option<SourceSpec>> {
    if entry["anchorKind"] == "image" {
        let Some(image) = snapshot.images.iter().find(|image| {
            entry["inputCitationId"] == image.citation_id
                && entry["sourceRef"] == json!(image.source_ref)
                && entry["sourceVersion"] == image.source_version
                && entry["blobSha256"] == image.blob_sha256
        }) else {
            return Ok(None);
        };
        let slot: Option<String> = sqlx::query_scalar(
            "SELECT o.slot_key FROM linggan_media_materialization m
             JOIN linggan_media_download_attempt a USING(download_attempt_ref)
             JOIN linggan_material_media_origin o ON o.observation_ref=a.media_observation_ref
             WHERE m.materialization_ref=$1 AND o.content_public_ref=$2 AND m.blob_sha256=$3",
        )
        .bind(image.source_ref)
        .bind(target.work)
        .bind(&image.blob_sha256)
        .fetch_optional(conn)
        .await?;
        return Ok(slot.map(|slot| SourceSpec {
            source_domain_ref: target.domain,
            content_public_ref: target.work,
            kind: "image".into(),
            stable_key: slot,
            source_ref: image.source_ref,
            source_version: observation_version("image", image.source_ref, &image.blob_sha256),
            raw_digest: image.blob_sha256.clone(),
            locator: json!({"require_readable":true}),
        }));
    }
    let Some(text) = snapshot.texts.iter().find(|text| {
        entry["inputCitationId"] == text.citation_id
            && entry["sourceRef"] == json!(text.source_ref)
            && entry["sourceVersion"] == text.source_version
    }) else {
        return Ok(None);
    };
    let Some(quote) = entry["quote"].as_str() else {
        return Ok(None);
    };
    if !matches!(text.kind.as_str(), "title" | "body") {
        return Ok(None);
    }
    for table in ["content_detail", "discovery_finding"] {
        let raw: Option<String> = sqlx::query_scalar(include_str!("../source_text.sql"))
            .bind(target.work)
            .bind(text.source_ref)
            .bind(&text.kind)
            .bind(table)
            .fetch_optional(&mut *conn)
            .await?;
        if let Some(raw) = raw
            && let Some((start, end)) = unique_span(&raw, quote)
        {
            let raw_digest = content_hash(&raw);
            return Ok(Some(SourceSpec {
                source_domain_ref: target.domain,
                content_public_ref: target.work,
                kind: text.kind.clone(),
                stable_key: text.kind.clone(),
                source_ref: text.source_ref,
                source_version: observation_version(&text.kind, text.source_ref, &raw_digest),
                raw_digest,
                locator: json!({
                    "start": start, "end": end, "source_table": table,
                    "quote_digest": content_hash(quote),
                }),
            }));
        }
    }
    Ok(None)
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
