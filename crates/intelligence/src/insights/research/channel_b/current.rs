use crate::{
    ai_foundation::comment_understanding::ParentContext,
    comment_cleaning::{CLEANER_VERSION, CleanComment, clean},
    research_text::content_hash,
};
use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

use super::super::source::{context_version, observation_version};

pub(super) struct Need {
    pub id: Uuid,
    pub domain: Uuid,
    pub work: Uuid,
    pub key: String,
    pub source: Uuid,
    pub policy_revision: i32,
    pub basis: String,
    pub context: String,
    pub(super) detail: Value,
    pub truncations: u32,
}

impl Need {
    pub fn parent_source(&self) -> Option<Uuid> {
        self.detail["context"]["source_ref"].as_str()?.parse().ok()
    }

    pub fn from_row(row: PgRow) -> sqlx::Result<Self> {
        let detail: Value = row.try_get("detail")?;
        Ok(Self {
            id: row.try_get("need_ref")?,
            domain: row.try_get("domain_ref")?,
            work: row.try_get("work_ref")?,
            key: row.try_get("target_key")?,
            source: row.try_get("source_ref")?,
            policy_revision: row.try_get("policy_revision")?,
            basis: row.try_get("input_basis")?,
            context: row.try_get("context_basis")?,
            detail,
            truncations: row
                .try_get::<i64, _>("truncations")?
                .try_into()
                .unwrap_or(u32::MAX),
        })
    }
}

pub(super) struct Observation {
    pub source_ref: Uuid,
    pub raw: String,
    pub cleaned: CleanComment,
    pub speaker: Option<String>,
    pub parent_key: Option<String>,
    pub parent: Option<CleanComment>,
    pub parent_source: Option<Uuid>,
    pub readable_parent_source: Option<Uuid>,
    pub is_reply: bool,
    pub thread: String,
}

impl Observation {
    pub fn comment_context(&self) -> ParentContext {
        match (self.cleaned.state.as_str(), &self.parent) {
            ("context", Some(parent)) => ParentContext::Available {
                research_text: parent.text.clone(),
            },
            ("context", None) => ParentContext::Unavailable,
            _ => ParentContext::None,
        }
    }
}

/// Re-read the P11 source gate and match the current body, author and required
/// direct context to the need. The historical Core is never part of this gate.
pub(super) async fn observe_in(
    tx: &mut PgConnection,
    need: &Need,
) -> sqlx::Result<Option<Observation>> {
    let row = sqlx::query(include_str!("../schedule/comment_source.sql"))
        .bind(need.work)
        .bind(&need.key)
        .bind(need.domain)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let source: Uuid = row.try_get("material_ref")?;
    let raw: Option<String> = row.try_get("raw_text")?;
    let Some(raw) = raw.filter(|raw| !raw.contains(['█', '�'])) else {
        return Ok(None);
    };
    if source != need.source
        && !sqlx::query_scalar::<_, bool>("SELECT insights_comment_b_same_source($1,$2)")
            .bind(source)
            .bind(need.source)
            .fetch_one(&mut *tx)
            .await?
    {
        return Ok(None);
    }
    let raw_digest = content_hash(&raw);
    let version = observation_version("comment", need.source, &raw_digest);
    let cleaned = clean(&raw);
    let speaker: Option<String> = row.try_get("speaker")?;
    let speaker_key = speaker
        .as_ref()
        .map(|speaker| content_hash(&serde_json::json!([need.work, speaker]).to_string()));
    if !matches!(cleaned.state.as_str(), "direct" | "context")
        || need.detail["cleaner_version"] != CLEANER_VERSION
        || need.detail["clean_state"] != cleaned.state
        || need.detail["source_version"] != version
        || need.detail["research_text_digest"] != content_hash(&cleaned.text)
        || need.detail["speaker_key"] != serde_json::json!(speaker_key)
    {
        return Ok(None);
    }
    let thread: String = row.try_get("root_comment_external_id")?;
    let is_reply: bool = row.try_get("is_reply")?;
    let parent_key: Option<String> = row.try_get("parent_key")?;
    let parent_raw: Option<String> = row.try_get("parent_text")?;
    let readable_parent_source: Option<Uuid> = row.try_get("parent_source_ref")?;
    let parent_source = if need.detail["context"]["type"] == "parent" {
        readable_parent_source
    } else {
        None
    };
    let parent = parent_raw
        .as_deref()
        .filter(|raw| !raw.contains(['█', '�']))
        .map(clean)
        .filter(|cleaned| matches!(cleaned.state.as_str(), "direct" | "context"));

    if need.detail["context"]["type"] == "parent" {
        let parent_speaker: Option<String> = row.try_get("parent_speaker")?;
        let adequate = parent_key
            .as_ref()
            .zip(parent_raw.as_ref())
            .is_some_and(|(key, raw)| {
                parent.is_some()
                    && context_version(key, raw, parent_speaker.as_deref().unwrap_or_default())
                        == need.context
            });
        let registered_parent = need.parent_source();
        if !adequate
            || !sqlx::query_scalar::<_, Option<bool>>(
                "SELECT insights_comment_b_same_source($1,$2)",
            )
            .bind(registered_parent)
            .bind(parent_source)
            .fetch_one(&mut *tx)
            .await?
            .unwrap_or(false)
        {
            return Ok(None);
        }
    }
    Ok(Some(Observation {
        source_ref: source,
        raw,
        cleaned,
        speaker,
        parent_key,
        parent,
        parent_source,
        readable_parent_source,
        is_reply,
        thread,
    }))
}

/// Restrictions can take effect before the scheduler applies the source change.
pub(super) async fn observe_production_in(
    conn: &mut PgConnection,
    need: &Need,
) -> sqlx::Result<Option<Observation>> {
    let Some(observation) = observe_in(conn, need).await? else {
        return Ok(None);
    };
    let allowed = authorized_in(conn, need, need.source, observation.parent_source).await?;
    Ok(allowed.then_some(observation))
}

pub(super) async fn authorized_in(
    conn: &mut PgConnection,
    need: &Need,
    source: Uuid,
    parent: Option<Uuid>,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(include_str!("authorized_source.sql"))
        .bind(need.domain)
        .bind(need.work)
        .bind(source)
        .bind(parent)
        .fetch_one(conn)
        .await
}
