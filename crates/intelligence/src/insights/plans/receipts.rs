use linggan_evidence::incremental_comments;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub(super) async fn cancel(
    tx: &mut Transaction<'_, Postgres>,
    content: Uuid,
) -> Result<(), sqlx::Error> {
    let Some((plan, run)) = sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        "UPDATE insights_comment_plan SET status='cancelled',domain_refs='{}',
         blocked_reason='external_scope_lost',next_attempt_at=NULL,updated_at=scope_001_now()
         WHERE content_public_ref=$1 AND status<>'cancelled' RETURNING plan_ref,collection_run_ref",
    )
    .bind(content)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(());
    };
    if let Some(run) = run {
        incremental_comments::stop(tx, run).await?;
        sqlx::query(include_str!("results.sql"))
            .bind(plan)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            "UPDATE insights_comment_plan_attempt SET ended_at=scope_001_now(),
            stop_reason='external_scope_lost' WHERE plan_ref=$1 AND ended_at IS NULL",
        )
        .bind(plan)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

fn retry_minutes(attempts: i32) -> Option<i32> {
    match attempts {
        0 => Some(15),
        1 => Some(120),
        2 => Some(1440),
        _ => None,
    }
}

pub(super) async fn update(
    tx: &mut Transaction<'_, Postgres>,
    plan: Uuid,
) -> Result<(), sqlx::Error> {
    let Some(row)=sqlx::query(
        "SELECT r.run_ref,r.phase,r.control_intent,w.gap_reason,w.checkpoint,
         a.reused,a.target_new_count,p.retry_count,p.signal_ref<>a.signal_ref AS pending,
         EXISTS(SELECT FROM collection_run_order o JOIN collection_work_order_lease l USING(work_order_ref)
                WHERE o.run_ref=r.run_ref AND o.content_public_ref=p.content_public_ref) AS started,
         EXISTS(SELECT FROM insights_dirty WHERE source_kind='external_material' AND subject_ref=p.content_public_ref) AS dirty,
         collection_comment_run_allowed(r.run_ref,NULL) AS permitted
         FROM insights_comment_plan p JOIN insights_comment_plan_attempt a USING(plan_ref)
         JOIN collection_run r ON r.run_ref=a.collection_run_ref
         JOIN collection_run_work w ON w.run_ref=r.run_ref AND w.content_public_ref=p.content_public_ref
         WHERE p.plan_ref=$1 AND a.ended_at IS NULL FOR UPDATE OF p,a")
        .bind(plan).fetch_optional(&mut **tx).await? else {return Ok(())};
    if row.get::<bool, _>("dirty") {
        return Ok(());
    }
    let run: Uuid = row.get("run_ref");
    let (net, submitted): (Option<i64>, Option<i64>) = sqlx::query_as(include_str!("results.sql"))
        .bind(plan)
        .fetch_one(&mut **tx)
        .await?;
    let gap: Option<&str> = row.get("gap_reason");
    let done = row.get::<serde_json::Value, _>("checkpoint")["commentsComplete"] == true;
    let ended = row.get::<&str, _>("phase") == "ended" || done || gap.is_some();
    let reused: bool = row.get("reused");
    let target = row.get::<i32, _>("target_new_count");
    let satisfied = net.is_some_and(|count| count >= i64::from(target));
    let stopped = row.get::<&str, _>("control_intent") == "stopped";
    let pending = row.get::<bool, _>("pending");
    let lost = !reused
        && !ended
        && !row.get::<bool, _>("permitted")
        && row.get::<&str, _>("control_intent") == "running";
    if lost {
        incremental_comments::stop(tx, run).await?;
    }
    if !lost && !ended && !stopped {
        sqlx::query(
            "UPDATE insights_comment_plan SET status=CASE WHEN $2 THEN 'running' ELSE 'queued' END,
           first_collected_count=$3,updated_at=scope_001_now() WHERE plan_ref=$1",
        )
        .bind(plan)
        .bind(row.get::<bool, _>("started"))
        .bind(net)
        .execute(&mut **tx)
        .await?;
        return Ok(());
    }
    let retry = row.get::<i32, _>("retry_count");
    let (outcome, reason, delay) = if lost && satisfied {
        ("partial", "execution_scope_lost", None)
    } else if lost {
        ("blocked", "execution_scope_lost", Some(5))
    } else if stopped && !reused {
        ("failed", "operator_stopped", None)
    } else if gap == Some("access_restricted") {
        ("failed", "access_restricted", None)
    } else if satisfied && gap.is_none() {
        ("satisfied", "target_reached", None)
    } else if done && gap.is_none() && !reused && submitted.is_some() {
        ("exhausted", "visible_traversal_complete", None)
    } else if satisfied {
        // Never request an extra ID when a broken lane already spent the cap.
        ("partial", gap.unwrap_or("discussion_partial"), None)
    } else if reused {
        ("scheduled", "inflight_finished", Some(0))
    } else if let Some(delay) = retry_minutes(retry) {
        (
            "retry_wait",
            gap.unwrap_or("discussion_partial"),
            Some(delay),
        )
    } else {
        ("failed", gap.unwrap_or("retries_exhausted"), None)
    };
    sqlx::query(
        "UPDATE insights_comment_plan_attempt SET ended_at=scope_001_now(),stop_reason=$2
                 WHERE plan_ref=$1 AND ended_at IS NULL",
    )
    .bind(plan)
    .bind(reason)
    .execute(&mut **tx)
    .await?;
    let remaining = (i64::from(target) - net.unwrap_or(0)).max(1) as i32;
    sqlx::query(include_str!("finish.sql"))
        .bind(plan)
        .bind(outcome)
        .bind(reason)
        .bind(delay)
        .bind(pending && !stopped && gap != Some("access_restricted"))
        .bind(net)
        .bind(remaining)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finite_backoff_keeps_accepted_segments() {
        assert_eq!(
            [0, 1, 2, 3, 4].map(retry_minutes),
            [Some(15), Some(120), Some(1440), None, None]
        );
    }
}
