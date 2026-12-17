//! Bounded directory reads over retained comments, not over one Run's first 100 Targets.
use super::cursor::CursorPosition;
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use super::{CLEANER_VERSION, StudyCatalogError, cursor, literal_substring_pattern};

fn page_sql() -> String {
    format!("{}{}", super::facts_sql(), include_str!("comments.sql"))
        .replace("/*COMMENT_LIKE_HEADS*/", super::like_heads_sql())
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogVoiceRole {
    Reader,
    Creator,
    Unknown,
    #[default]
    ReaderAndUnknown,
    All,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogStudyState {
    #[default]
    All,
    NeverStudied,
    InProgress,
    Studied,
    NeedsContext,
    Failed,
    InputChanged,
}

/// Directory order. `LikeDesc` sorts by the comment's own latest known like count, unknown last.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogSort {
    #[default]
    ReceivedDesc,
    LikeDesc,
}

/// The team's "post written from this comment" mark, read as the latest event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogPostUsage {
    #[default]
    All,
    Used,
    Unused,
}

/// A minimum below 1 would silently keep unknown counts out without meaning anything.
const MAX_MIN_LIKES: i64 = 1_000_000_000;
/// Numbered pages stay bounded; deeper reads use the cursor.
pub(super) const MAX_OFFSET: i64 = 100_000;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommentCatalogQuery {
    pub domain: Uuid,
    pub q: Option<String>,
    pub work_ref: Option<Uuid>,
    #[serde(default)]
    pub voice_role: CatalogVoiceRole,
    #[serde(default)]
    pub study_state: CatalogStudyState,
    pub signal_kind: Option<String>,
    #[serde(default)]
    pub sort: CatalogSort,
    pub min_likes: Option<i64>,
    #[serde(default)]
    pub post_usage: CatalogPostUsage,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
    /// Numbered pages: skip this many rows of the current filter. Given an offset, any cursor is
    /// ignored and the page starts from a fresh `asOf`.
    pub offset: Option<i64>,
    /// Only comments whose current result has a signal supporting this Problem, read through
    /// merge redirects to the Problem it currently resolves to.
    pub problem_ref: Option<Uuid>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CatalogSummaryQuery {
    pub domain: Uuid,
    pub q: Option<String>,
    pub work_ref: Option<Uuid>,
    #[serde(default)]
    pub voice_role: CatalogVoiceRole,
    #[serde(default)]
    pub study_state: CatalogStudyState,
    pub signal_kind: Option<String>,
    pub min_likes: Option<i64>,
    #[serde(default)]
    pub post_usage: CatalogPostUsage,
    pub problem_ref: Option<Uuid>,
}

struct Scope {
    pattern: Option<String>,
    hash: String,
    voice: String,
    study: String,
    signal_kind: Option<String>,
    sort: &'static str,
    min_likes: Option<i64>,
    post_usage: &'static str,
    limit: i64,
    offset: Option<i64>,
}

impl CatalogSort {
    fn as_sql(self) -> &'static str {
        match self {
            Self::ReceivedDesc => "received_desc",
            Self::LikeDesc => "like_desc",
        }
    }
}

impl CatalogPostUsage {
    fn as_sql(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Used => "used",
            Self::Unused => "unused",
        }
    }
}

