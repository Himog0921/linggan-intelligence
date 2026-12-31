//! Scope is reconstructed from the authenticated member for every request.
use super::{research::read::verified_preview_sources, work_summary::work_summary};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

#[derive(Clone)]
pub struct Viewer {
    pub db: Database,
    pub member: Uuid,
    pub members: Option<Vec<Uuid>>,
    pub domains: Vec<Uuid>,
    pub options: Vec<Value>,
}
pub type Result<T> = std::result::Result<T, sqlx::Error>;

pub struct Page<'a> {
    pub filter: &'a Value,
    pub cutoff: &'a str,
    pub anchor: Option<Uuid>,
    pub position: Option<String>,
    pub profile: Option<Uuid>,
    pub previous: Option<Uuid>,
    pub limit: i64,
}

fn filters_on_study(filter: &Value) -> bool {
    ["q", "study_state", "study_kind", "method_ref"]
        .iter()
        .any(|key| filter[*key].as_str().is_some_and(|value| !value.is_empty()))
}

impl Viewer {
    pub async fn new(db: Database, member: Uuid, members: Option<Vec<Uuid>>) -> Result<Self> {
        let rows:Vec<(Uuid,Value)>=sqlx::query_as("SELECT d.domain_ref,jsonb_build_object('domain_ref',d.domain_ref,'name',d.name)
    FROM observation_domain d WHERE d.status='active' AND ($2::uuid[] IS NULL OR
    EXISTS(SELECT FROM linggan_cli_research g WHERE g.member_ref=$1 AND g.revoked_at IS NULL AND g.domain_ref=d.domain_ref)
    OR EXISTS(SELECT FROM linggan_ops_account a WHERE a.domain_ref=d.domain_ref AND a.current_responsible_member_ref=ANY($2)
    AND ((a.source_system='linggan_native' AND a.native_record_state='active') OR (a.source_system='content_workbench' AND a.ledger_state='in_ledger')))
    OR EXISTS(SELECT FROM linggan_ops_publication p LEFT JOIN linggan_ops_account a USING(account_ref)
    WHERE coalesce(a.domain_ref,p.native_business_domain_ref)=d.domain_ref
    AND linggan_ops_publication_visible(p,a,$2::uuid[],$1)))
    ORDER BY d.created_at,d.domain_ref").bind(member).bind(&members).fetch_all(db.pool()).await?;
        let (domains, options) = rows.into_iter().unzip();
        Ok(Self {
            db,
            member,
            members,
            domains,
            options,
        })
    }
    pub async fn now(&self) -> Result<String> {
        sqlx::query_scalar("SELECT scope_001_now()::text")
            .fetch_one(self.db.pool())
            .await
    }
    // A new work belongs on the update bar. A replaced evaluation would
    // silently drop an existing card from the old snapshot, so expire it.
    pub async fn changed_since(&self, filter: &Value, cutoff: &str) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM insights_note_semantic_profile p
        JOIN insights_semantic_evaluation e USING(evaluation_ref)
        WHERE p.visible AND p.domain_ref=ANY($1) AND e.computed_at>$2::timestamptz
        AND (p.domain_ref=($3::jsonb->>'domain_ref')::uuid OR
            ($3->>'scope'='authorized' AND p.source_kind='external_material'))
        AND ($3->>'source_kind' IS NULL OR $3->>'source_kind' IN ('all',p.source_kind))
        AND EXISTS(SELECT FROM insights_semantic_evaluation prior WHERE prior.profile_ref=p.profile_ref
        AND prior.computed_at<=$2::timestamptz)
        AND ((p.source_kind='external_material' AND EXISTS(SELECT FROM insights_external_scope s
            WHERE s.content_public_ref=p.subject_ref AND s.domain_ref=p.domain_ref))
          OR (p.source_kind='own_publication' AND EXISTS(SELECT FROM linggan_ops_publication o
            LEFT JOIN linggan_ops_account a USING(account_ref) WHERE o.publication_ref=p.subject_ref
            AND linggan_ops_publication_visible(o,a,$4::uuid[],$5)))))")
        .bind(&self.domains).bind(cutoff).bind(filter).bind(&self.members).bind(self.member)
        .fetch_one(self.db.pool()).await
    }
    pub async fn title_examples(
        &self,
        domain: Uuid,
        terms: &[&str],
        profiles: &[Uuid],
    ) -> Result<Vec<Value>> {
        if !self.domains.contains(&domain) {
            return Err(sqlx::Error::RowNotFound);
        }
        let mut tx = self.begin_summary_read().await?;
        let items = sqlx::query_scalar(include_str!("title_examples.sql"))
            .bind(domain)
            .bind(terms)
            .bind(profiles)
            .bind(self.member)
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(items)
    }

    pub async fn list(&self, p: Page<'_>) -> Result<Vec<Value>> {
        let mut tx = self.begin_summary_read().await?;
        let verified_sources =
            verified_preview_sources(&mut tx, self.member, &self.domains, p.profile).await?;
        // A study filter can change which works belong to the page. Plain browsing
        // only needs to attach the verified suggestions to the selected rows.
        let search = concat!(
            include_str!("scope.sql"),
            ", preview_input AS (SELECT * FROM visible_evaluations)\n",
            include_str!("summary_scope.sql"),
            include_str!("research/study_previews.sql"),
            include_str!("summary_filter.sql"),
            include_str!("summary_page.sql"),
            ", page AS (SELECT * FROM limited)\n",
            include_str!("list.sql"),
        );
        let browse = concat!(
            include_str!("scope.sql"),
            ", summary_filtered AS (SELECT * FROM visible_evaluations)\n",
            include_str!("summary_page.sql"),
            ", preview_input AS (SELECT * FROM limited)\n",
            include_str!("summary_scope.sql"),
            include_str!("research/study_previews.sql"),
            ", page AS (SELECT * FROM study_previews)\n",
            include_str!("list.sql"),
        );
        let mut items: Vec<Value> = sqlx::query_scalar(if filters_on_study(p.filter) {
            search
        } else {
            browse
        })
        .bind(self.member)
        .bind(&self.members)
        .bind(&self.domains)
        .bind(p.filter)
        .bind(p.cutoff)
        .bind(p.profile)
        .bind(verified_sources)
        .bind(p.anchor)
        .bind(p.position)
        .bind(p.limit)
        .bind(p.previous)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        for v in &mut items {
            v["work_summary"] = work_summary(v);
            v.as_object_mut().unwrap().remove("study_preview");
            v.as_object_mut().unwrap().remove("allowed_use");
            for key in [
                "like_count",
                "collect_count",
                "comment_count",
                "view_count",
                "sampled_comment_count",
                "hook_matched_count",
                "excluded_comments",
                "discovery_comment_count",
                "detail_comment_count",
            ] {
                if let Some(n) = v[key].as_i64() {
                    v[key] = json!(n.to_string());
                }
                if let Some(n) = v["metrics"][key]["value"].as_i64() {
                    v["metrics"][key]["value"] = json!(n.to_string());
                }
            }
            if p.profile.is_none() {
                v.as_object_mut().unwrap().remove("metrics");
            }
        }
        Ok(items)
    }
    pub async fn summary(&self, filter: &Value, cutoff: &str) -> Result<Value> {
        let mut tx = self.begin_summary_read().await?;
        let verifies_study = filters_on_study(filter);
        let basic = concat!(
            include_str!("scope.sql"),
            ", summary_filtered AS (SELECT * FROM filtered)\n",
            include_str!("summary.sql"),
        );
        let study = concat!(
            include_str!("scope.sql"),
            ", preview_input AS (SELECT * FROM visible_evaluations)\n",
            include_str!("summary_scope.sql"),
            include_str!("research/study_previews.sql"),
            include_str!("summary_filter.sql"),
            include_str!("summary.sql"),
        );
        let query = sqlx::query_scalar(if verifies_study { study } else { basic })
            .bind(self.member)
            .bind(&self.members)
            .bind(&self.domains)
            .bind(filter)
            .bind(cutoff)
            .bind(None::<Uuid>);
        let query = if verifies_study {
            query.bind(verified_preview_sources(&mut tx, self.member, &self.domains, None).await?)
        } else {
            query
        };
        let mut v: Value = query.fetch_one(&mut *tx).await?;
        tx.commit().await?;
        if self.members.is_none() {
            v["admin"]=sqlx::query_scalar("SELECT jsonb_build_object('pending',count(*) FILTER(WHERE status IN ('blocked','scheduled','retry_wait'))::text,
    'failed',count(*) FILTER(WHERE status='failed')::text,'oldest_due',min(due_at) FILTER(WHERE status IN ('blocked','scheduled','retry_wait')),
    'overdue_by_reason',(SELECT coalesce(jsonb_object_agg(reason,total),'{}') FROM (
      SELECT coalesce(blocked_reason,status) reason,count(*) total FROM insights_comment_plan
      WHERE status IN ('blocked','scheduled','retry_wait') AND due_at<=scope_001_now()-interval '1 day' GROUP BY 1) reasons),
    'latest_run',(SELECT to_jsonb(r)-'config' FROM insights_projection_run r ORDER BY cutoff DESC LIMIT 1),
    'last_incremental',(SELECT max(finished_at) FROM insights_projection_run WHERE mode='incremental' AND stage='completed'))
    FROM insights_comment_plan").fetch_one(self.db.pool()).await?;
        }
        Ok(v)
    }
    pub async fn progress(&self) -> Result<Option<String>> {
        sqlx::query_scalar("SELECT processed::text||' / '||total::text FROM insights_projection_run
    WHERE mode='full' AND stage IN ('running','queued','failed') AND NOT EXISTS(
    SELECT FROM insights_projection_run WHERE mode='full' AND stage='completed') ORDER BY cutoff DESC LIMIT 1")
    .fetch_optional(self.db.pool()).await
    }
    pub async fn image(
        &self,
        profile: Uuid,
        image: Option<Uuid>,
    ) -> Result<Option<(Uuid, String)>> {
        sqlx::query_as(
            "SELECT i.materialization_ref,i.blob_sha256 FROM insights_note_semantic_profile p
 CROSS JOIN LATERAL (SELECT img.materialization_ref,img.blob_sha256 FROM insights_image img
   WHERE img.content_public_ref=p.subject_ref AND ($3::uuid IS NULL OR img.materialization_ref=$3)
   ORDER BY (img.purpose='cover') DESC,img.display_ordinal,img.slot_key LIMIT 1) i
 CROSS JOIN LATERAL (SELECT 1 FROM insights_external_scope u
   WHERE u.content_public_ref=p.subject_ref AND u.domain_ref=p.domain_ref LIMIT 1) visible
 WHERE p.profile_ref=$1 AND p.visible AND p.source_kind='external_material' AND p.domain_ref=ANY($2)",
        )
        .bind(profile)
        .bind(&self.domains)
        .bind(image)
        .fetch_optional(self.db.pool())
        .await
    }
    pub async fn bookmark(&self, profile: Uuid, desired: bool) -> Result<Value> {
        let row=sqlx::query("INSERT INTO insights_member_bookmark AS b(member_ref,source_kind,subject_ref,removed_at)
    SELECT $1,source_kind,subject_ref,CASE WHEN NOT $3 THEN scope_001_now() END FROM insights_note_semantic_profile p
    WHERE profile_ref=$2 AND ($3 OR EXISTS(SELECT FROM insights_member_bookmark prior WHERE prior.member_ref=$1
    AND prior.subject_ref=p.subject_ref AND prior.source_kind=p.source_kind))
    ON CONFLICT(member_ref,source_kind,subject_ref) DO UPDATE SET
    bookmarked_at=CASE WHEN $3 AND b.removed_at IS NOT NULL THEN scope_001_now() ELSE b.bookmarked_at END,
    removed_at=CASE WHEN NOT $3 THEN coalesce(b.removed_at,scope_001_now()) END
    RETURNING coalesce(removed_at,bookmarked_at)::text AS changed")
   .bind(self.member).bind(profile).bind(desired).fetch_optional(self.db.pool()).await?;
        Ok(json!({"bookmarked":desired,"changed_at":row.map(|r|r.get::<String,_>("changed"))}))
    }
    pub async fn nominate(
        &self,
        profile: Uuid,
        version: Uuid,
        note: Option<String>,
    ) -> Result<Option<Uuid>> {
        sqlx::query_scalar("INSERT INTO insights_research_request AS r(member_ref,profile_ref,evaluation_ref,note)
   SELECT $1,p.profile_ref,p.evaluation_ref,$4 FROM insights_note_semantic_profile p
   JOIN insights_external_scope s ON s.content_public_ref=p.subject_ref AND s.domain_ref=p.domain_ref
   WHERE p.profile_ref=$2 AND (p.evaluation_ref=$3 OR EXISTS (SELECT FROM insights_research_request existing
   WHERE existing.profile_ref=p.profile_ref AND existing.member_ref=$1 AND existing.status='pending'
   AND existing.evaluation_ref=$3)) AND p.visible AND p.source_kind='external_material' AND p.domain_ref=ANY($5)
   ON CONFLICT(profile_ref,member_ref) WHERE status='pending' DO UPDATE SET note=r.note,requested_component=NULL RETURNING request_ref")
   .bind(self.member).bind(profile).bind(version).bind(note).bind(&self.domains).fetch_optional(self.db.pool()).await
    }
    pub async fn cancel(&self, id: Uuid) -> Result<Option<Value>> {
        let mut tx = self.db.pool().begin().await?;
        let profile:Option<Uuid>=sqlx::query_scalar("UPDATE insights_research_request SET status='cancelled',ended_at=coalesce(ended_at,scope_001_now())
    WHERE request_ref=$1 AND member_ref=$2 AND status IN ('pending','cancelled') RETURNING profile_ref")
    .bind(id).bind(self.member).fetch_optional(&mut *tx).await?;
        let Some(profile) = profile else {
            return Ok(None);
        };
        let eligible:Option<bool>=sqlx::query_scalar("SELECT (facts->>'channel_a_auto')::boolean OR EXISTS(SELECT FROM insights_research_request
   WHERE profile_ref=$1 AND status='pending') FROM insights_note_semantic_profile p JOIN insights_semantic_evaluation e USING(evaluation_ref)
   JOIN insights_external_scope s ON s.domain_ref=p.domain_ref AND s.content_public_ref=p.subject_ref
   WHERE p.visible AND p.profile_ref=$1 AND p.domain_ref=ANY($2)").bind(profile).bind(&self.domains).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some(
            json!({"status":"cancelled","channel_a_eligible":eligible}),
        ))
    }
}
