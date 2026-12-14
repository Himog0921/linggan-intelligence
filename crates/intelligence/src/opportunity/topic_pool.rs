//! Unified multi-source topic pool policy, manual seeds, and candidate snapshot refresh.

use crate::ops_ledger::read::PUBLICATION_FIELDS;
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub const DEFAULT_WEEKLY_QUOTA: i32 = 20;
pub const DEFAULT_OWN_HIT_PCT: i32 = 50;
pub const DEFAULT_EXTERNAL_HIT_PCT: i32 = 30;
pub const DEFAULT_COMMENT_PROBLEM_PCT: i32 = 20;
pub const DEFAULT_OWN_HIT_MIN_VIEWS: i64 = 5_000;
pub const DEFAULT_EXTERNAL_HIT_MIN_LIKES: i64 = 200;
pub const DEFAULT_COOLDOWN_WEEKS: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    OwnHit,
    ExternalHit,
    CommentProblem,
    ManualSeed,
}

impl SourceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OwnHit => "own_hit",
            Self::ExternalHit => "external_hit",
            Self::CommentProblem => "comment_problem",
            Self::ManualSeed => "manual_seed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "own_hit" => Some(Self::OwnHit),
            "external_hit" => Some(Self::ExternalHit),
            "comment_problem" => Some(Self::CommentProblem),
            "manual_seed" => Some(Self::ManualSeed),
            _ => None,
        }
    }

    /// Deterministic ordering when assigning global weekly rank across buckets.
    pub const fn rank_group(self) -> u8 {
        match self {
            Self::ManualSeed => 0,
            Self::OwnHit => 1,
            Self::ExternalHit => 2,
            Self::CommentProblem => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BucketCounts {
    pub own_hit: usize,
    pub external_hit: usize,
    pub comment_problem: usize,
}

impl BucketCounts {
    pub const fn get(&self, kind: SourceKind) -> usize {
        match kind {
            SourceKind::OwnHit => self.own_hit,
            SourceKind::ExternalHit => self.external_hit,
            SourceKind::CommentProblem => self.comment_problem,
            SourceKind::ManualSeed => 0,
        }
    }

    pub fn inc(&mut self, kind: SourceKind) {
        match kind {
            SourceKind::OwnHit => self.own_hit += 1,
            SourceKind::ExternalHit => self.external_hit += 1,
            SourceKind::CommentProblem => self.comment_problem += 1,
            SourceKind::ManualSeed => {}
        }
    }

    pub fn set(&mut self, kind: SourceKind, value: usize) {
        match kind {
            SourceKind::OwnHit => self.own_hit = value,
            SourceKind::ExternalHit => self.external_hit = value,
            SourceKind::CommentProblem => self.comment_problem = value,
            SourceKind::ManualSeed => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicPoolPolicy {
    pub version: i32,
    pub weekly_quota: i32,
    pub own_hit_pct: i32,
    pub external_hit_pct: i32,
    pub comment_problem_pct: i32,
    pub own_hit_min_views: i64,
    pub external_hit_min_likes: i64,
    pub cooldown_weeks: i32,
    pub fallback_order: [SourceKind; 3],
}

impl Default for TopicPoolPolicy {
    fn default() -> Self {
        Self {
            version: 0,
            weekly_quota: DEFAULT_WEEKLY_QUOTA,
            own_hit_pct: DEFAULT_OWN_HIT_PCT,
            external_hit_pct: DEFAULT_EXTERNAL_HIT_PCT,
            comment_problem_pct: DEFAULT_COMMENT_PROBLEM_PCT,
            own_hit_min_views: DEFAULT_OWN_HIT_MIN_VIEWS,
            external_hit_min_likes: DEFAULT_EXTERNAL_HIT_MIN_LIKES,
            cooldown_weeks: DEFAULT_COOLDOWN_WEEKS,
            fallback_order: [
                SourceKind::ExternalHit,
                SourceKind::CommentProblem,
                SourceKind::OwnHit,
            ],
        }
    }
}

impl TopicPoolPolicy {
    /// Allocate `remaining_quota` across the three automated source buckets using
    /// Hamilton's largest-remainder method so targets always sum exactly to `remaining_quota`.
    pub fn bucket_targets(&self, remaining_quota: usize) -> BucketCounts {
        let specs = [
            (SourceKind::OwnHit, usize::try_from(self.own_hit_pct).unwrap_or(0)),
            (
                SourceKind::ExternalHit,
                usize::try_from(self.external_hit_pct).unwrap_or(0),
            ),
            (
                SourceKind::CommentProblem,
                usize::try_from(self.comment_problem_pct).unwrap_or(0),
            ),
        ];
        let mut counts = BucketCounts::default();
        let mut remainders = [(SourceKind::OwnHit, 0usize); 3];
        let mut assigned = 0usize;
        for (idx, (kind, pct)) in specs.iter().enumerate() {
            let numerator = remaining_quota.saturating_mul(*pct);
            let base = numerator / 100;
            counts.set(*kind, base);
            assigned += base;
            remainders[idx] = (*kind, numerator % 100);
        }
        let mut leftover = remaining_quota.saturating_sub(assigned);
        remainders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.rank_group().cmp(&b.0.rank_group())));
        for (kind, _) in remainders {
            if leftover == 0 {
                break;
            }
            counts.inc(kind);
            leftover -= 1;
        }
        counts
    }

    pub async fn load_in(
        tx: &mut Transaction<'_, Postgres>,
        domain: Uuid,
    ) -> Result<Self, sqlx::Error> {
        let row = sqlx::query(
            "SELECT version, weekly_quota, own_hit_pct, external_hit_pct, comment_problem_pct,
                    own_hit_min_views, external_hit_min_likes, cooldown_weeks, fallback_order
             FROM linggan_topic_pool_policy
             WHERE domain_ref = $1
             ORDER BY version DESC
             LIMIT 1",
        )
        .bind(domain)
        .fetch_optional(&mut **tx)
        .await?;
        let Some(row) = row else {
            return Ok(Self::default());
        };
        Self::from_row(&row)
    }

    pub(super) fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        let raw_order: Vec<String> = row.try_get("fallback_order")?;
        let mut parsed = [
            SourceKind::ExternalHit,
            SourceKind::CommentProblem,
            SourceKind::OwnHit,
        ];
        if raw_order.len() == 3 {
            let mapped: Option<Vec<SourceKind>> =
                raw_order.iter().map(|v| SourceKind::parse(v)).collect();
            if let Some(items) = mapped
                && items.len() == 3
            {
                parsed = [items[0], items[1], items[2]];
            }
        }
        Ok(Self {
            version: row.try_get("version")?,
            weekly_quota: row.try_get("weekly_quota")?,
            own_hit_pct: row.try_get("own_hit_pct")?,
            external_hit_pct: row.try_get("external_hit_pct")?,
            comment_problem_pct: row.try_get("comment_problem_pct")?,
            own_hit_min_views: row.try_get("own_hit_min_views")?,
            external_hit_min_likes: row.try_get("external_hit_min_likes")?,
            cooldown_weeks: row.try_get("cooldown_weeks")?,
            fallback_order: parsed,
        })
    }

    pub async fn load(db: &Database, domain: Uuid) -> Result<Self, sqlx::Error> {
        let mut tx = db.pool().begin().await?;
        let policy = Self::load_in(&mut tx, domain).await?;
        tx.commit().await?;
        Ok(policy)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TopicPoolPolicyUpdate {
    pub weekly_quota: i32,
    pub own_hit_pct: i32,
    pub external_hit_pct: i32,
    pub comment_problem_pct: i32,
    pub own_hit_min_views: i64,
    pub external_hit_min_likes: i64,
    pub cooldown_weeks: i32,
    pub fallback_order: Vec<SourceKind>,
}

#[derive(Debug, thiserror::Error)]
pub enum TopicPoolError {
    #[error("policy_invalid: {0}")]
    InvalidPolicy(&'static str),
    #[error("manual_seed_invalid: {0}")]
    InvalidManualSeed(&'static str),
    #[error("manual_seed_week_closed")]
    ManualSeedWeekClosed,
    #[error(transparent)]
    Creation(#[from] crate::content_workbench::WorkbenchError),
    #[error("manual_seed_not_found")]
    ManualSeedNotFound,
    #[error("manual_seed_already_withdrawn")]
    ManualSeedAlreadyWithdrawn,
    #[error("domain_not_found")]
    DomainNotFound,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

pub async fn save_policy_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    member: Option<Uuid>,
    input: &TopicPoolPolicyUpdate,
) -> Result<TopicPoolPolicy, TopicPoolError> {
    if !(1..=100).contains(&input.weekly_quota) {
        return Err(TopicPoolError::InvalidPolicy("weekly_quota must be 1..=100"));
    }
    if !(0..=100).contains(&input.own_hit_pct)
        || !(0..=100).contains(&input.external_hit_pct)
        || !(0..=100).contains(&input.comment_problem_pct)
        || input.own_hit_pct + input.external_hit_pct + input.comment_problem_pct != 100
    {
        return Err(TopicPoolError::InvalidPolicy("bucket percentages must sum to 100"));
    }
    if input.own_hit_min_views < 0 || input.external_hit_min_likes < 0 {
        return Err(TopicPoolError::InvalidPolicy("thresholds must be non-negative"));
    }
    if !(1..=52).contains(&input.cooldown_weeks) {
        return Err(TopicPoolError::InvalidPolicy("cooldown_weeks must be 1..=52"));
    }
    if input.fallback_order.len() != 3
        || !input.fallback_order.contains(&SourceKind::OwnHit)
        || !input.fallback_order.contains(&SourceKind::ExternalHit)
        || !input.fallback_order.contains(&SourceKind::CommentProblem)
    {
        return Err(TopicPoolError::InvalidPolicy(
            "fallback_order must contain own_hit, external_hit, comment_problem",
        ));
    }
    let active_domain: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM observation_domain WHERE domain_ref=$1 AND status='active')",
    )
    .bind(domain)
    .fetch_one(&mut **tx)
    .await?;
    if !active_domain {
        return Err(TopicPoolError::DomainNotFound);
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("topic_pool_policy:{domain}"))
        .execute(&mut **tx)
        .await?;
    let next_version: i32 = sqlx::query_scalar(
        "SELECT coalesce(max(version), 0) + 1 FROM linggan_topic_pool_policy WHERE domain_ref = $1",
    )
    .bind(domain)
    .fetch_one(&mut **tx)
    .await?;
    let fallback_strs: Vec<&'static str> = input.fallback_order.iter().map(|k| k.as_str()).collect();
    sqlx::query(
        "INSERT INTO linggan_topic_pool_policy
            (policy_ref, domain_ref, version, weekly_quota, own_hit_pct, external_hit_pct,
             comment_problem_pct, own_hit_min_views, external_hit_min_likes, cooldown_weeks,
             fallback_order, updated_by_member_ref)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(Uuid::new_v4())
    .bind(domain)
    .bind(next_version)
    .bind(input.weekly_quota)
    .bind(input.own_hit_pct)
    .bind(input.external_hit_pct)
    .bind(input.comment_problem_pct)
    .bind(input.own_hit_min_views)
    .bind(input.external_hit_min_likes)
    .bind(input.cooldown_weeks)
    .bind(&fallback_strs)
    .bind(member)
    .execute(&mut **tx)
    .await?;
    Ok(TopicPoolPolicy {
        version: next_version,
        weekly_quota: input.weekly_quota,
        own_hit_pct: input.own_hit_pct,
        external_hit_pct: input.external_hit_pct,
        comment_problem_pct: input.comment_problem_pct,
        own_hit_min_views: input.own_hit_min_views,
        external_hit_min_likes: input.external_hit_min_likes,
        cooldown_weeks: input.cooldown_weeks,
        fallback_order: [
            input.fallback_order[0],
            input.fallback_order[1],
            input.fallback_order[2],
        ],
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManualSeedInput {
    pub title: String,
    pub angle: Option<String>,
    pub reference_url: Option<String>,
    pub note: Option<String>,
    pub priority_week: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualSeedRecord {
    pub seed_ref: Uuid,
    pub domain_ref: Uuid,
    pub title: String,
    pub angle: Option<String>,
    pub reference_url: Option<String>,
    pub note: Option<String>,
    pub priority_week: Option<String>,
    pub created_by_member_ref: Uuid,
    pub created_by_name: String,
    pub created_at: String,
    pub withdrawn: bool,
}

fn clean_opt(value: Option<&str>, max_chars: usize) -> Result<Option<String>, TopicPoolError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max_chars {
        return Err(TopicPoolError::InvalidManualSeed("field exceeds max length"));
    }
    Ok(Some(trimmed.to_string()))
}

fn is_valid_iso_monday(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let Ok(year) = value[0..4].parse::<i32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<u32>() else {
        return false;
    };
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    if day < 1 || day > max_day {
        return false;
    }
    // Sakamoto's algorithm: 0 = Sunday, 1 = Monday, ..., 6 = Saturday.
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let dow = (y + y / 4 - y / 100 + y / 400 + OFFSETS[(month - 1) as usize] + day as i32) % 7;
    dow == 1
}

pub async fn create_manual_seed_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    member: Uuid,
    input: &ManualSeedInput,
) -> Result<ManualSeedRecord, TopicPoolError> {
    let title = input.title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(TopicPoolError::InvalidManualSeed(
            "title must be 1..=200 characters",
        ));
    }
    let angle = clean_opt(input.angle.as_deref(), 500)?;
    let reference_url = clean_opt(input.reference_url.as_deref(), 2048)?;
    if let Some(url) = reference_url.as_deref() {
        let lower = url.to_ascii_lowercase();
        let valid_scheme = lower.starts_with("http://") || lower.starts_with("https://");
        if !valid_scheme || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(TopicPoolError::InvalidManualSeed(
                "reference_url must be an http or https URL",
            ));
        }
    }
    let note = clean_opt(input.note.as_deref(), 1000)?;
    let priority_week = clean_opt(input.priority_week.as_deref(), 10)?;
    if let Some(week) = priority_week.as_deref()
        && !is_valid_iso_monday(week)
    {
        return Err(TopicPoolError::InvalidManualSeed(
            "priority_week must be an ISO Monday YYYY-MM-DD",
        ));
    }
    let active_domain: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM observation_domain WHERE domain_ref=$1 AND status='active')",
    )
    .bind(domain)
    .fetch_one(&mut **tx)
    .await?;
    if !active_domain {
        return Err(TopicPoolError::DomainNotFound);
    }
    let seed_ref = Uuid::new_v4();
    let row = sqlx::query(
        "INSERT INTO linggan_topic_pool_manual_seed
            (seed_ref, domain_ref, title, angle, reference_url, note, priority_week, created_by_member_ref)
         VALUES ($1, $2, $3, $4, $5, $6, $7::date, $8)
         RETURNING (to_jsonb(created_at AT TIME ZONE 'UTC') #>> '{}') || 'Z' AS created_at",
    )
    .bind(seed_ref)
    .bind(domain)
    .bind(title)
    .bind(&angle)
    .bind(&reference_url)
    .bind(&note)
    .bind(&priority_week)
    .bind(member)
    .fetch_one(&mut **tx)
    .await?;
    let created_by_name: String = sqlx::query_scalar(
        "SELECT display_name FROM linggan_ops_member WHERE member_ref = $1",
    )
    .bind(member)
    .fetch_one(&mut **tx)
    .await?;
    Ok(ManualSeedRecord {
        seed_ref,
        domain_ref: domain,
        title: title.to_string(),
        angle,
        reference_url,
        note,
        priority_week,
        created_by_member_ref: member,
        created_by_name,
        created_at: row.try_get("created_at")?,
        withdrawn: false,
    })
}

pub async fn withdraw_manual_seed_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    seed_ref: Uuid,
    member: Uuid,
    reason: Option<&str>,
) -> Result<(), TopicPoolError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_topic_pool_manual_seed WHERE domain_ref=$1 AND seed_ref=$2)",
    )
    .bind(domain)
    .bind(seed_ref)
    .fetch_one(&mut **tx)
    .await?;
    if !exists {
        return Err(TopicPoolError::ManualSeedNotFound);
    }
    let reason = clean_opt(reason, 500)?;
    let inserted = sqlx::query(
        "INSERT INTO linggan_topic_pool_manual_seed_withdrawal
            (seed_ref, withdrawn_by_member_ref, reason)
         VALUES ($1, $2, $3)
         ON CONFLICT (seed_ref) DO NOTHING",
    )
    .bind(seed_ref)
    .bind(member)
    .bind(&reason)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(TopicPoolError::ManualSeedAlreadyWithdrawn);
    }
    Ok(())
}