impl CommentCatalogQuery {
    fn validate(&self) -> Result<Scope, StudyCatalogError> {
        if self.domain.is_nil() {
            return Err(StudyCatalogError::UnsupportedDomain);
        }
        let limit = self.limit.unwrap_or(50);
        const MAX_LIMIT: i64 = 200;
        if !(1..=MAX_LIMIT).contains(&limit) {
            return Err(StudyCatalogError::InvalidLimit { max: MAX_LIMIT });
        }
        if self.work_ref.is_some_and(|value| value.is_nil())
            || self.problem_ref.is_some_and(|value| value.is_nil())
            || self.q.as_deref().is_some_and(|value| value.contains('\0'))
            || self.signal_kind.as_deref().is_some_and(|kind| {
                !matches!(
                    kind,
                    "problem"
                        | "need"
                        | "belief"
                        | "emotion"
                        | "experience"
                        | "solution"
                        | "quote"
                        | "context"
                        | "question"
                        | "promotion"
                )
            })
            || self
                .min_likes
                .is_some_and(|value| !(1..=MAX_MIN_LIKES).contains(&value))
            || self
                .offset
                .is_some_and(|value| !(0..=MAX_OFFSET).contains(&value))
        {
            return Err(StudyCatalogError::InvalidQuery);
        }
        // P2 owns complete input-fingerprint comparison (including retained work/parent context).
        // Do not silently implement this filter as only a raw-text comparison.
        if matches!(self.study_state, CatalogStudyState::InputChanged) {
            return Err(StudyCatalogError::InputComparisonUnavailable);
        }
        let query = self.q.as_deref().unwrap_or("");
        let voice =
            serde_json::to_value(self.voice_role).map_err(|_| StudyCatalogError::InvalidQuery)?;
        let study =
            serde_json::to_value(self.study_state).map_err(|_| StudyCatalogError::InvalidQuery)?;
        let mut scope = json!({
            "domain": self.domain, "q": query, "workRef": self.work_ref,
            "voiceRole": voice, "studyState": study, "cleanerVersion": CLEANER_VERSION,
            "signalKind": self.signal_kind,
            "sort": "received_desc_work_asc_comment_C_asc.v1"
        });
        // Defaults leave the scope exactly as before, so cursors issued earlier stay valid; any
        // other order or filter yields a different scope and cannot reuse those cursors.
        if self.sort == CatalogSort::LikeDesc {
            scope["sort"] = json!("like_desc_nulls_last_received_desc_work_asc_comment_C_asc.v1");
        }
        if let Some(min_likes) = self.min_likes {
            scope["minLikes"] = json!(min_likes);
        }
        if self.post_usage != CatalogPostUsage::All {
            scope["postUsage"] = json!(self.post_usage.as_sql());
        }
        if let Some(problem) = self.problem_ref {
            scope["problemRef"] = json!(problem);
        }
        let hash = cursor::scope_hash(&scope)?;
        Ok(Scope {
            pattern: literal_substring_pattern(query)?,
            hash,
            voice: voice
                .as_str()
                .ok_or(StudyCatalogError::InvalidQuery)?
                .to_owned(),
            study: study
                .as_str()
                .ok_or(StudyCatalogError::InvalidQuery)?
                .to_owned(),
            signal_kind: self.signal_kind.clone(),
            sort: self.sort.as_sql(),
            min_likes: self.min_likes,
            post_usage: self.post_usage.as_sql(),
            limit,
            offset: self.offset,
        })
    }
}

pub async fn read_comment_catalog(
    database: &Database,
    query: &CommentCatalogQuery,
) -> Result<Value, StudyCatalogError> {
    read_catalog(database, query, false)
        .await
        .map_err(classify_read_error)
}

pub async fn read_catalog_summary(
    database: &Database,
    query: &CatalogSummaryQuery,
) -> Result<Value, StudyCatalogError> {
    let query = CommentCatalogQuery {
        domain: query.domain,
        q: query.q.clone(),
        work_ref: query.work_ref,
        voice_role: query.voice_role,
        study_state: query.study_state,
        signal_kind: query.signal_kind.clone(),
        sort: CatalogSort::default(),
        min_likes: query.min_likes,
        post_usage: query.post_usage,
        cursor: None,
        limit: Some(50),
        offset: None,
        problem_ref: query.problem_ref,
    };
    read_catalog(database, &query, true)
        .await
        .map_err(classify_read_error)
}

