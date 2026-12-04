//! Pick qualified source voices using the existing catalog and its shared like selector.
use super::{CardError, model};
use crate::{
    comment_cleaning::CLEANER_VERSION,
    comment_study_catalog,
    comment_study_source::{
        StudySourceError, StudySourceRole, selected_source_in, selected_source_researchable,
    },
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Postgres, Row, Transaction};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

// This is the fixed maximum in the card response contract, not a metric threshold.
const MAX_SAMPLE_VOICES: usize = 3;

fn candidate_sql() -> String {
    candidate_sql_for("mention.problem_ref=$8", "")
}

// One card batch reads the domain-wide candidate relations once for all of its Problems.
// Rows keep the single-Problem order within each Problem.
fn batch_candidate_sql() -> String {
    candidate_sql_for(
        "mention.problem_ref=ANY($8::uuid[])",
        "mention.problem_ref AS card_problem_ref,",
    )
}

fn candidate_sql_for(problem_filter: &str, problem_column: &str) -> String {
    let order_prefix = if problem_column.is_empty() {
        ""
    } else {
        "mention.problem_ref,"
    };
    format!(
        "{}, {}, eligible AS MATERIALIZED (\
         SELECT * FROM linggan_opportunity_eligible_comments($1,$2::timestamptz,$6,$7)) \
         SELECT {problem_column}q.material_ref,q.content_public_ref,q.comment_external_id,q.exclusion_reason,\
           q.parent_comment_external_id,q.body_state,q.author_external_id,q.work_author_external_id,\
           q.observation_role,q.source_restricted,current.body_text,\
           likes.like_count,first_package.payload->'collectionProtocol' AS collection_protocol,\
           original.body_text IS NOT DISTINCT FROM current.body_text AS same_body \
         FROM qualified q JOIN eligible ON eligible.content_ref=q.content_public_ref \
           AND eligible.comment_external_id=q.comment_external_id \
         JOIN linggan_opportunity_current_comment_mention mention ON mention.content_ref=q.content_public_ref \
           AND mention.comment_external_id=q.comment_external_id AND {problem_filter} \
           AND mention.taxonomy_version=$9 AND mention.excluded_reason IS DISTINCT FROM 'marketing' \
         JOIN linggan_comment_problem_membership membership ON membership.request_ref=mention.source_request_ref \
           AND membership.signal_ordinal=mention.source_signal_ordinal AND membership.created_at<=$2::timestamptz \
         JOIN linggan_material_comment original ON original.material_ref=mention.source_material_ref \
         LEFT JOIN linggan_material_comment current ON current.material_ref=q.material_ref \
         LEFT JOIN linggan_material_comment_first_admission admission \
           ON admission.content_public_ref=q.content_public_ref AND admission.comment_external_id=q.comment_external_id \
         LEFT JOIN linggan_runtime_capture_package first_package ON first_package.package_ref=admission.first_package_ref \
           AND first_package.accepted_at<=$2::timestamptz \
           AND EXISTS (SELECT 1 FROM linggan_material_comment observation \
             WHERE observation.content_public_ref=q.content_public_ref AND observation.comment_external_id=q.comment_external_id \
             AND observation.package_ref=first_package.package_ref AND observation.created_at<=$2::timestamptz) \
         LEFT JOIN like_heads likes ON likes.content_public_ref=q.content_public_ref \
           AND likes.comment_external_id=q.comment_external_id \
         ORDER BY {order_prefix}likes.like_count DESC NULLS LAST,eligible.first_observed_at,\
                  q.content_public_ref,q.comment_external_id",
        comment_study_catalog::opportunity_facts_sql(),
        comment_study_catalog::like_heads_sql()
    )
}

pub(super) type SelectedVoices = (Vec<model::Voice>, BTreeMap<String, usize>);

/// Select sample voices for every Problem of one card batch from a single candidate scan.
pub(super) async fn select_many(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    problems: &[Uuid],
    taxonomy: i64,
    as_of: &str,
    tz: &str,
    basis: &str,
) -> Result<BTreeMap<Uuid, SelectedVoices>, CardError> {
    let rows = sqlx::query(AssertSqlSafe(batch_candidate_sql()))
        .bind(domain)
        .bind(as_of)
        .bind(CLEANER_VERSION)
        .bind(Option::<Uuid>::None)
        .bind(Option::<String>::None)
        .bind(tz)
        .bind(basis)
        .bind(problems)
        .bind(taxonomy)
        .fetch_all(&mut **tx)
        .await?;
    let mut grouped: BTreeMap<Uuid, Vec<sqlx::postgres::PgRow>> = BTreeMap::new();
    for row in rows {
        grouped
            .entry(row.try_get("card_problem_ref")?)
            .or_default()
            .push(row);
    }
    let mut selected = BTreeMap::new();
    for &problem in problems {
        let rows = grouped.remove(&problem).unwrap_or_default();
        selected.insert(problem, select_rows(tx, domain, as_of, rows).await?);
    }
    Ok(selected)
}

