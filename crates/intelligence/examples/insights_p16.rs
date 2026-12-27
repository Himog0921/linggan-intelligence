//! Bounded offline pilot. The existing scheduler and Channel B own all decisions.
//! No model transport, capture, action on behalf of an operator, or synthetic answer.
use linggan_intelligence::insights::research::{channel_b, schedule, write};
use linggan_storage_postgres::Database;
use sqlx::Row;
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TAG: &str = "P16-04:offline:v1";
const OPERATING: &str = "00000000-0000-4000-8000-000000000001";

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [mode, domain, ids @ ..] = &args[..] else {
        return Err("expected --preview/--run/--stop domain profile...".into());
    };
    let domain = Uuid::parse_str(domain)?;
    let ids = ids
        .iter()
        .map(|s| Uuid::parse_str(s))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let url = std::env::var("LINGGAN_LOCAL_DATABASE_URL")?;
    let local = url::Url::parse(&url).map_err(|_| "invalid local database")?;
    if local.scheme() != "postgresql"
        || local.host_str() != Some("127.0.0.1")
        || !matches!(local.path(), "/proof" | "/linggan_intelligence_dev")
        || local.query().is_some()
        || local.fragment().is_some()
    {
        return Err("expected the designated local database or restored proof".into());
    }
    let db = Database::connect(&url).await?;
    if mode == "--stop" {
        return stop(&db, domain).await;
    }
    if !matches!(mode.as_str(), "--preview" | "--run") || !(1..=5).contains(&ids.len()) {
        return Err("expected preview or a maximum of five approved profiles".into());
    }
    let purpose = if domain.to_string() == OPERATING {
        "operating"
    } else {
        "expression"
    };
    let valid:i64=sqlx::query_scalar("SELECT count(*) FROM insights_note_semantic_profile p
      JOIN insights_external_scope e ON e.content_public_ref=p.subject_ref AND e.domain_ref=p.domain_ref
      JOIN insights_semantic_evaluation f USING(evaluation_ref)
      JOIN observation_domain d ON d.domain_ref=p.domain_ref
      WHERE p.domain_ref=$1 AND p.profile_ref=ANY($2) AND p.source_kind='external_material'
        AND p.visible AND d.status='active' AND e.role='primary' AND f.facts->>'channel_a_auto'='true'")
      .bind(domain).bind(&ids).fetch_one(db.pool()).await?;
    if usize::try_from(valid)? != ids.len() {
        return Err("ineligible, duplicate or out-of-scope profile".into());
    }
    println!("purpose={purpose} eligible={valid}");
    if mode == "--preview" {
        return Ok(());
    }
    let actor = Uuid::parse_str(&std::env::var("P16_AUTHORIZING_ADMIN")?)?;
    enable(&db, domain, actor, purpose).await?;
    let outcome = consume(&db, domain, &ids, purpose).await;
    stop(&db, domain).await?;
    outcome
}

async fn enable(db: &Database, domain: Uuid, actor: Uuid, purpose: &str) -> Result<()> {
    let outcome = write::record_policy(
        db,
        &write::PolicyCommand {
            event_key: format!("{TAG}:{domain}"),
            domain_ref: domain,
            actor_ref: actor,
            previous_policy_ref: None,
            purpose: purpose.to_owned(),
            read_enabled: true,
            dispatch_enabled: false,
            reason: TAG.to_owned(),
        },
    )
    .await?;
    if !matches!(
        outcome,
        write::WriteOutcome::Accepted(_) | write::WriteOutcome::Duplicate(Some(_))
    ) {
        return Err(format!("policy refused {outcome:?}").into());
    }
    let enabled=sqlx::query("INSERT INTO insights_research_enabled_scope AS s(domain_ref,policy_revision,enabled)
        SELECT p.domain_ref,p.revision,true FROM insights_research_policy_revision p
        WHERE p.domain_ref=$1 AND p.purpose=$2 AND p.reason=$3 AND p.actor_ref=$4
          AND p.read_enabled AND NOT p.dispatch_enabled AND p.revision=1
          AND NOT EXISTS (SELECT FROM insights_research_policy_revision newer WHERE newer.domain_ref=p.domain_ref AND newer.revision>p.revision)
        ON CONFLICT(domain_ref) DO UPDATE SET enabled=true,enabled_at=scope_001_now()
        WHERE NOT s.enabled AND s.policy_revision=excluded.policy_revision")
        .bind(domain).bind(purpose).bind(TAG).bind(actor).execute(db.pool()).await?;
    if enabled.rows_affected() != 1 {
        return Err("pilot does not own the disabled scope".into());
    }
    Ok(())
}

async fn stop(db: &Database, domain: Uuid) -> Result<()> {
    let r = sqlx::query(
        "UPDATE insights_research_enabled_scope s SET enabled=false
        FROM insights_research_policy_revision p WHERE s.domain_ref=$1 AND p.domain_ref=s.domain_ref
        AND s.policy_revision=p.revision AND p.reason=$2 AND s.enabled",
    )
    .bind(domain)
    .bind(TAG)
    .execute(db.pool())
    .await?;
    println!("disabled={}", r.rows_affected());
    Ok(())
}

async fn consume(db: &Database, domain: Uuid, ids: &[Uuid], purpose: &str) -> Result<()> {
    let mut tx = db.pool().begin().await?;
    let works=sqlx::query("INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
       SELECT 'profile',p.profile_ref::text,$3||':'||p.evaluation_ref::text,p.domain_ref,p.subject_ref,p.profile_ref
       FROM insights_note_semantic_profile p JOIN insights_research_active_scope s USING(domain_ref)
       WHERE p.domain_ref=$1 AND p.profile_ref=ANY($2) AND p.visible AND p.source_kind='external_material'
       ON CONFLICT DO NOTHING").bind(domain).bind(ids).bind(TAG).execute(&mut *tx).await?;
    println!("new_work_keys={}", works.rows_affected());
    if purpose == "operating" {
        let comments = sqlx::query(include_str!("insights_p16/comments.sql"))
            .bind(domain)
            .bind(ids)
            .bind(TAG)
            .execute(&mut *tx)
            .await?;
        println!("new_reader_keys={}", comments.rows_affected());
    }
    tx.commit().await?;
    for _ in 0..32 {
        let count = schedule::tick_profiles(db, domain, ids).await?;
        let reused = channel_b::tick_profiles(db, domain, ids).await?;
        println!("applied={count} adopted_legacy={reused}");
        if count == 0 && reused == 0 {
            break;
        }
    }
    let rows = sqlx::query(
        "SELECT lane,state,reason,count(*) AS n FROM insights_research_need
        WHERE domain_ref=$1 AND profile_ref=ANY($2) GROUP BY lane,state,reason ORDER BY 1,2,3",
    )
    .bind(domain)
    .bind(ids)
    .fetch_all(db.pool())
    .await?;
    for row in rows {
        let lane: String = row.try_get("lane")?;
        let state: String = row.try_get("state")?;
        let reason: Option<String> = row.try_get("reason")?;
        let n: i64 = row.try_get("n")?;
        println!("{lane} {state} {reason:?} {n}");
    }
    let left:i64=sqlx::query_scalar("SELECT count(*) FROM insights_research_change WHERE domain_ref=$1 AND profile_ref=ANY($2) AND state IN ('received','retry')")
        .bind(domain).bind(ids).fetch_one(db.pool()).await?;
    if left > 0 {
        return Err(format!("unprocessed changes: {left}").into());
    }
    Ok(())
}
