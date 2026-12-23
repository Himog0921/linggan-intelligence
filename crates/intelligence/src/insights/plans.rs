//! Intent, capacity, execution and accepted results are separate facts.
//! Projection sync runs in the same transaction as its input cursor.
mod receipts;
mod scheduler;

use linggan_storage_postgres::Database;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub use scheduler::tick;

fn target(total: Option<i64>, n: i64, refresh: bool) -> i32 {
    let desired = total.unwrap_or(30).min(100);
    let gap = (desired - n).max(0) as i32;
    gap.max(if refresh || gap == 0 { 30 } else { 0 })
}

fn reason(total: Option<i64>, n: i64, signal: bool, historical: bool) -> (&'static str, i32) {
    match total {
        Some(100..) if n < 10 => ("low_sample", 0),
        _ if signal => ("growth", 1),
        Some(100..) if n < 100 => ("expand", 2),
        None if n == 0 => ("probe", 3),
        None => ("unknown_total", 3),
        Some(t) if t > n => ("visible_gap", 3),
        Some(0) if n == 0 && historical => ("inspection", 5),
        _ => ("refresh", 4),
    }
}

pub async fn sync(tx: &mut Transaction<'_, Postgres>, content: Uuid) -> Result<(), sqlx::Error> {
    let row = sqlx::query(include_str!("plans/sync.sql"))
        .bind(content)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(row) = row else {
        return receipts::cancel(tx, content).await;
    };
    let total: Option<i64> = row.try_get("total")?;
    let n: i64 = row.try_get("n")?;
    let historical = row.get("historical");
    let existing = row.get::<Option<Uuid>, _>("plan_ref").is_some();
    let previous: Option<i64> = row.get("prior_total");
    let crossed = existing
        && row.get::<bool, _>("independent_total")
        && total.is_some_and(|t| t >= 100)
        && previous.is_none_or(|t| t < 100);
    let signal = existing
        && (row.get::<Option<bool>, _>("new_comments") == Some(true)
            || row.get::<Option<bool>, _>("growth") == Some(true)
            || row.get::<Option<&str>, _>("status") == Some("cancelled"));
    if existing && !signal && !row.get::<bool, _>("changed") {
        return Ok(());
    }
    let (cause, priority) = reason(total, n, signal, historical);
    let count = target(total, n, signal || historical || row.get("visited"));
    sqlx::query(include_str!("plans/upsert.sql"))
        .bind(content)
        .bind(row.get::<Vec<Uuid>, _>("domains"))
        .bind(row.get::<Uuid, _>("evaluation_ref"))
        .bind(total)
        .bind(row.get::<Option<i64>, _>("discovery"))
        .bind(row.get::<Option<i64>, _>("detail"))
        .bind(n)
        .bind(row.try_get::<i64, _>("h")?)
        .bind(row.get::<i64, _>("independent"))
        .bind(cause)
        .bind(priority)
        .bind(count)
        .bind(signal)
        .bind(crossed)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn retry(db: &Database, plan: Uuid, domain: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("UPDATE insights_comment_plan SET status='scheduled',
       next_attempt_at=scope_001_now(),updated_at=scope_001_now(),retry_count=0,
       blocked_reason=NULL,trigger_kind='operator_retry',signal_ref=gen_random_uuid()
       WHERE plan_ref=$1 AND $2=ANY(domain_refs) AND status IN ('failed','partial','blocked','retry_wait')
       AND EXISTS (SELECT 1 FROM insights_external_scope e WHERE e.content_public_ref=insights_comment_plan.content_public_ref AND e.domain_ref=$2) RETURNING next_attempt_at::text")
      .bind(plan).bind(domain).fetch_optional(db.pool()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expansion_refresh_and_precedence() {
        for (total, n, refresh, expected) in [
            (Some(300), 30, false, 70),
            (Some(300), 5, true, 95),
            (Some(300), 100, true, 30),
            (Some(0), 0, true, 30),
            (Some(23), 10, false, 13),
            (Some(23), 10, true, 30),
            (None, 0, false, 30),
            (None, 5, false, 25),
            (None, 99, true, 30),
            (Some(i64::MAX), 99, false, 1),
        ] {
            assert_eq!(target(total, n, refresh), expected);
        }
        assert_eq!(reason(Some(100), 9, true, false), ("low_sample", 0));
        assert_eq!(reason(Some(100), 10, false, false), ("expand", 2));
        assert_eq!(reason(Some(0), 0, false, true), ("inspection", 5));
        assert_eq!(reason(None, 0, false, true), ("probe", 3));
    }
}
