use super::Change;
use serde_json::Value;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

pub(super) struct Need<'a> {
    pub lane: &'a str,
    pub target: &'a str,
    pub question: &'a str,
    pub input: &'a str,
    pub context: &'a str,
    pub state: &'a str,
    pub reason: Option<&'a str>,
    pub detail: &'a Value,
}

pub(super) async fn record(
    conn: &mut PgConnection,
    change: &Change,
    profile: Uuid,
    revision: i32,
    need: &Need<'_>,
) -> sqlx::Result<(Uuid, String)> {
    let row = sqlx::query(
        "INSERT INTO insights_research_need AS n
        (domain_ref,profile_ref,work_ref,lane,target_key,question_key,input_basis,context_basis,
         policy_revision,state,reason,detail,last_change,supersedes)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,
          (SELECT prior.need_ref FROM insights_research_need prior
           WHERE prior.profile_ref=$2 AND prior.lane=$4 AND prior.target_key=$5 AND prior.question_key=$6
             AND prior.state NOT IN ('superseded','cancelled')
           ORDER BY prior.updated_at DESC,prior.need_ref DESC LIMIT 1))
        ON CONFLICT (domain_ref,profile_ref,work_ref,lane,target_key,question_key,input_basis,
                     context_basis,policy_revision,compatibility)
        DO UPDATE SET last_change=EXCLUDED.last_change,
          state=CASE WHEN n.lane='B' OR n.state IN ('superseded','cancelled','blocked') THEN EXCLUDED.state ELSE n.state END,
          reason=CASE WHEN n.lane='B' OR n.state IN ('superseded','cancelled','blocked') THEN EXCLUDED.reason ELSE n.reason END,
          detail=CASE WHEN n.lane='B' THEN EXCLUDED.detail ELSE n.detail END,
          updated_at=scope_001_now()
        RETURNING need_ref,state",
    )
    .bind(change.domain)
    .bind(profile)
    .bind(change.work)
    .bind(need.lane)
    .bind(need.target)
    .bind(need.question)
    .bind(need.input)
    .bind(need.context)
    .bind(revision)
    .bind(need.state)
    .bind(need.reason)
    .bind(need.detail)
    .bind(change.id)
    .fetch_one(&mut *conn)
    .await?;
    let id: Uuid = row.try_get("need_ref")?;
    let state = row.try_get("state")?;
    sqlx::query(include_str!("supersede_need.sql"))
        .bind(profile)
        .bind(need.lane)
        .bind(need.target)
        .bind(need.question)
        .bind(id)
        .bind(change.id)
        .execute(&mut *conn)
        .await?;
    Ok((id, state))
}