pub async fn list_manual_seeds_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
) -> Result<Vec<ManualSeedRecord>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT ms.seed_ref, ms.domain_ref, ms.title, ms.angle, ms.reference_url, ms.note,
                to_char(ms.priority_week, 'YYYY-MM-DD') AS priority_week,
                ms.created_by_member_ref, m.display_name AS created_by_name,
                (to_jsonb(ms.created_at AT TIME ZONE 'UTC') #>> '{}') || 'Z' AS created_at,
                (w.seed_ref IS NOT NULL) AS withdrawn
         FROM linggan_topic_pool_manual_seed ms
         JOIN linggan_ops_member m ON m.member_ref = ms.created_by_member_ref
         LEFT JOIN linggan_topic_pool_manual_seed_withdrawal w ON w.seed_ref = ms.seed_ref
         WHERE ms.domain_ref = $1
         ORDER BY (w.seed_ref IS NOT NULL), ms.priority_week NULLS LAST, ms.created_at DESC, ms.seed_ref",
    )
    .bind(domain)
    .fetch_all(&mut **tx)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(ManualSeedRecord {
                seed_ref: r.try_get("seed_ref")?,
                domain_ref: r.try_get("domain_ref")?,
                title: r.try_get("title")?,
                angle: r.try_get("angle")?,
                reference_url: r.try_get("reference_url")?,
                note: r.try_get("note")?,
                priority_week: r.try_get("priority_week")?,
                created_by_member_ref: r.try_get("created_by_member_ref")?,
                created_by_name: r.try_get("created_by_name")?,
                created_at: r.try_get("created_at")?,
                withdrawn: r.try_get("withdrawn")?,
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidatePoolRefresh {
    pub changed: bool,
    pub snapshot_ref: Uuid,
    pub counts: Value,
}

/// Refresh the unified multi-source candidate pool for one domain using PostgreSQL's clock.
pub async fn refresh_topic_pool_candidates(
    db: &Database,
    domain: Uuid,
) -> Result<CandidatePoolRefresh, sqlx::Error> {
    refresh_topic_pool_candidates_at(db, domain, None).await
}

pub async fn refresh_topic_pool_candidates_at(
    db: &Database,
    domain: Uuid,
    as_of: Option<&str>,
) -> Result<CandidatePoolRefresh, sqlx::Error> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("LOCK TABLE linggan_topic_pool_candidate IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    let as_of: String =
        sqlx::query_scalar("SELECT coalesce($1::timestamptz, clock_timestamp())::text")
            .bind(as_of)
            .fetch_one(&mut *tx)
            .await?;
    let policy = TopicPoolPolicy::load_in(&mut tx, domain).await?;
    let sql =
        include_str!("topic_pool/refresh.sql").replace("{publication_fields}", PUBLICATION_FIELDS);
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(domain)
        .bind(&as_of)
        .bind(policy.own_hit_min_views)
        .bind(policy.external_hit_min_likes)
        .fetch_one(&mut *tx)
        .await?;
    let refresh = CandidatePoolRefresh {
        changed: row.try_get("changed")?,
        snapshot_ref: row.try_get("snapshot_ref")?,
        counts: row.try_get("counts")?,
    };
    tx.commit().await?;
    Ok(refresh)
}

/// Active domains eligible for multi-source topic pool refresh and weekly selection.
pub async fn active_domains(db: &Database) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT domain_ref FROM observation_domain WHERE status = 'active' ORDER BY domain_ref",
    )
    .fetch_all(db.pool())
    .await
}

