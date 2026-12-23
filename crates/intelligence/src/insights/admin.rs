use super::{
    discovery::{Result, Viewer},
    plans,
};
use serde_json::{Value, json};
use uuid::Uuid;

impl Viewer {
    pub async fn run(&self, id: Uuid) -> Result<Option<Value>> {
        sqlx::query_scalar("SELECT to_jsonb(r) FROM insights_projection_run r WHERE run_ref=$1")
            .bind(id)
            .fetch_optional(self.db.pool())
            .await
    }
    pub async fn recompute(&self, input: &Value, domain: Option<Uuid>) -> Result<Option<Uuid>> {
        if let Some(id) = input.get("resume_run_ref") {
            let Some(id) = id.as_str().and_then(|s| s.parse::<Uuid>().ok()) else {
                return Ok(None);
            };
            // Resume committed work only. Superseded snapshots need a fresh run.
            return sqlx::query_scalar("UPDATE insights_projection_run r SET stage='running'
            WHERE r.run_ref=$1 AND r.stage='failed' AND ($2::uuid IS NULL OR r.domain_ref=$2)
            AND EXISTS(SELECT FROM insights_run_item i WHERE i.run_ref=r.run_ref)
            AND NOT EXISTS(SELECT FROM insights_projection_run n WHERE n.cutoff>r.cutoff AND n.mode<>'preview'
            AND n.stage IN ('running','completed')) RETURNING r.run_ref")
            .bind(id).bind(domain).fetch_optional(self.db.pool()).await;
        }
        let mut tx = self.db.pool().begin().await?;
        let preview = input["preview"] == true || input["mode"] == "preview";
        let version = input["rule_version"].as_str();
        let config = input.get("config");
        if !preview && let Some(c) = config {
            let (Some(d), Some(v), Some(reason)) = (
                domain,
                version,
                input["reason"].as_str().filter(|s| !s.trim().is_empty()),
            ) else {
                return Ok(None);
            };
            let proof:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM insights_projection_run WHERE domain_ref=$1 AND mode='preview'
     AND stage='completed' AND config=$2 AND rule_version=$3) AND NOT EXISTS(SELECT FROM insights_domain_thresholds WHERE domain_ref=$1 AND rule_version=$3)")
     .bind(d).bind(c).bind(v).fetch_one(&mut *tx).await?;
            if !proof {
                return Ok(None);
            }
            sqlx::query("UPDATE insights_domain_thresholds SET effective_to=scope_001_now() WHERE domain_ref=$1 AND effective_to IS NULL")
      .bind(d).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO insights_domain_thresholds(domain_ref,rule_version,config,lexicon_version,actor_ref,reason)
      VALUES($1,$2,$3,$2,$4,$5)").bind(d).bind(v).bind(c).bind(self.member).bind(reason).execute(&mut *tx).await?;
        } else if config.is_none()
            && let Some(v) = version
        {
            let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM insights_domain_thresholds WHERE domain_ref=$1 AND effective_to IS NULL AND rule_version=$2)")
    .bind(domain).bind(v).fetch_one(&mut *tx).await?;
            if !active {
                return Ok(None);
            }
        }
        let id=sqlx::query_scalar("INSERT INTO insights_projection_run(mode,domain_ref,actor_ref,rule_version,config) VALUES($1,$2,$3,$4,$5) RETURNING run_ref")
    .bind(if preview{"preview"}else{"full"}).bind(domain).bind(self.member).bind(version).bind(config).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some(id))
    }
    pub async fn plans(
        &self,
        domain: Option<Uuid>,
        status: Option<&str>,
        work: Option<Uuid>,
        due: bool,
    ) -> Result<Value> {
        let rows:Vec<Value>=sqlx::query_scalar("SELECT (to_jsonb(p)-'signal_ref')||jsonb_build_object(
   'title',(SELECT r.title FROM insights_note_semantic_profile n
    JOIN insights_external_scope s ON s.content_public_ref=n.subject_ref AND s.domain_ref=n.domain_ref
    JOIN insights_reading r USING(profile_ref)
    WHERE n.source_kind='external_material' AND n.subject_ref=p.content_public_ref AND n.visible
    AND ($1 IS NULL OR n.domain_ref=$1) ORDER BY n.domain_ref LIMIT 1),
   'attempts',coalesce((SELECT jsonb_agg((to_jsonb(a)-'baseline_ids'-'signal_ref')
     || jsonb_build_object('baseline_count',cardinality(a.baseline_ids)::text) ORDER BY started_at DESC) FROM insights_comment_plan_attempt a
   WHERE a.plan_ref=p.plan_ref),'[]')) FROM insights_comment_plan p
   WHERE ($1::uuid IS NULL OR $1=ANY(domain_refs)) AND ($2::text IS NULL OR status=$2) AND ($3::uuid IS NULL OR content_public_ref=$3)
   AND (NOT $4 OR (status IN ('scheduled','retry_wait','blocked') AND due_at<=scope_001_now())) ORDER BY priority,due_at,plan_ref LIMIT 100")
   .bind(domain).bind(status).bind(work).bind(due).fetch_all(self.db.pool()).await?;
        Ok(json!({"items":rows}))
    }
    pub async fn retry(&self, id: Uuid) -> Result<Option<String>> {
        let domain:Option<Uuid>=sqlx::query_scalar("SELECT domain_refs[1] FROM insights_comment_plan WHERE plan_ref=$1 AND cardinality(domain_refs)>0")
   .bind(id).fetch_optional(self.db.pool()).await?;
        if let Some(d) = domain {
            plans::retry(&self.db, id, d).await
        } else {
            Ok(None)
        }
    }
}
