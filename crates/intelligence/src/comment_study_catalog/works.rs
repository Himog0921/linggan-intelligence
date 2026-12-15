//! Work-wide directory: server-side title search precedes UUID keyset pagination.
use linggan_storage_postgres::Database;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::read::{classify_read_error, resolve_as_of};
use super::{
    CLEANER_VERSION, CatalogStudyState, StudyCatalogError, cursor, literal_substring_pattern,
};
use crate::comment_study_source::StudySourceRole;

const WORK_SCOPE: &str = r#",
cs_title_scope AS MATERIALIZED (
    SELECT content.public_ref AS work_ref, content.created_at AS work_created_at,
           usage.role AS observation_role
    FROM linggan_material_content content
    JOIN linggan_material_domain_usage usage ON usage.content_public_ref = content.public_ref
    JOIN linggan_runtime_capture_package package ON package.package_ref = content.first_package_ref
    WHERE usage.domain_ref = $1 AND usage.role = $10 AND usage.use_kind = 'domain_research'
      AND content.created_at <= $2::timestamptz
      AND package.accepted_at <= $2::timestamptz
    GROUP BY content.public_ref,content.created_at,usage.role
)"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkCatalogQuery {
    pub domain: Uuid,
    pub observation_role: Option<StudySourceRole>,
    pub q: Option<String>,
    #[serde(default)]
    pub study_state: CatalogStudyState,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

struct Scope {
    pattern: Option<String>,
    hash: String,
    study: String,
    limit: i64,
    observation_role: StudySourceRole,
}

impl WorkCatalogQuery {
    fn validate(&self) -> Result<Scope, StudyCatalogError> {
        if self.domain.is_nil() {
            return Err(StudyCatalogError::InvalidQuery);
        }
        let limit = self.limit.unwrap_or(50);
        const MAX_LIMIT: i64 = 100;
        if !(1..=MAX_LIMIT).contains(&limit) {
            return Err(StudyCatalogError::InvalidLimit { max: MAX_LIMIT });
        }
        let q = self.q.as_deref().unwrap_or("");
        if q.contains('\0') {
            return Err(StudyCatalogError::InvalidQuery);
        }
        if matches!(self.study_state, CatalogStudyState::InputChanged) {
            return Err(StudyCatalogError::InputComparisonUnavailable);
        }
        let study =
            serde_json::to_value(self.study_state).map_err(|_| StudyCatalogError::InvalidQuery)?;
        let observation_role = self.observation_role.unwrap_or(StudySourceRole::Primary);
        let hash = cursor::scope_hash(&json!({
            "resource":"works", "domain":self.domain, "observationRole":observation_role,
            "q":q, "studyState":study,
            "cleanerVersion":CLEANER_VERSION, "sort":"work_ref_asc.v1"
        }))?;
        Ok(Scope {
            pattern: literal_substring_pattern(q)?,
            hash,
            limit,
            study: study
                .as_str()
                .ok_or(StudyCatalogError::InvalidQuery)?
                .to_owned(),
            observation_role,
        })
    }
}

fn statement(title_search: bool) -> Result<String, StudyCatalogError> {
    // Search needs every title before filtering. A plain list resolves only the bounded page.
    // All fragments are fixed here; user values remain bind parameters.
    let facts = super::facts_sql();
    if title_search {
        let titles = linggan_evidence::work_display_title_ctes()
            .map_err(|_| StudyCatalogError::ProjectionInvalid)?;
        Ok(format!(
            include_str!("works.sql"),
            facts = facts,
            scope = WORK_SCOPE,
            before_counts = format_args!(",\n{titles}"),
            title_columns = "title.display_title, title.display_title_source,",
            title_join = "JOIN cs_display_titles title USING (work_ref)",
            title_filter = r"($6::text IS NULL OR display_title ILIKE $6 ESCAPE E'\\')",
            after_page = "",
            rows = "work_page",
        ))
    } else {
        let titles = linggan_evidence::work_page_display_title_ctes()
            .map_err(|_| StudyCatalogError::ProjectionInvalid)?;
        let page_titles = format!(
            ",\n{titles}
, page_rows AS MATERIALIZED (
    SELECT page.*, title.display_title, title.display_title_source
    FROM work_page page
    JOIN cs_display_titles title USING (work_ref)
)"
        );
        Ok(format!(
            include_str!("works.sql"),
            facts = facts,
            scope = WORK_SCOPE,
            before_counts = "",
            title_columns = "",
            title_join = "",
            title_filter = "$6::text IS NULL",
            after_page = page_titles,
            rows = "page_rows",
        ))
    }
}

pub async fn read_work_catalog(
    database: &Database,
    query: &WorkCatalogQuery,
) -> Result<Value, StudyCatalogError> {
    read_page(database, query)
        .await
        .map_err(classify_read_error)
}

