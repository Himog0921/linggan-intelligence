use crate::ai_foundation::{content_understanding::shared_supply, store::FoundationError};
use linggan_storage_postgres::Database;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use super::work;
use crate::insights::research::read;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoricalDisposition {
    Existing,
    InFlight,
    MissingMaterial,
    ResearchNeeded,
    PermissionLost,
}

#[derive(Debug, Serialize)]
pub struct HistoricalRegistration {
    pub request_ref: Uuid,
    pub disposition: HistoricalDisposition,
}

/// Diagnostic for an already authorized domain. The cursor is returned to the
/// caller through the final request ID and never stored as a consumer position.
pub async fn preview_historical(
    db: &Database,
    domain: Uuid,
    after: Option<Uuid>,
    limit: u32,
) -> sqlx::Result<Vec<HistoricalRegistration>> {
    use HistoricalDisposition::*;
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let rows=sqlx::query(
        "SELECT r.request_ref,r.member_ref,r.profile_ref,p.subject_ref,p.visible,
          live.role,policy.purpose,policy.read_enabled,
          (m.state='active' AND (m.role='admin' OR EXISTS(SELECT FROM linggan_cli_research g
               WHERE g.member_ref=r.member_ref AND g.domain_ref=p.domain_ref AND g.revoked_at IS NULL))) AS allowed
         FROM insights_research_request r JOIN insights_note_semantic_profile p USING(profile_ref)
         JOIN linggan_ops_member m USING(member_ref)
         LEFT JOIN insights_external_scope live ON live.domain_ref=p.domain_ref AND live.content_public_ref=p.subject_ref
         LEFT JOIN insights_research_enabled_scope configured ON configured.domain_ref=p.domain_ref
         LEFT JOIN LATERAL (SELECT purpose,read_enabled FROM insights_research_policy_revision
             WHERE domain_ref=p.domain_ref ORDER BY revision DESC LIMIT 1) policy ON true
         WHERE p.source_kind='external_material' AND p.domain_ref=$1 AND r.status='pending'
           AND (r.historical OR (configured.enabled_at IS NOT NULL AND r.created_at<configured.enabled_at))
           AND ($2::uuid IS NULL OR r.request_ref>$2)
         ORDER BY r.request_ref LIMIT $3",
    ).bind(domain).bind(after).bind(i64::from(limit.clamp(1,40))).fetch_all(&mut *tx).await?;
    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let role: Option<&str> = row.try_get("role")?;
        let purpose: Option<&str> = row.try_get("purpose")?;
        let work_ref: Uuid = row.try_get("subject_ref")?;
        let disposition = match (role, purpose) {
            (Some(role), Some(purpose @ ("operating" | "expression")))
                if row.try_get::<Option<bool>, _>("read_enabled")? == Some(true)
                    && row.try_get::<bool, _>("visible")?
                    && row.try_get::<bool, _>("allowed")? =>
            {
                let blocks = read::member_blocks(
                    &mut tx,
                    row.try_get("profile_ref")?,
                    row.try_get("member_ref")?,
                )
                .await?;
                let mut usable = true;
                for slot in work::required(purpose, role) {
                    let Some(block) = blocks.iter().find(|block| block["slot"] == *slot) else {
                        usable = false;
                        break;
                    };
                    if read::complete_revision(&mut tx, block, slot)
                        .await?
                        .is_none()
                    {
                        usable = false;
                        break;
                    }
                }
                if usable {
                    Existing
                } else {
                    let packet = shared_supply::packet(&mut tx, domain, work_ref)
                        .await
                        .map_err(db_error)?;
                    match packet {
                        None => MissingMaterial,
                        Some(packet) => match shared_supply::core(&mut tx, domain, &packet)
                            .await
                            .map_err(db_error)?
                        {
                            shared_supply::CoreLookup::Attempted(attempt)
                                if attempt.in_flight() =>
                            {
                                InFlight
                            }
                            _ if !work::materials(&mut tx, work_ref).await?.has_text
                                && packet.snapshot.images.is_empty() =>
                            {
                                MissingMaterial
                            }
                            _ => ResearchNeeded,
                        },
                    }
                }
            }
            _ => PermissionLost,
        };
        result.push(HistoricalRegistration {
            request_ref: row.try_get("request_ref")?,
            disposition,
        });
    }
    tx.commit().await?;
    Ok(result)
}

fn db_error(error: FoundationError) -> sqlx::Error {
    match error {
        FoundationError::Database(error) => error,
        _ => sqlx::Error::Protocol("research_preview_failed".into()),
    }
}