async fn read_catalog(
    database: &Database,
    query: &CommentCatalogQuery,
    summary_only: bool,
) -> Result<Value, StudyCatalogError> {
    let scope = query.validate()?;
    // An offset page is numbered from the start of the current filter, never from a cursor.
    let previous = query
        .cursor
        .as_deref()
        .filter(|_| scope.offset.is_none())
        .map(|value| cursor::decode(value, &scope.hash))
        .transpose()?;
    let mut tx = database.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '15s'")
        .execute(&mut *tx)
        .await?;
    // These interactive projections spend more time compiling JIT code than executing it.
    // Keep the setting transaction-local so pooled connections retain their normal defaults.
    sqlx::query("SET LOCAL jit = off").execute(&mut *tx).await?;
    // The domain-wide joins and rollup otherwise spill their working rows to disk.
    sqlx::query("SET LOCAL work_mem = '16MB'")
        .execute(&mut *tx)
        .await?;
    let as_of = resolve_as_of(&mut tx, previous.as_ref()).await?;
    let last = previous.as_ref().map(|value| &value.last);
    let mut projection: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(page_sql()))
        // Optional filters need a fresh parameter-aware plan; generic plans scan broadly.
        .persistent(false)
        .bind(query.domain)
        .bind(&as_of)
        .bind(CLEANER_VERSION)
        .bind(query.work_ref)
        .bind(Option::<&str>::None)
        .bind(&scope.pattern)
        .bind(&scope.voice)
        .bind(&scope.study)
        .bind(last.map(|value| value.received_at.as_str()))
        .bind(last.map(|value| value.work_ref))
        .bind(last.map(|value| value.comment_external_id.as_str()))
        .bind(if summary_only { 0 } else { scope.limit + 1 })
        .bind(scope.signal_kind.as_deref())
        .bind(scope.sort)
        .bind(scope.min_likes)
        .bind(scope.post_usage)
        .bind(last.and_then(|value| value.like_count))
        .bind(scope.offset.unwrap_or(0))
        .bind(query.problem_ref)
        .fetch_one(&mut *tx)
        .await?;
    if !summary_only {
        enrich_titles(&mut tx, &mut projection, &as_of).await?;
    }
    tx.commit().await?;
    if summary_only {
        return Ok(json!({
            "contract": "comment-study.read.v2", "domainRef": query.domain,
            "asOf": as_of, "summary": projection["summary"],
            "indexCoverage": projection["indexCoverage"]
        }));
    }
    page_response(query.domain, &scope, &as_of, projection)
}

async fn enrich_titles(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    projection: &mut Value,
    as_of: &str,
) -> Result<(), StudyCatalogError> {
    let rows = projection["rows"]
        .as_array()
        .ok_or(StudyCatalogError::ProjectionInvalid)?;
    let works: Vec<Uuid> = rows
        .iter()
        .map(|row| {
            row.pointer("/item/commentKey/workRef")
                .and_then(Value::as_str)
                .and_then(|v| Uuid::parse_str(v).ok())
                .ok_or(StudyCatalogError::ProjectionInvalid)
        })
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?
        .into_iter()
        .collect();
    let titles = crate::comment_study_source::context::read_titles(tx, &works, as_of).await?;
    for row in projection["rows"]
        .as_array_mut()
        .ok_or(StudyCatalogError::ProjectionInvalid)?
    {
        let id = row["item"]["commentKey"]["workRef"]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or(StudyCatalogError::ProjectionInvalid)?;
        let title = titles
            .get(&id)
            .ok_or(StudyCatalogError::ProjectionInvalid)?;
        row["item"]["workTitle"] = title["displayTitle"].clone();
        row["item"]["workTitleSource"] = title["displayTitleSource"].clone();
    }
    Ok(())
}

/// Read one stable comment using exactly the same eligibility and projection as the directory.
/// Non-displayable sources return metadata, not a fallback to an older known version.
pub(super) async fn read_one_projection(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    domain: Uuid,
    work: Uuid,
    external_id: &str,
    as_of: &str,
) -> Result<Value, StudyCatalogError> {
    let projection: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(page_sql()))
        // Optional filters need a fresh parameter-aware plan; generic plans scan broadly.
        .persistent(false)
        .bind(domain)
        .bind(as_of)
        .bind(CLEANER_VERSION)
        .bind(Some(work))
        .bind(Some(external_id))
        .bind(Option::<&str>::None)
        .bind("all")
        .bind("all")
        .bind(Option::<&str>::None)
        .bind(Option::<Uuid>::None)
        .bind(Option::<&str>::None)
        .bind(1_i64)
        .bind(Option::<&str>::None)
        .bind(CatalogSort::default().as_sql())
        .bind(Option::<i64>::None)
        .bind(CatalogPostUsage::default().as_sql())
        .bind(Option::<i64>::None)
        .bind(0_i64)
        .bind(Option::<Uuid>::None)
        .fetch_one(&mut **tx)
        .await?;
    if projection.get("currentSource").is_none_or(Value::is_null) {
        return Err(StudyCatalogError::ResourceNotFound);
    }
    Ok(projection)
}