#[cfg(test)]
mod postgres_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hamilton_bucket_targets_sum_to_quota() {
        let policy = TopicPoolPolicy::default();
        assert_eq!(
            policy.bucket_targets(20),
            BucketCounts {
                own_hit: 10,
                external_hit: 6,
                comment_problem: 4,
            }
        );
        assert_eq!(
            policy.bucket_targets(18),
            BucketCounts {
                own_hit: 9,
                external_hit: 5,
                comment_problem: 4,
            }
        );
        assert_eq!(
            policy.bucket_targets(8),
            BucketCounts {
                own_hit: 4,
                external_hit: 2,
                comment_problem: 2,
            }
        );
        for q in 0..=50 {
            let b = policy.bucket_targets(q);
            assert_eq!(b.own_hit + b.external_hit + b.comment_problem, q);
        }
    }

    #[test]
    fn validates_iso_monday_without_sql() {
        assert!(is_valid_iso_monday("2026-11-09"));
        assert!(is_valid_iso_monday("2026-12-07"));
        assert!(is_valid_iso_monday("2024-02-26"));
        assert!(!is_valid_iso_monday("2026-11-10")); // Tuesday
        assert!(!is_valid_iso_monday("2026-02-30")); // impossible date
        assert!(!is_valid_iso_monday("2025-02-29")); // non-leap year
        assert!(!is_valid_iso_monday("not-a-date"));
    }
}