async fn select_rows(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    as_of: &str,
    rows: Vec<sqlx::postgres::PgRow>,
) -> Result<SelectedVoices, CardError> {
    let mut voices = Vec::new();
    let mut excluded = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for row in rows {
        if let Some(reason) = row.try_get::<Option<String>, _>("exclusion_reason")? {
            *excluded.entry(reason).or_default() += 1;
            continue;
        }
        if voices.len() == MAX_SAMPLE_VOICES {
            continue;
        }
        if !row.try_get::<bool, _>("same_body")? {
            *excluded.entry("sourceBodyChanged".to_owned()).or_default() += 1;
            continue;
        }
        let content_ref: Uuid = row.try_get("content_public_ref")?;
        let comment_id: String = row.try_get("comment_external_id")?;
        if seen.contains(&(content_ref, comment_id.clone())) {
            continue;
        }
        let source_ref: Uuid = row.try_get("material_ref")?;
        let Some(source) = selected_source_in(
            tx,
            domain,
            content_ref,
            source_ref,
            StudySourceRole::Primary,
            as_of,
        )
        .await?
        else {
            *excluded.entry("sourceUnavailable".to_owned()).or_default() += 1;
            continue;
        };
        seen.insert((content_ref, comment_id.clone()));
        voices.push(model::Voice {
            comment_ref: model::CommentRef {
                content_ref,
                comment_external_id: comment_id,
            },
            text: Some(source.raw_text),
            likes: row.try_get("like_count")?,
            work_id: content_ref,
            tombstone: false,
        });
    }
    Ok((voices, excluded))
}

// A cursor bounds each database fetch; source/context reads are limited to the requested page.
const CANDIDATE_FETCH_SIZE: usize = 128;

pub(super) struct SourceScope<'a> {
    pub domain: Uuid,
    pub problem: Uuid,
    pub taxonomy: i64,
    pub as_of: &'a str,
    pub tz: &'a str,
    pub basis: &'a str,
}

#[derive(Clone, Copy)]
pub(super) enum PageKind {
    Comments,
    Works,
}

