use super::{evaluate, plans};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;
type Tx<'a> = Transaction<'a, Postgres>;
type Result<T> = std::result::Result<T, sqlx::Error>;
const EXTERNAL: &str = "external_material";

async fn schedule(tx: &mut Tx<'_>, domain: Option<Uuid>) -> Result<()> {
    let seeded=sqlx::query("INSERT INTO insights_domain_thresholds(domain_ref,rule_version,config,lexicon_version,reason)
 SELECT domain_ref,'1.2',$1,'1','V1.2 初始规则' FROM observation_domain d
 WHERE NOT EXISTS(SELECT FROM insights_domain_thresholds r WHERE r.domain_ref=d.domain_ref)
 ON CONFLICT DO NOTHING").bind(serde_json::from_str::<Value>(include_str!("defaults.json")).unwrap()).execute(&mut **tx).await?;
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM insights_projection_run WHERE stage IN ('queued','running'))",
    )
    .fetch_one(&mut **tx)
    .await?
    {
        return Ok(());
    }
    sqlx::query("INSERT INTO insights_dirty SELECT source_kind,subject_ref,scope_001_now()
 FROM insights_note_semantic_profile p JOIN insights_semantic_evaluation e USING(evaluation_ref)
 WHERE visible AND source_kind='own_publication' AND facts->>'maturity_state'='immature'
 AND (facts->>'due_date')::date<=(scope_001_now() AT TIME ZONE 'Asia/Shanghai')::date ON CONFLICT DO NOTHING")
 .execute(&mut **tx).await?;
    let mode=sqlx::query_scalar::<_,String>("SELECT CASE WHEN $1 OR NOT EXISTS(SELECT FROM insights_projection_run
 WHERE stage='completed' AND mode='full' AND domain_ref IS NULL AND finished_at>scope_001_now()-interval '1 day')
 THEN 'full' ELSE 'incremental' END").bind(seeded.rows_affected()>0).fetch_one(&mut **tx).await?;
    sqlx::query(
        "INSERT INTO insights_projection_run(mode,domain_ref) SELECT $1,$2 WHERE $1='full'
 OR EXISTS(SELECT FROM insights_dirty) OR NOT EXISTS(SELECT FROM insights_projection_run
 WHERE mode='incremental' AND finished_at>scope_001_now()-interval '5 minutes')",
    )
    .bind(mode)
    .bind(domain)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn start(tx: &mut Tx<'_>, r: &PgRow) -> Result<()> {
    let id: Uuid = r.get("run_ref");
    let n = if r.get::<&str, _>("mode") == "incremental" {
        sqlx::query("INSERT INTO insights_run_item SELECT $1,subject_ref,source_kind FROM insights_dirty WHERE changed_at<=$2::timestamptz")
 .bind(id).bind(r.get::<String,_>("as_of")).execute(&mut **tx).await?
    } else {
        sqlx::query(include_str!("queue.sql"))
            .bind(id)
            .bind(r.get::<Option<Uuid>, _>("domain_ref"))
            .execute(&mut **tx)
            .await?
    };
    sqlx::query("UPDATE insights_projection_run SET total=$2,stage='running' WHERE run_ref=$1")
        .bind(id)
        .bind(n.rows_affected() as i64)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn save(
    tx: &mut Tx<'_>,
    kind: &str,
    row: &PgRow,
    cutoff: &str,
    facts: &Value,
) -> Result<bool> {
    let subject: Uuid = row.try_get("subject_ref")?;
    let domain: Uuid = row.try_get("domain_ref")?;
    let first: String = row.try_get("first_seen_at")?;
    let version: String = row.try_get("rule_version")?;
    let fingerprint =
        crate::research_text::content_hash(&json!([version, domain, subject, facts]).to_string());
    // A ledger transfer changes the viewing domain, not the publication identity.
    if kind == "own_publication" {
        sqlx::query(
            "UPDATE insights_note_semantic_profile SET domain_ref=$1
            WHERE source_kind='own_publication' AND subject_ref=$2 AND domain_ref<>$1",
        )
        .bind(domain)
        .bind(subject)
        .execute(&mut **tx)
        .await?;
    }
    let profile: Uuid = sqlx::query_scalar(
        "INSERT INTO insights_note_semantic_profile AS p
 (domain_ref,source_kind,subject_ref,first_seen_at,event_at,last_material_change_at)
 VALUES($1,$2,$3,$4::timestamptz,$4::timestamptz,$4::timestamptz)
 ON CONFLICT(domain_ref,source_kind,subject_ref) DO UPDATE SET visible=true RETURNING profile_ref",
    )
    .bind(domain)
    .bind(kind)
    .bind(subject)
    .bind(first)
    .fetch_one(&mut **tx)
    .await?;
    let change = sqlx::query(include_str!("save.sql"))
        .bind(profile)
        .bind(fingerprint)
        .bind(version)
        .bind(facts)
        .bind(cutoff)
        .execute(&mut **tx)
        .await?;
    Ok(change.rows_affected() == 0)
}

async fn batch(tx: &mut Tx<'_>, run: &PgRow, kind: &str, ids: &[Uuid]) -> Result<()> {
    let id: Uuid = run.get("run_ref");
    let preview = run.get::<&str, _>("mode") == "preview";
    let domain: Option<Uuid> = run.get("domain_ref");
    let cutoff = run.get::<String, _>("as_of");
    let config: Option<Value> = run.get("config");
    let own = kind != EXTERNAL;
    let sql = if own {
        include_str!("own.sql").replace("{fields}", crate::ops_ledger::read::PUBLICATION_FIELDS)
    } else {
        include_str!("external.sql").into()
    };
    let query = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(ids)
        .bind(&cutoff)
        .bind(domain);
    let query = if own { query.bind(&config) } else { query };
    let rows = query.fetch_all(&mut **tx).await?;
    let mut distribution: Value = run.get("distribution");
    let mut reused = 0i64;
    let mut included = std::collections::BTreeSet::new();
    let mut kept = vec![];
    for row in &rows {
        let subject: Uuid = row.get("subject_ref");
        included.insert(subject);
        let facts = evaluate::evaluate(row, own, config.as_ref())?;
        for key in ["external_tier", "own_perf_tier", "cover_ctr_tier"] {
            if let Some(t) = facts[key].as_str() {
                distribution[key][t] = json!(distribution[key][t].as_i64().unwrap_or(0) + 1);
            }
        }
        if !preview {
            reused += i64::from(save(tx, kind, row, &cutoff, &facts).await?);
            kept.push(format!("{}:{}", row.get::<Uuid, _>("domain_ref"), subject));
        }
    }
    if !preview {
        sqlx::query("WITH removed AS (UPDATE insights_note_semantic_profile SET visible=false
    WHERE source_kind=$1 AND subject_ref=ANY($2) AND visible AND ($3::uuid IS NULL OR domain_ref=$3)
    AND NOT (domain_ref::text||':'||subject_ref::text=ANY($4)) RETURNING profile_ref)
    UPDATE insights_research_request SET status='blocked',ended_at=scope_001_now(),reason='scope_changed'
    WHERE status='pending' AND profile_ref IN(SELECT profile_ref FROM removed)")
   .bind(kind).bind(ids).bind(domain).bind(kept).execute(&mut **tx).await?;
        if !own {
            for subject in ids {
                plans::sync(tx, *subject).await?;
            }
        }
        if domain.is_none() {
            sqlx::query("DELETE FROM insights_dirty WHERE source_kind=$1 AND subject_ref=ANY($2) AND changed_at<=$3::timestamptz")
   .bind(kind).bind(ids).bind(&cutoff).execute(&mut **tx).await?;
        }
    }
    sqlx::query(
        "DELETE FROM insights_run_item WHERE run_ref=$1 AND source_kind=$2 AND subject_ref=ANY($3)",
    )
    .bind(id)
    .bind(kind)
    .bind(ids)
    .execute(&mut **tx)
    .await?;
    sqlx::query("UPDATE insights_projection_run SET processed=processed+$2,reused=reused+$3,distribution=$4,
  cursor_ref=$5,excluded=excluded+$6 WHERE run_ref=$1")
  .bind(id).bind(ids.len() as i64).bind(reused).bind(distribution).bind(ids.last().copied())
  .bind((ids.len()-included.len()) as i64).execute(&mut **tx).await?;
    Ok(())
}

pub async fn advance(db: &Database, domain: Option<Uuid>) -> Result<()> {
    for _ in 0..12 {
        let mut tx = db.pool().begin().await?;
        schedule(&mut tx, domain).await?;
        let Some(run) = sqlx::query(
            "SELECT *,cutoff::text AS as_of FROM insights_projection_run
   WHERE stage IN ('queued','running') ORDER BY cutoff,run_ref LIMIT 1 FOR UPDATE SKIP LOCKED",
        )
        .fetch_optional(&mut *tx)
        .await?
        else {
            tx.commit().await?;
            break;
        };
        let id: Uuid = run.get("run_ref");
        if run.get::<&str, _>("stage") == "queued" {
            start(&mut tx, &run).await?;
        }
        let items:Vec<(String,Uuid)>=sqlx::query_as("SELECT source_kind,subject_ref FROM insights_run_item WHERE run_ref=$1 ORDER BY source_kind,subject_ref LIMIT 200")
    .bind(id).fetch_all(&mut *tx).await?;
        if let Some((kind, _)) = items.first() {
            let ids = items
                .iter()
                .take_while(|x| &x.0 == kind)
                .map(|x| x.1)
                .collect::<Vec<_>>();
            // Keep the initial run and its worklist when the very first batch fails.
            sqlx::query("SAVEPOINT projection_batch")
                .execute(&mut *tx)
                .await?;
            if let Err(e) = batch(&mut tx, &run, kind, &ids).await {
                sqlx::query("ROLLBACK TO SAVEPOINT projection_batch")
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("UPDATE insights_projection_run SET stage='failed',failed=failed+1,error_code=$2 WHERE run_ref=$1")
    .bind(id).bind(e.as_database_error().and_then(|x|x.code()).as_deref().unwrap_or("projection_error")).execute(&mut *tx).await?;
                tx.commit().await?;
                return Err(e);
            }
        } else {
            sqlx::query("UPDATE insights_projection_run SET stage='completed',finished_at=scope_001_now() WHERE run_ref=$1")
   .bind(id).execute(&mut *tx).await?;
            tx.commit().await?;
            break;
        }
        tx.commit().await?;
    }
    Ok(())
}
