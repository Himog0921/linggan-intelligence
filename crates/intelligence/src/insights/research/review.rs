//! Member annotations and proposals. Only Owner decisions can append reviewed judgments.
mod coverage;
mod decision;
mod policy;
use super::{read::ReadError, topics};
use crate::insights::discovery::Viewer;
pub use coverage::coverage;
pub use decision::{Decision, decide};
pub use policy::{PolicyUpdate, policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

type Result<T> = std::result::Result<T, ReadError>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    revision: String,
    kind: String,
    reason: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    revision: String,
    evidence_ref: Uuid,
    question: String,
    claim: String,
    conditions: String,
    sample_range: String,
    alternative: String,
    discriminator: String,
    next_check: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    revision: String,
    topic_ref: Uuid,
    evidence_ref: Uuid,
    role: String,
}

fn valid(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains('\0') && s.chars().count() <= 1000
}
fn id(row: &Value, key: &str) -> Result<Uuid> {
    row[key]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or(ReadError::NotVisible)
}
fn check(row: &Value, revision: &str) -> Result<()> {
    if row["revision"] != revision {
        return Err(ReadError::VersionChanged);
    }
    Ok(())
}
fn evidence(topic: &Value) -> impl Iterator<Item = &Value> {
    topic["evidence"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| {
            matches!(
                e["role"].as_str(),
                Some("support" | "counter" | "limit" | "context")
            ) && e["quote"].as_str().is_some_and(valid_quote)
                && e["profile_ref"].is_string()
        })
}
fn valid_quote(s: &str) -> bool {
    !s.trim().is_empty()
}
async fn begin(v: &Viewer) -> Result<sqlx::Transaction<'_, sqlx::Postgres>> {
    let mut tx = v.db.pool().begin().await?;
    sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
    Ok(tx)
}
pub async fn detail(v: &Viewer, topic: Uuid) -> Result<Value> {
    let mut tx = begin(v).await?;
    let mut value = topics::load(&mut tx, v, topic).await?;
    let refs: Vec<Uuid> = evidence(&value)
        .filter_map(|e| id(e, "evidence_ref").ok())
        .collect();
    super::materials::bind_topic_quotes(&mut tx, v, id(&value, "domain_ref")?, &refs, &mut value)
        .await?;
    let mut questions: Vec<Value> = sqlx::query_scalar(
       "SELECT jsonb_build_object('question_ref',q.question_ref,'question',q.proposal->>'question')
        FROM insights_review_question q WHERE q.domain_ref=$1 AND q.topic_ref=$2 AND q.evidence_ref=ANY($3)
        ORDER BY q.as_of DESC,q.question_ref")
        .bind(id(&value,"domain_ref")?).bind(topic).bind(&refs).fetch_all(&mut *tx).await?;
    // An observation can link a second task. It never grants access to the original judgment.
    let linked: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT q.question_ref FROM insights_review_question q
         JOIN insights_review_observation o USING(question_ref)
         WHERE q.domain_ref=$1 AND q.topic_ref<>$2 AND o.topic_ref=$2 AND o.evidence_ref=ANY($3)
         ORDER BY q.question_ref",
    )
    .bind(id(&value, "domain_ref")?)
    .bind(topic)
    .bind(&refs)
    .fetch_all(&mut *tx)
    .await?;
    for question in linked {
        match coverage::load(&mut tx, v, question, false).await {
            Ok(view) => {
                questions.push(json!({"question_ref":question,"question":view["question"]}))
            }
            Err(ReadError::NotVisible | ReadError::Forbidden) => continue,
            Err(error) => return Err(error),
        }
    }
    value["questions"] = json!(questions);
    if v.members.is_none() {
        let rows:Vec<Value>=sqlx::query_scalar(
            "SELECT jsonb_build_object('kind',kind,'reason',reason,'recorded_at',recorded_at)
             FROM insights_topic_feedback WHERE topic_ref=$1 AND topic_revision=$2 ORDER BY recorded_at DESC")
            .bind(topic).bind(value["revision"].as_str()).fetch_all(&mut *tx).await?;
        value["feedback"] = json!(rows);
    }
    tx.commit().await?;
    Ok(value)
}
pub async fn bookmark(v: &Viewer, topic: Uuid, revision: &str, save: bool) -> Result<Value> {
    let mut tx = begin(v).await?;
    check(&topics::load(&mut tx, v, topic).await?, revision)?;
    let sql = if save {
        "INSERT INTO insights_topic_bookmark(member_ref,topic_ref) VALUES($1,$2) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM insights_topic_bookmark WHERE member_ref=$1 AND topic_ref=$2"
    };
    sqlx::query(sql)
        .bind(v.member)
        .bind(topic)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(json!({"topic_ref":topic,"bookmarked":save}))
}
pub async fn feedback(v: &Viewer, topic: Uuid, f: Feedback) -> Result<Value> {
    if !matches!(
        f.kind.as_str(),
        "misassigned" | "mixed_people" | "not_transferable"
    ) || !valid(&f.reason)
    {
        return Err(ReadError::Invalid);
    }
    let mut tx = begin(v).await?;
    check(&topics::load(&mut tx, v, topic).await?, &f.revision)?;
    let reference:Uuid=sqlx::query_scalar("WITH created AS (
       INSERT INTO insights_topic_feedback(member_ref,topic_ref,topic_revision,kind,reason)
       SELECT $1,$2,$3,$4,$5 WHERE NOT EXISTS (SELECT FROM insights_topic_feedback
       WHERE member_ref=$1 AND topic_ref=$2 AND topic_revision=$3 AND kind=$4 AND reason=$5) RETURNING feedback_ref)
       SELECT feedback_ref FROM created UNION ALL SELECT feedback_ref FROM insights_topic_feedback
       WHERE member_ref=$1 AND topic_ref=$2 AND topic_revision=$3 AND kind=$4 AND reason=$5 LIMIT 1")
       .bind(v.member).bind(topic).bind(f.revision).bind(f.kind).bind(f.reason.trim()).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"feedback_ref":reference}))
}
pub async fn propose(v: &Viewer, topic: Uuid, p: Proposal) -> Result<Value> {
    if ![
        &p.question,
        &p.claim,
        &p.conditions,
        &p.sample_range,
        &p.alternative,
        &p.discriminator,
        &p.next_check,
    ]
    .iter()
    .all(|s| valid(s))
    {
        return Err(ReadError::Invalid);
    }
    let mut tx = begin(v).await?;
    let current = topics::load(&mut tx, v, topic).await?;
    check(&current, &p.revision)?;
    if !evidence(&current)
        .any(|e| e["evidence_ref"] == json!(p.evidence_ref) && e["role"] == "support")
    {
        return Err(ReadError::Invalid);
    }
    let question:Uuid=sqlx::query_scalar("INSERT INTO insights_review_question(member_ref,domain_ref,topic_ref,evidence_ref,proposal)
        VALUES($1,$2,$3,$4,$5) RETURNING question_ref")
       .bind(v.member).bind(id(&current,"domain_ref")?).bind(topic).bind(p.evidence_ref).bind(json!(p)).fetch_one(&mut *tx).await?;
    add(&mut tx, v, question, topic, p.evidence_ref, "support").await?;
    tx.commit().await?;
    Ok(json!({"question_ref":question}))
}
async fn add(
    conn: &mut PgConnection,
    v: &Viewer,
    q: Uuid,
    t: Uuid,
    e: Uuid,
    role: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO insights_review_observation(question_ref,topic_ref,member_ref,evidence_ref,role)
      VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
      .bind(q).bind(t).bind(v.member).bind(e).bind(role).execute(conn).await?;
    Ok(())
}
pub async fn observe(v: &Viewer, q: Uuid, o: Observation) -> Result<Value> {
    if !matches!(o.role.as_str(), "support" | "limit" | "counter" | "context") {
        return Err(ReadError::Invalid);
    }
    let mut tx = begin(v).await?;
    let state = coverage::load(&mut tx, v, q, true).await?;
    check(&state, &o.revision)?;
    let t = topics::load(&mut tx, v, o.topic_ref).await?;
    if state["domain_ref"] != t["domain_ref"]
        || !evidence(&t).any(|e| {
            e["evidence_ref"] == json!(o.evidence_ref)
                && (o.role != "support" || e["role"] == "support")
        })
    {
        return Err(ReadError::Invalid);
    }
    add(&mut tx, v, q, o.topic_ref, o.evidence_ref, &o.role).await?;
    let new = coverage::load(&mut tx, v, q, false).await?;
    if !new["observations"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|e| e["evidence_ref"] == json!(o.evidence_ref) && e["role"] == o.role)
    {
        return Err(ReadError::VersionChanged);
    }
    tx.commit().await?;
    Ok(json!({"question_ref":q,"revision":new["revision"]}))
}
