//! Read-only opportunity v2 endpoints consume one PostgreSQL snapshot per response.
mod evidence;
mod item_detail;
pub(super) mod week;

pub use evidence::{
    CommentQuery, PageQuery, read_comments, read_detail, read_detail_for, read_works,
};
pub use item_detail::read_item_detail_for;
pub use week::{read_week, read_week_for};

use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::{
    topic_pool::TopicPoolPolicy,
    v2_refresh::{RECENT_WINDOW_DAYS, VOICES_PER_CARD},
    weekly_selection::{MIN_EXPLORATION, POLICY_VERSION},
};

const SAMPLE_SMALL: i64 = 3;
const MATURITY_DAYS: i64 = 7; // D-076
pub(super) const WITHDRAWN_LABEL: &str = "来源已撤回";

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("query_invalid")]
    Query,
    #[error("week_invalid")]
    Week,
    #[error("invalid_cursor")]
    Cursor,
    #[error("domain_not_found")]
    Domain,
    #[error("problem_not_found")]
    Problem,
    #[error("opportunity_snapshot_unavailable")]
    Snapshot,
    #[error("opportunity_read_database_unavailable")]
    Database(#[from] sqlx::Error),
    #[error("opportunity_read_snapshot_invalid")]
    InvalidSnapshot(#[from] serde_json::Error),
}

type Tx<'a> = Transaction<'a, Postgres>;

async fn begin(db: &Database, domain: Uuid) -> Result<(Tx<'_>, String), ReadError> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    // decisions.sql expands to 100+ InitPlans/SubPlans; PostgreSQL 16 LLVM JIT spends ~10s
    // compiling mostly unexecuted branches for a ~250ms read query once cost crosses jit_above_cost.
    sqlx::query("SET LOCAL jit = off")
        .execute(&mut *tx)
        .await?;
    // Fail closed if the reader cannot see all source withdrawals, as in the v1 read model.
    let filtered: bool = sqlx::query_scalar(
        "SELECT row_security_active('linggan_material_comment_restriction'::regclass)",
    )
    .fetch_one(&mut *tx)
    .await?;
    if filtered {
        return Err(ReadError::Snapshot);
    }
    let name = sqlx::query_scalar(
        "SELECT name FROM observation_domain WHERE domain_ref=$1 AND status='active'",
    )
    .bind(domain)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ReadError::Domain)?;
    Ok((tx, name))
}

struct WeekRules {
    active: TopicPoolPolicy,
    quota: i32,
    rules: Value,
}

// Admin edits target the latest policy. Selection explanations use the version in the receipt.
async fn week_rules(tx: &mut Tx<'_>, domain: Uuid, week: &str) -> Result<WeekRules, sqlx::Error> {
    let row = sqlx::query(
        "WITH active AS (
            SELECT * FROM linggan_topic_pool_policy WHERE domain_ref=$1 ORDER BY version DESC LIMIT 1
         ), draw AS (
            SELECT policy_version, quota, (report #>> '{bucketSummary,policyVersionNo}')::int AS policy_no
            FROM linggan_opportunity_v2_selection_week WHERE domain_ref=$1 AND week=$2::date
         )
         SELECT active.*,draw.policy_version,draw.quota,draw.policy_no,
                frozen.own_hit_min_views AS own, frozen.external_hit_min_likes AS external,
                frozen.cooldown_weeks AS cooldown
         FROM (SELECT 1) base LEFT JOIN active ON true LEFT JOIN draw ON true
         LEFT JOIN linggan_topic_pool_policy frozen ON frozen.domain_ref=$1 AND frozen.version=draw.policy_no",
    )
    .bind(domain)
    .bind(week)
    .fetch_one(&mut **tx)
    .await?;
    let active = if row.try_get::<Option<i32>, _>("version")?.is_some() {
        TopicPoolPolicy::from_row(&row)?
    } else {
        TopicPoolPolicy::default()
    };
    let quota = row
        .try_get::<Option<i32>, _>("quota")?
        .unwrap_or(active.weekly_quota);
    let version: Option<&str> = row.try_get("policy_version")?;
    let defaults = TopicPoolPolicy::default();
    let policy = match (version, row.try_get::<Option<i32>, _>("policy_no")?) {
        (None, _) => Some(&active),
        (_, Some(0)) => Some(&defaults),
        _ => None,
    };
    // Legacy receipts with no identifiable policy cannot substantiate a numeric threshold.
    let own = policy.map(|p| p.own_hit_min_views).or(row.try_get("own")?);
    let external = policy
        .map(|p| p.external_hit_min_likes)
        .or(row.try_get("external")?);
    let cooldown = policy
        .map(|p| p.cooldown_weeks)
        .or(row.try_get("cooldown")?);
    let rules = json!({
        "policyVersion":version.unwrap_or(POLICY_VERSION), "recentWindowDays":RECENT_WINDOW_DAYS,
        "sampleSmallThreshold":SAMPLE_SMALL,"voicesPerCard":VOICES_PER_CARD,
        "externalHitLikes":external,"ownHitReads":own,
        "quota":quota,"minExploration":MIN_EXPLORATION,"cooldownWeeks":cooldown,
        "maturityDays":MATURITY_DAYS,"rankRule":"recent_new_desc_then_total_desc"
    });
    Ok(WeekRules {
        active,
        quota,
        rules,
    })
}

#[derive(Clone, Debug)]
struct Generation {
    id: Uuid,
    as_of: String,
}

async fn generation(tx: &mut Tx<'_>, domain: Uuid) -> Result<Option<Generation>, sqlx::Error> {
    let metadata: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT snapshot_ref, (to_jsonb(computed_at AT TIME ZONE 'UTC') #>> '{}') || 'Z'
         FROM linggan_opportunity_v2_page_generation WHERE domain_ref=$1",
    )
    .bind(domain)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(metadata.map(|(id, as_of)| Generation { id, as_of }))
}

async fn pool_generation(
    tx: &mut Tx<'_>,
    domain: Uuid,
) -> Result<Option<Generation>, sqlx::Error> {
    let metadata: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT snapshot_ref, (to_jsonb(computed_at AT TIME ZONE 'UTC') #>> '{}') || 'Z'
         FROM linggan_topic_pool_candidate_generation WHERE domain_ref=$1",
    )
    .bind(domain)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(metadata.map(|(id, as_of)| Generation { id, as_of }))
}

async fn week_meta(tx: &mut Tx<'_>, value: &str) -> Result<Value, ReadError> {
    if value != "current"
        && !(value.len() == 10
            && value.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 4 | 7) {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            }))
    {
        return Err(ReadError::Week);
    }
    let metadata = sqlx::query_scalar(include_str!("v2_read/week_meta.sql"))
        .bind(value)
        .fetch_optional(&mut **tx)
        .await?;
    metadata.ok_or(ReadError::Week)
}