pub(super) struct SourcePage {
    pub items: Vec<Value>,
    pub excluded: BTreeMap<String, usize>,
    pub fingerprint: String,
    pub total: usize,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum SourcePageError {
    #[error(transparent)]
    Card(#[from] CardError),
    #[error("opportunity_card_source_selection_changed")]
    SourceSelectionChanged,
}

impl From<sqlx::Error> for SourcePageError {
    fn from(error: sqlx::Error) -> Self {
        Self::Card(CardError::Database(error))
    }
}

impl From<StudySourceError> for SourcePageError {
    fn from(error: StudySourceError) -> Self {
        Self::Card(CardError::Source(error))
    }
}

impl From<serde_json::Error> for SourcePageError {
    fn from(error: serde_json::Error) -> Self {
        Self::Card(CardError::Serialization(error))
    }
}

fn hash_item(hasher: &mut Sha256, item: &impl Serialize) -> Result<(), CardError> {
    let encoded = serde_json::to_vec(item)?;
    let length = u64::try_from(encoded.len()).map_err(|_| CardError::InvalidMetrics)?;
    hasher.update(length.to_be_bytes());
    hasher.update(encoded);
    Ok(())
}

#[derive(Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectionProtocol {
    version: u32,
    sort_mode: Option<String>,
    #[serde(default, skip_serializing_if = "CollectionLimit::is_missing")]
    single_run_limit: CollectionLimit,
    trigger_source: Option<String>,
}

#[derive(Default, Serialize, serde::Deserialize)]
#[serde(untagged)]
enum CollectionLimit {
    Count(u32),
    Uncapped(()),
    #[serde(skip)]
    #[default]
    Missing,
}

impl CollectionLimit {
    fn is_missing(&self) -> bool {
        matches!(self, Self::Missing)
    }
}

#[derive(Default)]
struct CandidateScan {
    hasher: Sha256,
    excluded: BTreeMap<String, usize>,
    comments: Vec<(Uuid, model::Voice, Option<CollectionProtocol>)>,
    comment_keys: BTreeSet<(Uuid, String)>,
    works: BTreeMap<Uuid, Uuid>,
    comment_count: usize,
}

impl CandidateScan {
    fn push(
        &mut self,
        row: sqlx::postgres::PgRow,
        start: usize,
        end: usize,
        kind: PageKind,
    ) -> Result<(), SourcePageError> {
        if let Some(reason) = row.try_get::<Option<String>, _>("exclusion_reason")? {
            *self.excluded.entry(reason).or_default() += 1;
            return Ok(());
        }
        if !row.try_get::<bool, _>("same_body")? {
            *self
                .excluded
                .entry("sourceBodyChanged".to_owned())
                .or_default() += 1;
            return Ok(());
        }
        if !selected_source_researchable(&row)? {
            *self
                .excluded
                .entry("sourceUnavailable".to_owned())
                .or_default() += 1;
            return Ok(());
        }
        let content_ref: Uuid = row.try_get("content_public_ref")?;
        let source_ref: Uuid = row.try_get("material_ref")?;
        let voice = model::Voice {
            comment_ref: model::CommentRef {
                content_ref,
                comment_external_id: row.try_get("comment_external_id")?,
            },
            text: Some(row.try_get::<String, _>("body_text")?),
            likes: row.try_get("like_count")?,
            work_id: content_ref,
            tombstone: false,
        };
        match kind {
            PageKind::Comments => {
                if !self
                    .comment_keys
                    .insert((content_ref, voice.comment_ref.comment_external_id.clone()))
                {
                    return Ok(());
                }
                let protocol = row
                    .try_get::<Option<serde_json::Value>, _>("collection_protocol")?
                    .filter(|value| !value.is_null())
                    .map(serde_json::from_value::<CollectionProtocol>)
                    .transpose()?;
                hash_item(&mut self.hasher, &(&voice, &protocol))?;
                if (start..end).contains(&self.comment_count) {
                    self.comments.push((source_ref, voice, protocol));
                }
                self.comment_count = self
                    .comment_count
                    .checked_add(1)
                    .ok_or(CardError::InvalidMetrics)?;
            }
            PageKind::Works => {
                self.works.entry(content_ref).or_insert(source_ref);
            }
        }
        Ok(())
    }
}

async fn scan_page_candidates(
    tx: &mut Transaction<'_, Postgres>,
    scope: &SourceScope<'_>,
    start: usize,
    limit: usize,
    kind: PageKind,
) -> Result<CandidateScan, SourcePageError> {
    // The fingerprint consumes the complete cursor, even though source context is paged.
    sqlx::query("SET LOCAL cursor_tuple_fraction = 1.0")
        .execute(&mut **tx)
        .await?;
    let statement = format!(
        "DECLARE opportunity_voice_page NO SCROLL CURSOR FOR {}",
        candidate_sql()
    );
    sqlx::query(AssertSqlSafe(statement))
        .bind(scope.domain)
        .bind(scope.as_of)
        .bind(CLEANER_VERSION)
        .bind(Option::<Uuid>::None)
        .bind(Option::<String>::None)
        .bind(scope.tz)
        .bind(scope.basis)
        .bind(scope.problem)
        .bind(scope.taxonomy)
        .execute(&mut **tx)
        .await?;
    let mut scan = CandidateScan::default();
    let end = start.saturating_add(limit);
    let fetch = format!("FETCH FORWARD {CANDIDATE_FETCH_SIZE} FROM opportunity_voice_page");
    loop {
        let rows = sqlx::query(AssertSqlSafe(fetch.as_str()))
            .fetch_all(&mut **tx)
            .await?;
        let fetched = rows.len();
        for row in rows {
            scan.push(row, start, end, kind)?;
        }
        if fetched < CANDIDATE_FETCH_SIZE {
            break;
        }
    }
    sqlx::query("CLOSE opportunity_voice_page")
        .execute(&mut **tx)
        .await?;
    Ok(scan)
}

/// Preserve the shared qualification and complete-result fingerprint while limiting source
/// context reads to the page. The ordered candidate scan is streamed in bounded batches.
pub(super) async fn select_page(
    tx: &mut Transaction<'_, Postgres>,
    scope: &SourceScope<'_>,
    start: usize,
    limit: usize,
    kind: PageKind,
) -> Result<SourcePage, SourcePageError> {
    let scan = scan_page_candidates(tx, scope, start, limit, kind).await?;
    let CandidateScan {
        mut hasher,
        excluded,
        comments,
        works,
        comment_count,
        ..
    } = scan;
    let mut items = Vec::new();
    let total = match kind {
        PageKind::Comments => {
            for (source_ref, voice, protocol) in comments {
                let source = selected_source_in(
                    tx,
                    scope.domain,
                    voice.work_id,
                    source_ref,
                    StudySourceRole::Primary,
                    scope.as_of,
                )
                .await?
                .ok_or(SourcePageError::SourceSelectionChanged)?;
                if voice.text.as_deref() != Some(source.raw_text.as_str()) {
                    return Err(SourcePageError::SourceSelectionChanged);
                }
                let mut item = serde_json::to_value(voice)?;
                item["collectionProtocol"] = serde_json::to_value(protocol)?;
                items.push(item);
            }
            comment_count
        }
        PageKind::Works => {
            for work in works.keys() {
                hash_item(&mut hasher, work)?;
            }
            for (work, source_ref) in works.iter().skip(start).take(limit) {
                selected_source_in(
                    tx,
                    scope.domain,
                    *work,
                    *source_ref,
                    StudySourceRole::Primary,
                    scope.as_of,
                )
                .await?
                .ok_or(SourcePageError::SourceSelectionChanged)?;
                items.push(json!({"workId":work,"basis":"comment_mention"}));
            }
            works.len()
        }
    };
    hash_item(&mut hasher, &excluded)?;
    let fingerprint = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(SourcePage {
        items,
        excluded,
        fingerprint,
        total,
    })
}