pub(super) async fn resolve_as_of<P: CursorPosition>(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    previous: Option<&cursor::Cursor<P>>,
) -> Result<String, StudyCatalogError> {
    let now: String = sqlx::query_scalar(
        "SELECT to_char(scope_001_now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')",
    )
    .fetch_one(&mut **tx)
    .await?;
    match previous {
        None => Ok(now),
        Some(previous) => {
            // Dates are parameters and are calendar-checked by PostgreSQL, never interpolated.
            let valid: bool = sqlx::query_scalar(
                "SELECT $1::timestamptz <= $2::timestamptz AND $3::timestamptz <= $1::timestamptz",
            )
            .bind(&previous.as_of)
            .bind(&now)
            .bind(previous.last.timestamp())
            .fetch_one(&mut **tx)
            .await?;
            if !valid {
                return Err(StudyCatalogError::InvalidCursor);
            }
            Ok(previous.as_of.clone())
        }
    }
}

fn page_response(
    domain: Uuid,
    scope: &Scope,
    as_of: &str,
    projection: Value,
) -> Result<Value, StudyCatalogError> {
    let mut rows = projection["rows"]
        .as_array()
        .ok_or(StudyCatalogError::ProjectionInvalid)?
        .clone();
    let has_more = rows.len() > scope.limit as usize;
    rows.truncate(scope.limit as usize);
    let next_cursor = if has_more {
        let last = rows.last().ok_or(StudyCatalogError::ProjectionInvalid)?;
        let position = serde_json::from_value(last["position"].clone())
            .map_err(|_| StudyCatalogError::ProjectionInvalid)?;
        Some(cursor::encode(&scope.hash, as_of, position)?)
    } else {
        None
    };
    let items: Vec<Value> = rows.into_iter().map(|row| row["item"].clone()).collect();
    let mut page = json!({
        "limit": scope.limit, "hasMore": has_more, "nextCursor": next_cursor, "asOf": as_of,
        "totalCount": projection["totalCount"],
    });
    if let Some(offset) = scope.offset {
        page["offset"] = json!(offset);
    }
    Ok(json!({
        "contract": "comment-study.read.v2", "domainRef": domain,
        "items": items,
        "page": page,
        "indexCoverage": projection["indexCoverage"],
        "summary": projection["summary"]
    }))
}

