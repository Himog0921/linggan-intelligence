//! Resolve the same accepted observations as the single-proof reader, in one
//! set query. Only static SQL fragments are substituted, never user input.
use super::{scope, source};
use crate::research_text::content_hash;
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::sync::LazyLock;
use uuid::Uuid;

static VERIFIED: LazyLock<String> = LazyLock::new(|| {
    fn correlated(sql: &str, third: &str, fourth: &str) -> String {
        sql.replace("$1", "src.content_public_ref")
            .replace("$2", "src.source_ref")
            .replace("$3", third)
            .replace("$4", fourth)
    }
    include_str!("preview_sources.sql")
        .replace(
            "/* approved-text */",
            &correlated(
                include_str!("source_text.sql"),
                "src.kind",
                "coalesce(src.locator->>'source_table','content_detail')",
            ),
        )
        .replace(
            "/* approved-transcript */",
            &correlated(
                include_str!("source_transcript.sql"),
                "(src.locator->>'block_ref')",
                "",
            ),
        )
        .replace(
            "/* approved-image */",
            &correlated(
                include_str!("source_image.sql"),
                "src.stable_key",
                "src.raw_digest",
            ),
        )
});

pub(crate) async fn verified_preview_sources(
    conn: &mut PgConnection,
    member: Uuid,
    domains: &[Uuid],
    profile: Option<Uuid>,
) -> sqlx::Result<Vec<Uuid>> {
    let allowed = scope::authorized_domains(conn, member, domains).await?;
    if allowed.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(VERIFIED.as_str())
        .bind(allowed)
        .bind(profile)
        .fetch_all(conn)
        .await?;
    let mut verified = Vec::new();
    for row in rows {
        let kind: &str = row.try_get("kind")?;
        let digest: &str = row.try_get("raw_digest")?;
        if source::observation_version(kind, row.try_get("source_ref")?, digest)
            != row.try_get::<&str, _>("source_version")?
        {
            continue;
        }
        let locator: Value = row.try_get("locator")?;
        let valid = if kind == "image" {
            locator["require_readable"] != true
                || linggan_evidence::research_dossier::local_media_readable(
                    Some(row.try_get("storage_key")?),
                    Some(row.try_get("byte_size")?),
                )
        } else {
            row.try_get::<Option<&str>, _>("raw_text")?
                .is_some_and(|text| {
                    content_hash(text) == digest
                        && source::preview_locator_matches(kind, text, &locator)
                })
        };
        if valid {
            verified.push(row.try_get("evidence_ref")?);
        }
    }
    Ok(verified)
}
