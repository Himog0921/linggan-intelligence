//! Translate a frozen native L1 block range to the accepted, current raw body.
use crate::{
    ai_foundation::content_understanding::{Packet, shared_supply::CoreSupply},
    content_understanding::TextSource,
};
use linggan_evidence::research_dossier::content::{RULE_VERSION, block_text, blocks_from_text};
use sqlx::{PgConnection, types::Json};
use uuid::Uuid;

use super::{Need, recipe::text_range};

pub(super) enum NativeBody {
    Unverified,
    Verified(BodyOffsets),
}

pub(super) struct BodyOffsets {
    raw: String,
    offsets: Vec<usize>,
    prefix: String,
}

impl NativeBody {
    pub async fn load(
        conn: &mut PgConnection,
        need: &Need<'_>,
        packet: &Packet,
        core: &CoreSupply,
    ) -> sqlx::Result<Option<Self>> {
        let pieces: Vec<_> = packet
            .snapshot
            .texts
            .iter()
            .filter(|text| text.kind == "body")
            .collect();
        let Some(first) = pieces.first() else {
            return Ok(None);
        };
        let Some(layout) = Layout::new(need.work, first) else {
            return Ok(None);
        };
        if core.attempt.state != "succeeded"
            || core.attempt.invocation.is_none()
            || core.basis["kind"] != "base"
        {
            return Ok(None);
        }
        let frozen: bool = sqlx::query_scalar(
            "SELECT EXISTS (
               SELECT FROM linggan_content_understanding_saved_core s
               JOIN linggan_content_understanding_request r USING(request_ref)
               WHERE s.request_ref=$1 AND s.work_ref=$2 AND r.domain_ref=$3
                 AND NOT s.offline_recovery AND s.material_snapshot_identity=$4
                 AND r.material_snapshot_identity=$4
                 AND r.input_manifest#>>'{snapshot,materialSnapshotIdentity}'=$4
                 AND r.input_manifest#>'{snapshot,texts}'=$5
             )",
        )
        .bind(core.attempt.request)
        .bind(need.work)
        .bind(need.domain)
        .bind(&packet.snapshot.material_snapshot_identity)
        .bind(Json(&packet.snapshot.texts))
        .fetch_one(&mut *conn)
        .await?;
        if !frozen || !layout.is_native(conn, need.work, first.source_ref).await? {
            return Ok(None);
        }
        let raw = sqlx::query_scalar(include_str!("../source_text.sql"))
            .bind(need.work)
            .bind(first.source_ref)
            .bind("body")
            .bind("content_detail")
            .fetch_optional(conn)
            .await?;
        Ok(Some(Self::from_raw(raw, &layout.prefix, &pieces)))
    }

    fn from_raw(raw: Option<String>, prefix: &str, pieces: &[&TextSource]) -> Self {
        raw.and_then(|raw| BodyOffsets::align(raw, prefix, pieces))
            .map_or(Self::Unverified, Self::Verified)
    }

    pub fn locate<'a>(
        &'a self,
        piece: &TextSource,
        quote: &str,
        local: (usize, usize),
    ) -> Option<(&'a str, (usize, usize))> {
        match self {
            Self::Unverified => None,
            Self::Verified(body) => body
                .range(piece, quote, local)
                .map(|range| (body.raw.as_str(), range)),
        }
    }
}

impl BodyOffsets {
    fn align(raw: String, prefix: &str, pieces: &[&TextSource]) -> Option<Self> {
        let blocks = blocks_from_text(&raw, "author");
        let source = pieces.first()?.source_ref;
        let version = source.to_string();
        if blocks.len() != pieces.len() {
            return None;
        }
        let mut cursor = 0;
        let mut offsets = Vec::with_capacity(pieces.len());
        for (index, (block, piece)) in blocks.iter().zip(pieces).enumerate() {
            if piece.source_ref != source
                || piece.source_version != version
                || piece.start != 0
                || piece.citation_id != format!("{prefix}{index}")
                || piece.structure["ref"].as_str() != Some(piece.citation_id.as_str())
                || piece.structure["kind"] != block["kind"]
                || block_text(block) != piece.text
            {
                return None;
            }
            let start = literal_block_start(&raw, cursor, &piece.text)?;
            offsets.push(raw[..start].chars().count());
            cursor = start + piece.text.len();
        }
        raw[cursor..].trim().is_empty().then(|| Self {
            raw,
            offsets,
            prefix: prefix.into(),
        })
    }

    pub fn range(
        &self,
        piece: &TextSource,
        quote: &str,
        local: (usize, usize),
    ) -> Option<(usize, usize)> {
        if text_range(&piece.text, local.0, local.1).as_deref() != Some(quote) {
            return None;
        }
        let index = piece
            .citation_id
            .strip_prefix(&self.prefix)?
            .parse::<usize>()
            .ok()?;
        let base = self.offsets.get(index)?;
        let range = (base.checked_add(local.0)?, base.checked_add(local.1)?);
        (text_range(&self.raw, range.0, range.1).as_deref() == Some(quote)).then_some(range)
    }
}

struct Layout {
    prefix: String,
    reading: Option<Uuid>,
}

impl Layout {
    fn new(work: Uuid, first: &TextSource) -> Option<Self> {
        let suffix = first.citation_id.strip_prefix(&format!("{work}."))?;
        let (basis, index) = suffix.rsplit_once('.')?;
        if index != "0" {
            return None;
        }
        let reading = if basis == format!("{}.body", first.source_ref) {
            // The dossier constructs this reference directly from the platform body.
            None
        } else {
            Some(basis.parse().ok()?)
        };
        Some(Self {
            prefix: format!("{work}.{basis}."),
            reading,
        })
    }