async fn read_page(
    database: &Database,
    query: &WorkCatalogQuery,
) -> Result<Value, StudyCatalogError> {
    let scope = query.validate()?;
    let previous: Option<cursor::Cursor<cursor::EntryPosition>> = query
        .cursor
        .as_deref()
        .map(|value| cursor::decode_for("works", value, &scope.hash))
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
    let as_of = resolve_as_of(&mut tx, previous.as_ref()).await?;
    let projection: Value = sqlx::query_scalar(AssertSqlSafe(statement(scope.pattern.is_some())?))
        .persistent(false)
        .bind(query.domain)
        .bind(&as_of)
        .bind(CLEANER_VERSION)
        .bind(Option::<Uuid>::None)
        .bind(Option::<&str>::None)
        .bind(&scope.pattern)
        .bind(&scope.study)
        .bind(previous.as_ref().map(|cursor| cursor.last.reference))
        .bind(scope.limit + 1)
        .bind(scope.observation_role.as_str())
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    response(query.domain, &scope, &as_of, projection)
}

fn response(
    domain: Uuid,
    scope: &Scope,
    as_of: &str,
    projection: Value,
) -> Result<Value, StudyCatalogError> {
    let mut rows = projection["rows"]
        .as_array()
        .ok_or(StudyCatalogError::ProjectionInvalid)?
        .clone();
    let total = projection["totalWorkCount"]
        .as_u64()
        .ok_or(StudyCatalogError::ProjectionInvalid)?;
    let has_more = rows.len() > scope.limit as usize;
    rows.truncate(scope.limit as usize);
    let next = if has_more {
        let row = rows.last().ok_or(StudyCatalogError::ProjectionInvalid)?;
        let last: cursor::EntryPosition = serde_json::from_value(row["position"].clone())
            .map_err(|_| StudyCatalogError::ProjectionInvalid)?;
        // createdAt checks the material cutoff; ordering is UUID only, not live study counts.
        Some(cursor::encode_for("works", &scope.hash, as_of, last)?)
    } else {
        None
    };
    let items: Vec<_> = rows.into_iter().map(|row| row["item"].clone()).collect();
    Ok(json!({
        "contract":"comment-study.read.v2", "domainRef":domain, "items":items,
        "totalWorkCount":total,
        "page":{"limit":scope.limit,"hasMore":has_more,"nextCursor":next,"asOf":as_of},
        "indexCoverage":projection["indexCoverage"]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query() -> WorkCatalogQuery {
        serde_json::from_value(json!({"domain":Uuid::from_u128(11)})).unwrap()
    }

    #[test]
    fn work_scope_is_stable_across_page_sizes_but_not_queries() {
        let mut q = query();
        let hash = q.validate().unwrap().hash;
        q.limit = Some(1);
        assert_eq!(hash, q.validate().unwrap().hash);
        q.q = Some(String::new());
        assert_eq!(hash, q.validate().unwrap().hash);
        q.q = Some("药".into());
        assert_ne!(hash, q.validate().unwrap().hash);
    }

    #[test]
    fn work_queries_reject_invalid_or_unimplemented_inputs() {
        let mut q = query();
        for limit in [0, -1, 101] {
            q.limit = Some(limit);
            assert!(matches!(
                q.validate(),
                Err(StudyCatalogError::InvalidLimit { max: 100 })
            ));
        }
        q.limit = None;
        q.study_state = CatalogStudyState::InputChanged;
        assert!(matches!(
            q.validate(),
            Err(StudyCatalogError::InputComparisonUnavailable)
        ));
        assert!(
            serde_json::from_value::<WorkCatalogQuery>(json!({
                "domain":Uuid::from_u128(11),"voiceRole":"all"
            }))
            .is_err()
        );
    }

    #[test]
    fn work_cursor_is_not_a_comment_history_cursor() {
        let q = query().validate().unwrap();
        let last = cursor::EntryPosition {
            created_at: "2026-09-21T00:00:00.000000Z".into(),
            reference: Uuid::from_u128(3),
        };
        let token =
            cursor::encode_for("works", &q.hash, "2026-09-23T00:00:00.000000Z", last).unwrap();
        assert!(matches!(
            cursor::decode_for::<cursor::EntryPosition>("comment-history", &token, &q.hash),
            Err(StudyCatalogError::CursorScopeMismatch)
        ));
    }

    #[test]
    fn title_search_precedes_pagination_and_has_no_full_work_read_loop() {
        let sql = statement(true).unwrap();
        assert!(sql.contains(&super::super::facts_sql()));
        assert!(sql.contains("display_title ILIKE $6"));
        assert!(
            sql.find("display_title ILIKE $6").unwrap()
                < sql.find("ORDER BY work_ref ASC LIMIT $9").unwrap()
        );
        assert!(!sql.contains("LIMIT 100"));
        assert!(!sql.contains("OFFSET "));
        assert!(!sql.contains("$1::uuid[]"));
    }

    #[test]
    fn unfiltered_work_pages_resolve_canonical_titles_after_pagination() {
        let sql = statement(false).unwrap();
        let page = sql.find("work_page AS").unwrap();
        let titles = sql.find("cs_display_titles AS").unwrap();
        let totals = sql.find("work_totals AS").unwrap();
        assert!(page < titles && titles < totals);
        assert!(sql.contains("ARRAY(SELECT work_ref FROM work_page)"));
        assert!(sql.contains("FROM work_page scope"));
        assert!(!sql.contains("FROM cs_title_scope scope\nLEFT JOIN LATERAL"));
    }
}
