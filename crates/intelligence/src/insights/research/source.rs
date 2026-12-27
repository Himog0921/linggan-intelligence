//! Revalidate an exact authorized observation and locator. Keep source keys and raw
//! bodies inside the service. The separately authorized evidence route gets the slice.
use crate::{comment_cleaning::clean, research_text::content_hash};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

use super::scope;

#[derive(Clone, Debug)]
pub struct SourceSpec {
    pub source_domain_ref: Uuid,
    pub content_public_ref: Uuid,
    pub kind: String,
    pub stable_key: String,
    pub source_ref: Uuid,
    pub source_version: String,
    pub raw_digest: String,
    pub locator: Value,
}

pub(super) struct VerifiedSource {
    pub observed_at: String,
    pub occurred_at: Option<String>,
    pub text: Option<Value>,
    pub image: Option<Value>,
    pub context: Option<Value>,
    pub comment: Option<CommentIdentity>,
}

pub(super) struct CommentIdentity {
    pub parent_excerpt: Option<String>,
    pub content_public_ref: Uuid,
    pub stable_key: String,
    pub speaker_key: Option<String>,
    pub confirmed_target_key: Option<String>,
    pub context_version: Option<String>,
}

pub fn observation_version(kind: &str, source_ref: Uuid, raw_digest: &str) -> String {
    content_hash(
        &json!([
            "insights-source-observation.v1",
            kind,
            source_ref,
            raw_digest
        ])
        .to_string(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextLocator {
    start: usize,
    end: usize,
    quote_digest: String,
    source_table: Option<String>,
    context_version: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImageLocator {
    region: Option<Region>,
    #[serde(default)]
    require_readable: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Region {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub(super) async fn recheck(
    conn: &mut PgConnection,
    source: &SourceSpec,
) -> sqlx::Result<Option<VerifiedSource>> {
    if scope::source_scope(conn, source.source_domain_ref, source.content_public_ref)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    recheck_current(conn, source).await
}

pub(super) async fn recheck_current(
    conn: &mut PgConnection,
    source: &SourceSpec,
) -> sqlx::Result<Option<VerifiedSource>> {
    if source.source_version
        != observation_version(&source.kind, source.source_ref, &source.raw_digest)
    {
        return Ok(None);
    }
    if source.kind == "image" {
        return image(conn, source).await;
    }
    let Ok(locator) = serde_json::from_value::<TextLocator>(source.locator.clone()) else {
        return Ok(None);
    };
    let record = match source.kind.as_str() {
        "title" | "body"
            if source.stable_key == source.kind && locator.context_version.is_none() =>
        {
            let source_table = locator.source_table.as_deref().unwrap_or("content_detail");
            let record = sqlx::query(include_str!("source_text.sql"))
                .bind(source.content_public_ref)
                .bind(source.source_ref)
                .bind(&source.kind)
                .bind(source_table)
                .fetch_optional(conn)
                .await?;
            record.as_ref().map(TextSource::from_row).transpose()?
        }
        "comment" if locator.source_table.is_none() => comment(conn, source, &locator).await?,
        _ => return Ok(None),
    };
    let Some(record) = record.filter(|row| content_hash(&row.raw) == source.raw_digest) else {
        return Ok(None);
    };
    Ok(
        locate(&record.raw, &locator).map(|(before, quote, after)| VerifiedSource {
            observed_at: record.observed_at,
            occurred_at: record.occurred_at,
            text: Some(json!({
                "field":source.kind, "start":locator.start, "end":locator.end,
                "before":before,"quote":quote,"after":after
            })),
            image: None,
            context: record.context,
            comment: record.comment,
        }),
    )
}

struct TextSource {
    raw: String,
    observed_at: String,
    occurred_at: Option<String>,
    context: Option<Value>,
    comment: Option<CommentIdentity>,
}

impl TextSource {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            raw: row.try_get("raw_text")?,
            observed_at: row.try_get("observed_at")?,
            occurred_at: row.try_get("occurred_at")?,
            context: None,
            comment: None,
        })
    }
}

async fn comment(
    conn: &mut PgConnection,
    source: &SourceSpec,
    locator: &TextLocator,
) -> sqlx::Result<Option<TextSource>> {
    let row = sqlx::query(include_str!("source_comment.sql"))
        .bind(source.content_public_ref)
        .bind(source.source_ref)
        .bind(&source.stable_key)
        .fetch_optional(conn)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut observation = TextSource::from_row(&row)?;
    if observation.raw.contains(['█', '�']) {
        return Ok(None);
    }
    let target: Option<String> = row.try_get("target_id")?;
    let parent: Option<String> = row.try_get("parent_text")?;
    let parent = parent.filter(|text| {
        !text.contains(['█', '�']) && matches!(clean(text).state.as_str(), "direct" | "context")
    });
    let speaker: Option<String> = row.try_get("speaker")?;
    let parent_speaker: Option<String> = row.try_get("parent_speaker")?;
    let current_context = parent.as_ref().zip(target.as_ref()).map(|(raw, target)| {
        context_version(target, raw, parent_speaker.as_deref().unwrap_or_default())
    });
    let cleaned = clean(&observation.raw);
    if !matches!(cleaned.state.as_str(), "direct" | "context")
        || locator
            .context_version
            .as_ref()
            .is_some_and(|expected| current_context.as_ref() != Some(expected))
        || (cleaned.state == "context" && locator.context_version.is_none())
    {
        return Ok(None);
    }
    let is_reply: bool = row.try_get("is_reply")?;
    let state = match (is_reply, &target, parent.is_some()) {
        (false, _, _) => "root",
        (true, None, _) => "thread_only",
        (true, Some(_), true) => "direct",
        (true, Some(_), false) => "waiting",
    };
    let speaker_relation = match speaker
        .as_ref()
        .zip(parent_speaker.as_ref())
        .filter(|_| state == "direct")
    {
        Some((speaker, other)) if speaker == other => "same",
        Some(_) => "different",
        None => "unknown",
    };
    let identity = CommentIdentity {
        parent_excerpt: parent
            .filter(|_| locator.context_version.is_some())
            .map(|raw| raw.chars().take(120).collect()),
        content_public_ref: source.content_public_ref,
        stable_key: source.stable_key.clone(),
        speaker_key: speaker
            .map(|speaker| content_hash(&json!([source.content_public_ref, speaker]).to_string())),
        confirmed_target_key: target.filter(|_| state == "direct"),
        context_version: current_context,
    };
    observation.context =
        Some(json!({"state":state,"speaker_relation":speaker_relation,"event_relation":"unknown"}));
    observation.comment = Some(identity);
    Ok(Some(observation))
}

pub fn context_version(target_key: &str, raw: &str, speaker_key: &str) -> String {
    content_hash(&json!(["insights-direct-context.v1", target_key, raw, speaker_key]).to_string())
}

async fn image(
    conn: &mut PgConnection,
    source: &SourceSpec,
) -> sqlx::Result<Option<VerifiedSource>> {
    let Ok(locator) = serde_json::from_value::<ImageLocator>(source.locator.clone()) else {
        return Ok(None);
    };
    if locator.region.as_ref().is_some_and(|r| {
        r.x < 0.0
            || r.y < 0.0
            || r.width <= 0.0
            || r.height <= 0.0
            || r.x + r.width > 1.0
            || r.y + r.height > 1.0
    }) {
        return Ok(None);
    }
    let row = sqlx::query(
        r#"SELECT i.materialization_ref,b.storage_key,b.byte_size,
             CASE WHEN i.purpose='cover' THEN current.producer_ordinal ELSE i.display_ordinal END AS position,
             to_char(coalesce(linggan_material_observed_at(obs.observed_at),p.accepted_at) AT TIME ZONE 'UTC',
                     'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_at
         FROM insights_image i
         JOIN linggan_material_media_origin current ON current.slot_key=i.slot_key
              AND current.source_generation=i.source_generation
         JOIN linggan_media_observation obs USING(observation_ref)
         JOIN linggan_runtime_capture_package p ON p.package_ref=current.package_ref
         JOIN linggan_media_blob b ON b.sha256=i.blob_sha256
         JOIN linggan_media_materialization original_asset ON original_asset.materialization_ref=$2
              AND original_asset.blob_sha256=i.blob_sha256
         JOIN linggan_media_download_attempt original_attempt ON original_attempt.download_attempt_ref=original_asset.download_attempt_ref
         JOIN linggan_material_media_origin original ON original.observation_ref=original_attempt.media_observation_ref
              AND original.content_public_ref=i.content_public_ref AND original.slot_key=i.slot_key
              AND original.purpose=i.purpose
         WHERE i.content_public_ref=$1 AND i.slot_key=$3
          AND i.blob_sha256=$4 AND (i.purpose='cover' OR i.display_ordinal>0)
          AND CASE WHEN i.purpose='cover' THEN original.producer_ordinal=current.producer_ordinal
                   ELSE original.display_ordinal=i.display_ordinal END
          AND NOT EXISTS(SELECT FROM linggan_current_material_media_disposition d
              WHERE d.materialization_ref=$2 AND d.state='WITHDRAWN_OR_RESTRICTED')
          AND NOT EXISTS(SELECT FROM linggan_material_media_origin o
              JOIN linggan_runtime_record_disposition a USING(package_ref,record_ordinal)
              WHERE o.content_public_ref=i.content_public_ref AND o.slot_key=i.slot_key
               AND o.source_generation>i.source_generation AND a.disposition='accepted_for_media_identity')"#,
    )
    .bind(source.content_public_ref)
    .bind(source.source_ref)
    .bind(&source.stable_key)
    .bind(&source.raw_digest)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    if locator.require_readable
        && !linggan_evidence::research_dossier::local_media_readable(
            Some(row.try_get("storage_key")?),
            Some(row.try_get("byte_size")?),
        )
    {
        return Ok(None);
    }
    Ok(Some(VerifiedSource {
        observed_at: row.try_get("observed_at")?,
        occurred_at: None,
        text: None,
        image: Some(json!({
            "materialization_ref":row.try_get::<Uuid,_>("materialization_ref")?,
            "position":row.try_get::<i32,_>("position")?,
            "region":source.locator["region"],
        })),
        context: None,
        comment: None,
    }))
}

fn locate<'a>(raw: &'a str, locator: &TextLocator) -> Option<(&'a str, &'a str, &'a str)> {
    if locator.start >= locator.end {
        return None;
    }
    let mut offsets = raw
        .char_indices()
        .map(|(index, _)| index)
        .chain([raw.len()]);
    let start = offsets.nth(locator.start)?;
    let end = offsets.nth(locator.end - locator.start - 1)?;
    let quote = raw.get(start..end)?;
    if quote.trim().is_empty() || content_hash(quote) != locator.quote_digest {
        return None;
    }
    // This keeps a small, bounded window of the same authorized observation.
    let before = &raw[..start];
    let left = before
        .char_indices()
        .rev()
        .nth(47)
        .map_or(0, |(index, _)| index);
    let after = &raw[end..];
    let right = after
        .char_indices()
        .nth(48)
        .map_or(after.len(), |(index, _)| index);
    Some((&before[left..], quote, &after[..right]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_and_fingerprint_match_original_scalars() {
        let mut locator = TextLocator {
            start: 2,
            end: 4,
            quote_digest: content_hash("先停"),
            source_table: None,
            context_version: None,
        };
        assert_eq!(locate("他🙂先停了", &locator), Some(("他🙂", "先停", "了")));
        assert_eq!(locate("他🙂先走了", &locator), None);
        locator.end = 50;
        assert_eq!(locate("他🙂先停了", &locator), None);
    }
}