    async fn is_native(
        &self,
        conn: &mut PgConnection,
        work: Uuid,
        source: Uuid,
    ) -> sqlx::Result<bool> {
        let Some(reading) = self.reading else {
            return Ok(true);
        };
        sqlx::query_scalar(
            "SELECT EXISTS (
               SELECT FROM linggan_material_reading r
               JOIN linggan_material_unit u USING(unit_ref)
               JOIN linggan_material_content_detail d ON d.material_ref=r.producer_ref
                 AND d.content_public_ref=r.content_public_ref
               WHERE r.reading_ref=$1 AND r.content_public_ref=$2 AND u.unit_key='body'
                 AND r.producer_ref=$3 AND r.source_version=$3::uuid::text
                 AND r.producer_kind='platform' AND r.rule_version=$4
                 AND r.source_location->>'materialRef'=d.material_ref::text
                 AND r.source_location->>'packageRef'=d.package_ref::text
                 AND r.source_location->'recordOrdinal'=to_jsonb(d.record_ordinal)
                 AND r.source_location->>'field'='bodyText'
             )",
        )
        .bind(reading)
        .bind(work)
        .bind(source)
        .bind(RULE_VERSION)
        .fetch_one(conn)
        .await
    }
}

fn literal_block_start(raw: &str, cursor: usize, block: &str) -> Option<usize> {
    for (offset, ch) in raw[cursor..].char_indices() {
        let start = cursor + offset;
        let at_line_start = start == 0 || matches!(raw.as_bytes()[start - 1], b'\n' | b'\r');
        if at_line_start && raw[start..].starts_with(block) {
            let end = start + block.len();
            if end == raw.len() || matches!(raw.as_bytes()[end], b'\n' | b'\r') {
                return Some(start);
            }
        }
        if !ch.is_whitespace() {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PREFIX: &str = "raw.body.";

    fn pieces(raw: &str) -> Vec<TextSource> {
        let source = Uuid::new_v4();
        blocks_from_text(raw, "author")
            .into_iter()
            .enumerate()
            .map(|(index, block)| {
                let citation_id = format!("{PREFIX}{index}");
                TextSource {
                    structure: json!({"ref": citation_id, "kind": block["kind"]}),
                    citation_id,
                    source_ref: source,
                    source_version: source.to_string(),
                    start: 0,
                    text: block_text(&block),
                    kind: "body".into(),
                    speaker: "author".into(),
                    issues: vec![],
                }
            })
            .collect()
    }

    fn align(raw: &str, pieces: &[TextSource]) -> Option<BodyOffsets> {
        BodyOffsets::align(raw.into(), PREFIX, &pieces.iter().collect::<Vec<_>>())
    }

    #[test]
    fn repeated_quotes_follow_the_frozen_piece_not_the_first_match() {
        let raw = "同一句🙂。\n\n同一句🙂。";
        let pieces = pieces(raw);
        let source = align(raw, &pieces).unwrap();
        assert_eq!(source.range(&pieces[0], "一句🙂", (1, 4)), Some((1, 4)));
        assert_eq!(source.range(&pieces[1], "一句🙂", (1, 4)), Some((8, 11)));
    }

    #[test]
    fn ranges_count_unicode_and_preserve_blank_lines() {
        let raw = "\r\n\t\r\n开头👋\n\n\r\n正文红色🙂末尾";
        let pieces = pieces(raw);
        let source = align(raw, &pieces).unwrap();
        let start = raw[..raw.find("红色🙂").unwrap()].chars().count();
        assert_eq!(
            source.range(&pieces[1], "红色🙂", (2, 5)),
            Some((start, start + 3))
        );
        assert_eq!(source.range(&pieces[1], "红色🙂", (1, 4)), None);
        assert_eq!(source.range(&pieces[1], "红色🙂", (2, usize::MAX)), None);
    }

    #[test]
    fn body_and_piece_identity_changes_are_rejected() {
        let raw = "开头内容\n\n同一引文";
        let mut pieces = pieces(raw);
        assert!(align("变更前文\n\n同一引文", &pieces).is_none());
        assert!(align("开头内容\n\n同一引文\n\n额外段落", &pieces).is_none());
        assert!(align(raw, &pieces[1..]).is_none());
        pieces.swap(0, 1);
        assert!(align(raw, &pieces).is_none());
        pieces.swap(0, 1);
        pieces[1].source_version = Uuid::new_v4().to_string();
        assert!(align(raw, &pieces).is_none());
    }

    #[test]
    fn disclaimed_piece_does_not_reuse_an_accidental_raw_range() {
        let raw = "眼前原句🙂\n\n眼前原句🙂";
        let mut pieces = pieces(raw);
        pieces[0].text = "上游片段已变".into();
        let native =
            NativeBody::from_raw(Some(raw.into()), PREFIX, &pieces.iter().collect::<Vec<_>>());
        assert!(matches!(&native, NativeBody::Unverified));
        assert_eq!(text_range(raw, 0, 5).as_deref(), Some("眼前原句🙂"));
        assert_eq!(native.locate(&pieces[1], "眼前原句🙂", (0, 5)), None);
    }

    #[test]
    fn canonical_native_rewrite_has_no_literal_piece_span() {
        let raw = "1) 不是逐字分段\n2) 规则重写了标点";
        assert!(align(raw, &pieces(raw)).is_none());
    }
}
