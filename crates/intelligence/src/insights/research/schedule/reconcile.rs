use crate::research_text::content_hash;
use linggan_storage_postgres::Database;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use super::work;

const SOURCE: &str = "active_material";
const PAGE: usize = 20;

/// Bounded fallback for tracked materials and subscribed producer outcomes.
/// Initial scope discovery stores only a checkpoint. Historical registrations
/// and untracked works are outside the sweep.
pub(super) async fn scan(db: &Database, domain: Option<Uuid>) -> sqlx::Result<()> {
    let mut tx = db.pool().begin().await?;
    let scope=sqlx::query(
        "SELECT s.domain_ref,s.purpose,c.position,c.scope_key IS NOT NULL AS initialized
         FROM insights_research_active_scope s
         LEFT JOIN insights_research_checkpoint c ON c.source_kind=$2 AND c.scope_key=s.domain_ref::text
         WHERE $1::uuid IS NULL OR s.domain_ref=$1
         ORDER BY c.last_success NULLS FIRST,s.domain_ref LIMIT 1",
    ).bind(domain).bind(SOURCE).fetch_optional(&mut *tx).await?;
    let Some(scope) = scope else {
        return Ok(());
    };
    let domain: Uuid = scope.try_get("domain_ref")?;
    let position: Option<Uuid> = scope
        .try_get::<Option<String>, _>("position")?
        .and_then(|value| value.parse().ok());
    let mut next = None;
    let mut gap = "first_position_recorded";
    if scope.try_get::<bool, _>("initialized")? {
        let rows = sqlx::query(include_str!("reconcile_page.sql"))
            .bind(domain)
            .bind(position)
            .bind((PAGE + 1) as i64)
            .fetch_all(&mut *tx)
            .await?;
        gap = if rows.len() > PAGE {
            "more_tracked_works"
        } else {
            "tracked_works_covered"
        };
        for row in rows.iter().take(PAGE) {
            let work_ref: Uuid = row.try_get("subject_ref")?;
            let profile: Uuid = row.try_get("profile_ref")?;
            next = Some(work_ref);
            let known: Option<Vec<String>> = row.try_get("material_bases")?;
            let has_comments: bool = row.try_get("has_comments")?;
            let role: Option<&str> = row.try_get("role")?;
            let visible: bool = row.try_get("visible")?;
            let lost_comment_permission = has_comments
                && (role != Some("primary") || scope.try_get::<&str, _>("purpose")? != "operating");
            let digest = if visible && !lost_comment_permission {
                if known.is_some() {
                    Some(work::materials(&mut tx, work_ref).await?.digest)
                } else {
                    None
                }
            } else {
                Some("scope_unavailable".into())
            };
            if let Some(digest) = digest.filter(|digest| {
                !visible
                    || lost_comment_permission
                    || known
                        .as_ref()
                        .is_some_and(|bases| bases.iter().any(|old| old != digest))
            }) {
                let version = content_hash(
                    &json!([digest, row.try_get::<&str, _>("last_changed")?]).to_string(),
                );
                sqlx::query(
                    "INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
                     VALUES('reconcile',$2::uuid::text,$4,$1,$2,$3) ON CONFLICT DO NOTHING",
                ).bind(domain).bind(work_ref).bind(profile).bind(version).execute(&mut *tx).await?;
            }
            if visible {
                sqlx::query(include_str!("reconcile_results.sql"))
                    .bind(domain)
                    .bind(work_ref)
                    .bind(profile)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        if rows.len() <= PAGE {
            next = None;
        }
    }
    sqlx::query(
        "INSERT INTO insights_research_checkpoint(source_kind,scope_key,position,last_success,gap)
         VALUES($1,$2,$3,scope_001_now(),$4)
         ON CONFLICT(source_kind,scope_key) DO UPDATE SET
           position=excluded.position,last_success=excluded.last_success,gap=excluded.gap",
    )
    .bind(SOURCE)
    .bind(domain.to_string())
    .bind(next.map(|work| work.to_string()))
    .bind(gap)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
