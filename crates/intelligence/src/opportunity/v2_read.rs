//! Read-only opportunity v2 endpoints consume one PostgreSQL snapshot per response.
mod evidence;
pub(super) mod week;

pub use evidence::{
    CommentQuery, PageQuery, read_comments, read_detail, read_detail_for, read_works,
};
pub use week::{read_week, read_week_for};

use crate::{comment_study_source::ADHD_DOMAIN_REF, ops_ledger::XHS_HIT_VIEW_THRESHOLD};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    v2_refresh::{RECENT_WINDOW_DAYS, VOICES_PER_CARD},
    weekly_selection::{COOLDOWN_WEEKS, MIN_EXPLORATION, POLICY_VERSION},
};

const SAMPLE_SMALL: i64 = 3;
const EXTERNAL_HIT_LIKES: i64 = 200; // DEC-0009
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
    // D-078; even valid IDs for other local domains must not read the first release.
    if domain.to_string() != ADHD_DOMAIN_REF {
        return Err(ReadError::Domain);
    }
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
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

fn rules(version: &str, quota: i32) -> Value {
    json!({
        "policyVersion":version, "recentWindowDays":RECENT_WINDOW_DAYS,
        "sampleSmallThreshold":SAMPLE_SMALL,"voicesPerCard":VOICES_PER_CARD,
        "externalHitLikes":EXTERNAL_HIT_LIKES,"ownHitReads":XHS_HIT_VIEW_THRESHOLD,
        "quota":quota,"minExploration":MIN_EXPLORATION,"cooldownWeeks":COOLDOWN_WEEKS,
        "maturityDays":MATURITY_DAYS,"rankRule":"recent_new_desc_then_total_desc"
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
