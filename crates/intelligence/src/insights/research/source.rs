//! Revalidate an exact authorized observation and locator. Keep source keys and raw
//! bodies inside the service. The separately authorized evidence route gets the slice.
use crate::{comment_cleaning::clean, content_understanding, research_text::content_hash};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

use super::scope;

#[derive(Clone, Debug, PartialEq, Eq)]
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
    block_ref: Option<String>,
}

impl TextLocator {
    fn matches_kind(&self, kind: &str) -> bool {
        match kind {
            "title" | "body" => self.context_version.is_none() && self.block_ref.is_none(),
            "comment" => self.source_table.is_none() && self.block_ref.is_none(),
            "transcript" => {
                self.source_table.is_none()
                    && self.context_version.is_none()
                    && self.block_ref.is_some()
            }
            _ => false,
        }
    }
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
    if !locator.matches_kind(&source.kind) {
        return Ok(None);
    }
    let record = match source.kind.as_str() {
        "title" | "body" if source.stable_key == source.kind => {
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
        "comment" => comment(conn, source, &locator).await?,
        "transcript" => {
            let Some(block_ref) = &locator.block_ref else {
                return Ok(None);
            };
            let Some(row) = transcript_block(
                conn,
                source.content_public_ref,
                source.source_ref,
                block_ref,
            )
            .await?
            else {
                return Ok(None);
            };
            if row.try_get::<&str, _>("slot_key")? != source.stable_key {
                return Ok(None);
            }
            let mut record = TextSource::from_row(&row)?;
            let time: Option<Value> = row.try_get("block_time")?;
            record.transcript = Some(TranscriptLocation {
                block_position: row.try_get("block_position")?,
                time: time.and_then(|time| {
                    let start = time["startMs"].as_u64()?;
                    let end = time["endMs"].as_u64()?;
                    (start <= end).then_some((start, end))
                }),
            });
            Some(record)
        }
        _ => return Ok(None),
    };
    let Some(record) = record.filter(|row| content_hash(&row.raw) == source.raw_digest) else {
        return Ok(None);
    };
    Ok(locate(&record.raw, &locator).map(|(before, quote, after)| {
        let mut text = json!({
            "field":source.kind, "start":locator.start, "end":locator.end,
            "before":before,"quote":quote,"after":after
        });
        if let Some(transcript) = record.transcript {
            text["block_position"] = json!(transcript.block_position);
            text["time_start_ms"] = json!(transcript.time.map(|(start, _)| start));
            text["time_end_ms"] = json!(transcript.time.map(|(_, end)| end));
        }
        VerifiedSource {
            observed_at: record.observed_at,
            occurred_at: record.occurred_at,
            text: Some(text),
            image: None,
            context: record.context,
            comment: record.comment,
        }
    }))
}

struct TranscriptLocation {
    block_position: i64,
    time: Option<(u64, u64)>,
}

async fn transcript_block(
    conn: &mut PgConnection,
    work: Uuid,
    reading: Uuid,
    block_ref: &str,
) -> sqlx::Result<Option<PgRow>> {
    sqlx::query(include_str!("source_transcript.sql"))
        .bind(work)
        .bind(reading)
        .bind(block_ref)
        .fetch_optional(conn)
        .await
}

/// A frozen citation identifies a canonical transcript block. Offsets are
/// Unicode scalars within that block, so repeated words need no fuzzy matching.
pub(super) async fn transcript_spec(
    conn: &mut PgConnection,
    domain: Uuid,
    work: Uuid,
    text: &content_understanding::TextSource,
    start: usize,
    end: usize,
) -> sqlx::Result<Option<SourceSpec>> {
    if text.kind != "transcript" {
        return Ok(None);
    }
    // The canonical reading owner issues block references as work.reading.index.
    let Some(reading) = text
        .citation_id
        .split('.')
        .nth(1)
        .and_then(|reference| Uuid::parse_str(reference).ok())
    else {
        return Ok(None);
    };
    let Some(row) = transcript_block(conn, work, reading, &text.citation_id).await? else {
        return Ok(None);
    };
    let raw: &str = row.try_get("raw_text")?;
    if raw != text.text
        || row.try_get::<&str, _>("source_version")? != text.source_version
        || row.try_get::<Uuid, _>("current_materialization_ref")? != text.source_ref
    {
        return Ok(None);
    }
    let Some(quote) = span(raw, start, end)
        .map(|(start, end)| &raw[start..end])
        .filter(|quote| !quote.trim().is_empty())
    else {
        return Ok(None);
    };
    let raw_digest = content_hash(raw);
    Ok(Some(SourceSpec {
        source_domain_ref: domain,
        content_public_ref: work,
        kind: "transcript".into(),
        stable_key: row.try_get("slot_key")?,
        source_ref: reading,
        source_version: observation_version("transcript", reading, &raw_digest),
        raw_digest,
        locator: json!({
            "block_ref":text.citation_id,"start":start,"end":end,"quote_digest":content_hash(quote)
        }),
    }))
}

struct TextSource {
    raw: String,
    observed_at: String,
    occurred_at: Option<String>,
    context: Option<Value>,
    comment: Option<CommentIdentity>,
    transcript: Option<TranscriptLocation>,
}

impl TextSource {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            raw: row.try_get("raw_text")?,
            observed_at: row.try_get("observed_at")?,
            occurred_at: row.try_get("occurred_at")?,
            context: None,
            comment: None,
            transcript: None,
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
    let row = sqlx::query(include_str!("source_image.sql"))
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
            "position":row.try_get::<Option<i32>,_>("position")?,
            "purpose":row.try_get::<&str,_>("purpose")?,
            "region":source.locator["region"],
        })),
        context: None,
        comment: None,
    }))
}

fn span(raw: &str, start: usize, end: usize) -> Option<(usize, usize)> {
    if start >= end {
        return None;
    }
    let mut offsets = raw
        .char_indices()
        .map(|(index, _)| index)
        .chain([raw.len()]);
    let byte_start = offsets.nth(start)?;
    let byte_end = offsets.nth(end - start - 1)?;
    Some((byte_start, byte_end))
}

fn locate<'a>(raw: &'a str, locator: &TextLocator) -> Option<(&'a str, &'a str, &'a str)> {
    let (start, end) = span(raw, locator.start, locator.end)?;
    let quote = &raw[start..end];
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

pub(super) fn preview_locator_matches(kind: &str, text: &str, locator: &Value) -> bool {
    serde_json::from_value::<TextLocator>(locator.clone())
        .is_ok_and(|loc| loc.matches_kind(kind) && locate(text, &loc).is_some())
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
            block_ref: None,
        };
        assert_eq!(locate("他🙂先停了", &locator), Some(("他🙂", "先停", "了")));
        assert_eq!(locate("他🙂先走了", &locator), None);
        locator.end = 50;
        assert_eq!(locate("他🙂先停了", &locator), None);
    }
}