pub(super) fn classify_read_error(error: StudyCatalogError) -> StudyCatalogError {
    let StudyCatalogError::Database(database_error) = &error else {
        return error;
    };
    let code = database_error
        .as_database_error()
        .and_then(|value| value.code())
        .map(|value| value.into_owned());
    match code.as_deref() {
        Some("42P01" | "42703" | "42883") => StudyCatalogError::SchemaUnavailable,
        Some("57014") => StudyCatalogError::QueryTimeout,
        Some("22007" | "22008") => StudyCatalogError::InvalidCursor,
        _ => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query() -> CommentCatalogQuery {
        serde_json::from_value(json!({"domain": crate::comment_study_source::ADHD_DOMAIN_REF}))
            .unwrap()
    }

    #[test]
    fn defaults_and_page_size_preserve_scope() {
        let mut query = query();
        let original = query.validate().unwrap();
        assert_eq!(original.voice, "reader_and_unknown");
        assert_eq!(original.study, "all");
        assert_eq!(original.limit, 50);
        query.limit = Some(200);
        let expanded = query.validate().unwrap();
        assert_eq!(expanded.limit, 200);
        assert_eq!(expanded.hash, original.hash);
        query.q = Some(String::new());
        assert_eq!(query.validate().unwrap().hash, original.hash);
        query.q = Some("药".to_owned());
        assert_ne!(query.validate().unwrap().hash, original.hash);
    }

    #[test]
    fn query_rejects_unbounded_or_unimplemented_filters_instead_of_guessing() {
        let mut query = query();
        for limit in [0, -1, 201] {
            query.limit = Some(limit);
            assert!(matches!(
                query.validate(),
                Err(StudyCatalogError::InvalidLimit { max: 200 })
            ));
        }
        query.limit = None;
        query.study_state = CatalogStudyState::InputChanged;
        assert!(matches!(
            query.validate(),
            Err(StudyCatalogError::InputComparisonUnavailable)
        ));
        query.study_state = CatalogStudyState::All;
        query.domain = Uuid::nil();
        assert!(matches!(
            query.validate(),
            Err(StudyCatalogError::UnsupportedDomain)
        ));
        assert!(
            serde_json::from_value::<CommentCatalogQuery>(json!({
                "domain": crate::comment_study_source::ADHD_DOMAIN_REF, "origin": "scheduled"
            }))
            .is_err()
        );
    }

    #[test]
    fn offset_is_bounded_and_does_not_change_cursor_scope() {
        let mut query = query();
        let original = query.validate().unwrap();
        assert_eq!(original.offset, None);
        for offset in [0, 40, MAX_OFFSET] {
            query.offset = Some(offset);
            let scope = query.validate().unwrap();
            assert_eq!(
                (scope.offset, scope.hash),
                (Some(offset), original.hash.clone())
            );
        }
        for offset in [-1, MAX_OFFSET + 1] {
            query.offset = Some(offset);
            assert!(matches!(
                query.validate(),
                Err(StudyCatalogError::InvalidQuery)
            ));
        }
    }

    #[test]
    fn signal_kind_filter_is_closed_and_changes_cursor_scope() {
        let mut query = query();
        let unfiltered = query.validate().unwrap().hash;
        query.signal_kind = Some("need".to_owned());
        assert_ne!(query.validate().unwrap().hash, unfiltered);
        query.signal_kind = Some("high_resonance".to_owned());
        assert!(matches!(
            query.validate(),
            Err(StudyCatalogError::InvalidQuery)
        ));
    }

    #[test]
    fn problem_filter_changes_cursor_scope_and_rejects_nil() {
        let mut query = query();
        let unfiltered = query.validate().unwrap().hash;
        query.problem_ref = Some(Uuid::from_u128(7));
        let first = query.validate().unwrap().hash;
        assert_ne!(first, unfiltered);
        query.problem_ref = Some(Uuid::from_u128(8));
        assert_ne!(query.validate().unwrap().hash, first);
        query.problem_ref = Some(Uuid::nil());
        assert!(matches!(
            query.validate(),
            Err(StudyCatalogError::InvalidQuery)
        ));
    }

    /// Cursors handed out before the like library existed must keep decoding: the default scope
    /// has to hash exactly as it did, while every non-default order or filter gets its own scope.
    #[test]
    fn like_order_and_filters_get_their_own_scope_while_defaults_keep_old_cursors() {
        let mut query = query();
        let legacy = cursor::scope_hash(&json!({
            "domain": query.domain, "q": "", "workRef": null,
            "voiceRole": "reader_and_unknown", "studyState": "all",
            "cleanerVersion": CLEANER_VERSION, "signalKind": null,
            "sort": "received_desc_work_asc_comment_C_asc.v1"
        }))
        .unwrap();
        let default_scope = query.validate().unwrap();
        assert_eq!(default_scope.hash, legacy);
        assert_eq!(default_scope.sort, "received_desc");
        assert_eq!(default_scope.post_usage, "all");

        let mut seen = std::collections::BTreeSet::from([legacy]);
        query.sort = CatalogSort::LikeDesc;
        assert!(seen.insert(query.validate().unwrap().hash));
        query.min_likes = Some(100);
        assert!(seen.insert(query.validate().unwrap().hash));
        query.post_usage = CatalogPostUsage::Unused;
        assert!(seen.insert(query.validate().unwrap().hash));
        query.post_usage = CatalogPostUsage::Used;
        assert!(seen.insert(query.validate().unwrap().hash));
    }

    #[test]
    fn like_query_parameters_are_closed_and_bounded() {
        let parsed: CommentCatalogQuery = serde_json::from_value(json!({
            "domain": crate::comment_study_source::ADHD_DOMAIN_REF,
            "sort": "like_desc", "minLikes": 100, "postUsage": "unused"
        }))
        .unwrap();
        let scope = parsed.validate().unwrap();
        assert_eq!(
            (scope.sort, scope.min_likes, scope.post_usage),
            ("like_desc", Some(100), "unused")
        );
        for bad in [
            json!({"sort": "likes"}),
            json!({"postUsage": "draft"}),
            json!({"minLikes": "many"}),
        ] {
            let mut value = json!({"domain": crate::comment_study_source::ADHD_DOMAIN_REF});
            value
                .as_object_mut()
                .unwrap()
                .extend(bad.as_object().unwrap().clone());
            assert!(serde_json::from_value::<CommentCatalogQuery>(value).is_err());
        }
        let mut query = query();
        for min_likes in [0, -1, MAX_MIN_LIKES + 1] {
            query.min_likes = Some(min_likes);
            assert!(matches!(
                query.validate(),
                Err(StudyCatalogError::InvalidQuery)
            ));
        }
        query.min_likes = Some(MAX_MIN_LIKES);
        assert!(query.validate().is_ok());
    }
}
