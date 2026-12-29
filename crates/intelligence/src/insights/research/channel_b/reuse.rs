use crate::{
    ai_foundation::comment_understanding::{CONTRACT, RESULT_CONTRACT},
    research_text::content_hash,
};
use serde_json::json;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::super::schedule::comment_legacy::with_offline_comment_receipt;

use super::{
    current::{Need, authorized_in},
    packet::{Stage, Target},
};

pub(super) struct Review {
    pub unit: Uuid,
    pub origin: String,
    pub outcome: String,
    pub source: Uuid,
}

pub(super) fn session_fingerprint(need: &Need, source: Uuid) -> String {
    content_hash(&json!([CONTRACT, need.id, source, need.basis, need.context]).to_string())
}

/// A current, authorized observation can reuse a review of the same utterance.
/// Keep the original observation and review in the ledger, including on recapture.
pub(super) async fn find_in(
    conn: &mut PgConnection,
    target: &Target,
) -> sqlx::Result<Option<Review>> {
    if !target.ready(Stage::Comment) {
        return Ok(None);
    }
    let need = &target.need;
    let rows = sqlx::query(with_offline_comment_receipt!("reuse.sql"))
        .bind(need.id)
        .bind(need.domain)
        .bind(need.work)
        .bind(CONTRACT)
        .bind(need.source)
        .bind(RESULT_CONTRACT)
        .bind(need.detail["legacy"]["request_ref"].as_str())
        .bind(need.detail["legacy"]["invocation_ref"].as_str())
        .bind(need.detail["legacy"].get("offline_provenance"))
        .fetch_all(&mut *conn)
        .await?;
    for row in rows {
        let origin: String = row.try_get("origin")?;
        let source: Uuid = row.try_get("source_ref")?;
        if origin == "legacy"
            && target.observation.speaker.is_none()
            && source != target.observation.source_ref
        {
            continue;
        }
        let parent: Option<Uuid> = row.try_get("parent_source_ref")?;
        if origin == "codex_session"
            && row.try_get::<&str, _>("input_fingerprint")? != session_fingerprint(need, source)
        {
            continue;
        }
        // Older saved reviews bind the confirmed parent through the context basis.
        // When a physical parent was saved, require that its source also still matches.
        if let Some(parent) = parent {
            let same: Option<bool> =
                sqlx::query_scalar("SELECT insights_comment_b_same_source($1,$2)")
                    .bind(parent)
                    .bind(target.observation.parent_source)
                    .fetch_one(&mut *conn)
                    .await?;
            if same != Some(true) {
                continue;
            }
        }
        if authorized_in(conn, need, source, parent).await? {
            return Ok(Some(Review {
                unit: row.try_get("unit_ref")?,
                origin,
                outcome: row.try_get("outcome")?,
                source,
            }));
        }
    }
    Ok(None)
}
