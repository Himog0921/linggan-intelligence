use super::*;
use linggan_storage_postgres::Database;
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::requests::{RequestOwner, ensure_request_owner_in, lock, receipt, replay};
use super::source_usage::{
    build_list_summary_from_redacted, prepare, raw_present, redact, redact_list_summary_in,
    redact_title_in, target_mut,
};

fn stored_document(value: serde_json::Value) -> Result<WorkDocument, WorkbenchError> {
    match serde_json::from_value(value.clone()) {
        Ok(document) => Ok(document),
        // Pre-dossier workbench revisions did not persist the immutable block and
        // as-of identity required by the current citation contract.  They cannot
        // be safely requalified as current source material, so keep the original
        // record intact and distinguish it from a transient database failure.
        Err(_)
            if value
                .get("excerpts")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|excerpts| {
                    excerpts.iter().any(|excerpt| {
                        excerpt
                            .get("citation")
                            .and_then(serde_json::Value::as_object)
                            .is_some_and(|citation| {
                                !citation.contains_key("blockRef") || !citation.contains_key("asOf")
                            })
                    })
                }) =>
        {
            Err(WorkbenchError::LegacyReferenceUnavailable)
        }
        Err(error) => Err(error.into()),
    }
}

pub async fn read_revision_in(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    id: Option<Uuid>,
) -> Result<(Uuid, Revision), WorkbenchError> {
    let row=sqlx::query("SELECT w.domain_ref,r.revision_ref,r.revision_number,r.saved_at::text,r.document FROM linggan_creation_work w JOIN linggan_creation_revision r ON r.work_ref=w.work_ref AND r.revision_ref=COALESCE($2,w.current_revision_ref) WHERE w.work_ref=$1").bind(work).bind(id).fetch_optional(&mut **tx).await?.ok_or(WorkbenchError::NotFound)?;
    let domain = row.try_get("domain_ref")?;
    let mut revision = Revision {
        id: row.try_get("revision_ref")?,
        number: row.try_get("revision_number")?,
        saved_at: row.try_get("saved_at")?,
        document: stored_document(row.try_get("document")?)?,
    };
    super::experience_fragments::project(tx, revision.id, &mut revision.document).await?;
    Ok((domain, revision))
}
pub async fn list_works(
    db: &Database,
    domain: Option<Uuid>,
) -> Result<Vec<WorkSummary>, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let summaries = list_works_in(&mut tx, domain, false, None).await?;
    tx.commit().await?;
    Ok(summaries)
}

pub async fn list_works_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Option<Uuid>,
    member_projection: bool,
    owner: Option<Uuid>,
) -> Result<Vec<WorkSummary>, WorkbenchError> {
    let rows = sqlx::query("SELECT w.work_ref,w.domain_ref,r.revision_ref,r.saved_at::text,r.document, (SELECT cr.revision_ref FROM linggan_creation_copy_receipt cr JOIN linggan_creation_copy_confirmation cc ON cc.receipt_ref=cr.receipt_ref WHERE cr.work_ref=w.work_ref AND cr.revision_ref=r.revision_ref LIMIT 1) AS copied_revision_id, CASE WHEN pub.available THEN pub.revision_ref ELSE NULL END AS published_revision_id, COALESCE(NOT pub.available,false) AS publication_unavailable FROM linggan_creation_work w JOIN linggan_creation_revision r ON r.revision_ref=w.current_revision_ref LEFT JOIN LATERAL (SELECT l.revision_ref, COALESCE((p.merged_into_ref IS NULL AND p.missing_since_batch_ref IS NULL AND (p.source_system<>'linggan_native' OR p.native_record_state='active') AND p.platform='xhs' AND p.account_ref::text=linked_rev.document->>'accountRef' AND a.domain_ref=w.domain_ref AND a.ledger_state IN ('in_ledger','native_active') AND a.platform='xhs'),false) AS available FROM linggan_creation_publication_link l JOIN linggan_ops_publication p ON p.publication_ref=l.publication_ref JOIN linggan_creation_revision linked_rev ON linked_rev.revision_ref=l.revision_ref LEFT JOIN linggan_ops_account a ON a.account_ref=p.account_ref WHERE l.work_ref=w.work_ref AND NOT EXISTS(SELECT 1 FROM linggan_creation_publication_unlink u WHERE u.link_ref=l.link_ref) ORDER BY available DESC,l.linked_at DESC,l.link_ref DESC LIMIT 1) pub ON true WHERE ($1::uuid IS NULL OR w.domain_ref=$1) AND ($2::uuid IS NULL OR w.created_by_member_ref=$2) ORDER BY r.saved_at DESC,w.work_ref LIMIT 200")
        .bind(domain).bind(owner).fetch_all(&mut **tx).await?;
    let mut summaries = Vec::new();
    for row in rows {
        let work_id = row.try_get("work_ref")?;
        let domain_ref = row.try_get("domain_ref")?;
        let revision_id = row.try_get("revision_ref")?;
        let saved_at = row.try_get("saved_at")?;
        let (title, idea_ref, list_summary) = match stored_document(row.try_get("document")?) {
            Ok(mut document) => {
                if member_projection {
                    strip_member_comment_quotes(&mut document);
                    (
                        redact_title_in(tx, domain_ref, &document).await?,
                        document.idea_ref,
                        None,
                    )
                } else {
                    if !document.experience_slots.is_empty() {
                        super::experience_fragments::project(tx, revision_id, &mut document)
                            .await?;
                    }
                    let (title, summary) =
                        redact_list_summary_in(tx, domain_ref, &document).await?;
                    (title, document.idea_ref, Some(summary))
                }
            }
            Err(WorkbenchError::LegacyReferenceUnavailable) => (
                "[历史作品：引用版本无法安全读取]".into(),
                None,
                (!member_projection).then_some(WorkListSummary::LegacyReferenceUnavailable),
            ),
            Err(error) => return Err(error),
        };
        summaries.push(WorkSummary {
            work_id,
            domain_ref,
            title,
            revision_id,
            saved_at,
            copied_revision_id: row.try_get("copied_revision_id")?,
            published_revision_id: row.try_get("published_revision_id")?,
            publication_unavailable: row.try_get("publication_unavailable")?,
            idea_ref,
            list_summary,
        });
    }
    summaries.sort_by(|a, b| {
        b.saved_at
            .cmp(&a.saved_at)
            .then_with(|| a.work_id.cmp(&b.work_id))
    });
    Ok(summaries)
}

/// Idea names and intent are read through the anchor work's ordinary source projection.
pub async fn list_idea_boxes(
    db: &Database,
    domain: Uuid,
) -> Result<Vec<IdeaBoxSummary>, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let result = list_idea_boxes_in(&mut tx, domain, false).await?;
    tx.commit().await?;
    Ok(result)
}

pub async fn list_idea_boxes_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    member_projection: bool,
) -> Result<Vec<IdeaBoxSummary>, WorkbenchError> {
    let rows = sqlx::query("SELECT idea_ref,anchor_work_ref FROM linggan_creation_idea_box WHERE domain_ref=$1 ORDER BY created_at DESC,idea_ref")
        .bind(domain).fetch_all(&mut **tx).await?;
    let withdrawn = withdrawn_ideas_in(tx, domain, None).await?;
    let mut result = Vec::new();
    for row in rows {
        let idea_ref: Uuid = row.try_get("idea_ref")?;
        let anchor_work_id: Uuid = row.try_get("anchor_work_ref")?;
        let (_, mut revision) = read_revision_in(tx, anchor_work_id, None).await?;
        if member_projection {
            strip_member_comment_quotes(&mut revision.document);
        }
        redact(tx, domain, &mut revision.document).await?;
        if revision.document.idea_ref != Some(idea_ref) {
            return Err(WorkbenchError::Invalid("idea_anchor"));
        }
        let anchor_list_summary =
            (!member_projection).then(|| build_list_summary_from_redacted(&revision.document));
        let name = revision
            .document
            .idea_name
            .ok_or(WorkbenchError::Invalid("idea_anchor"))?;
        result.push(IdeaBoxSummary {
            idea_ref,
            anchor_work_id,
            anchor_revision_id: revision.id,
            saved_at: revision.saved_at,
            name,
            intent: revision.document.angle,
            source_withdrawn: withdrawn.contains(&idea_ref),
            anchor_list_summary,
        });
    }
    Ok(result)
}

/// Read source withdrawal markers for workbench idea summaries and member drafts.
pub async fn withdrawn_ideas_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    idea: Option<Uuid>,
) -> Result<std::collections::HashSet<Uuid>, WorkbenchError> {
    let ideas = sqlx::query_scalar(
        "SELECT idea_ref FROM linggan_creation_source_withdrawal
         WHERE domain_ref=$1
           AND ($2::uuid IS NULL OR idea_ref=$2)",
    )
    .bind(domain)
    .bind(idea)
    .fetch_all(&mut **tx)
    .await?;
    Ok(ideas.into_iter().collect())
}

pub async fn desk_positions(
    db: &Database,
    domain: Uuid,
) -> Result<Vec<DeskPosition>, WorkbenchError> {
    let rows = sqlx::query(
        "SELECT p.work_ref,p.x,p.y,p.width,p.height FROM linggan_creation_desk_position p JOIN linggan_creation_work w ON w.work_ref=p.work_ref AND w.domain_ref=p.domain_ref WHERE p.domain_ref=$1",
    )
    .bind(domain)
    .fetch_all(db.pool())
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(DeskPosition {
                work_id: row.try_get("work_ref")?,
                x: row.try_get("x")?,
                y: row.try_get("y")?,
                width: row.try_get("width")?,
                height: row.try_get("height")?,
            })
        })
        .collect()
}

fn desk_size(value: Option<f64>) -> Result<Option<f64>, WorkbenchError> {
    match value {
        Some(size) if !size.is_finite() => Err(WorkbenchError::Invalid("desk_size")),
        Some(size) => Ok(Some(size.clamp(160.0, 100_000.0))),
        None => Ok(None),
    }
}

pub async fn save_desk_position(
    db: &Database,
    request: &DeskPositionRequest,
) -> Result<DeskPosition, WorkbenchError> {
    if !request.x.is_finite() || !request.y.is_finite() {
        return Err(WorkbenchError::Invalid("desk_position"));
    }
    let x = request.x.clamp(-1_000_000.0, 1_000_000.0);
    let y = request.y.clamp(-1_000_000.0, 1_000_000.0);
    let width = desk_size(request.width)?;
    let height = desk_size(request.height)?;
    let saved = sqlx::query(
        "INSERT INTO linggan_creation_desk_position(domain_ref,work_ref,x,y,width,height) SELECT w.domain_ref,w.work_ref,$2,$3,$4,$5 FROM linggan_creation_work w WHERE w.work_ref=$1 AND w.domain_ref=$6 ON CONFLICT (domain_ref,work_ref) DO UPDATE SET x=EXCLUDED.x,y=EXCLUDED.y,width=EXCLUDED.width,height=EXCLUDED.height,updated_at=scope_001_now() RETURNING work_ref",
    )
    .bind(request.work_id)
    .bind(x)
    .bind(y)
    .bind(width)
    .bind(height)
    .bind(request.domain_ref)
    .fetch_optional(db.pool())
    .await?;
    saved.ok_or(WorkbenchError::NotFound)?;
    Ok(DeskPosition {
        work_id: request.work_id,
        x,
        y,
        width,
        height,
    })
}

pub async fn desk_card_positions(
    db: &Database,
    domain: Uuid,
) -> Result<Vec<DeskCardPosition>, WorkbenchError> {
    let rows = sqlx::query(
        "SELECT p.work_ref,p.block_ref,p.x,p.y FROM linggan_creation_desk_card_position p JOIN linggan_creation_work w ON w.work_ref=p.work_ref AND w.domain_ref=p.domain_ref WHERE p.domain_ref=$1",
    )
    .bind(domain)
    .fetch_all(db.pool())
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(DeskCardPosition {
                work_id: row.try_get("work_ref")?,
                block_id: row.try_get("block_ref")?,
                x: row.try_get("x")?,
                y: row.try_get("y")?,
            })
        })
        .collect()
}

pub async fn save_desk_card_position(
    db: &Database,
    request: &DeskCardPositionRequest,
) -> Result<DeskCardPosition, WorkbenchError> {
    if !request.x.is_finite() || !request.y.is_finite() {
        return Err(WorkbenchError::Invalid("desk_card_position"));
    }
    let x = request.x.clamp(-1_000_000.0, 1_000_000.0);
    let y = request.y.clamp(-1_000_000.0, 1_000_000.0);
    let saved = sqlx::query(
        "INSERT INTO linggan_creation_desk_card_position(domain_ref,work_ref,block_ref,x,y) SELECT w.domain_ref,w.work_ref,$2,$3,$4 FROM linggan_creation_work w WHERE w.work_ref=$1 AND w.domain_ref=$5 ON CONFLICT (domain_ref,work_ref,block_ref) DO UPDATE SET x=EXCLUDED.x,y=EXCLUDED.y,updated_at=scope_001_now() RETURNING work_ref",
    )
    .bind(request.work_id)
    .bind(request.block_id)
    .bind(x)
    .bind(y)
    .bind(request.domain_ref)
    .fetch_optional(db.pool())
    .await?;
    saved.ok_or(WorkbenchError::NotFound)?;
    Ok(DeskCardPosition {
        work_id: request.work_id,
        block_id: request.block_id,
        x,
        y,
    })
}

/// How many different accounts may write drafts under one idea.
pub const IDEA_ACCOUNT_LIMIT: i64 = 3;

async fn ensure_idea_box(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    doc: &WorkDocument,
) -> Result<(), WorkbenchError> {
    let existing_anchor: Option<Uuid> = sqlx::query_scalar(
        "SELECT idea_ref FROM linggan_creation_idea_box WHERE anchor_work_ref=$1",
    )
    .bind(work)
    .fetch_optional(&mut **tx)
    .await?;
    if existing_anchor.is_some() && existing_anchor != doc.idea_ref {
        return Err(WorkbenchError::Invalid("idea_anchor"));
    }
    let Some(idea) = doc.idea_ref else {
        return Ok(());
    };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("creation_idea:{idea}"))
        .execute(&mut **tx)
        .await?;
    let domain: Uuid =
        sqlx::query_scalar("SELECT domain_ref FROM linggan_creation_work WHERE work_ref=$1")
            .bind(work)
            .fetch_one(&mut **tx)
            .await?;
    if doc.idea_name.is_some() {
        sqlx::query("INSERT INTO linggan_creation_idea_box(idea_ref,domain_ref,anchor_work_ref) VALUES($1,$2,$3) ON CONFLICT (idea_ref) DO NOTHING")
            .bind(idea).bind(domain).bind(work).execute(&mut **tx).await?;
    }
    let row = sqlx::query(
        "SELECT domain_ref,anchor_work_ref FROM linggan_creation_idea_box WHERE idea_ref=$1",
    )
    .bind(idea)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(WorkbenchError::Invalid("idea_not_found"))?;
    let anchor: Uuid = row.try_get("anchor_work_ref")?;
    if row.try_get::<Uuid, _>("domain_ref")? != domain
        || (anchor == work) != doc.idea_name.is_some()
    {
        return Err(WorkbenchError::Invalid("idea_anchor"));
    }
    let count: i64 = sqlx::query_scalar("SELECT count(DISTINCT account_ref) FROM (SELECT r.document->>'accountRef' AS account_ref FROM linggan_creation_work w JOIN linggan_creation_revision r ON r.revision_ref=w.current_revision_ref WHERE w.domain_ref=$1 AND w.work_ref<>$2 AND r.document->>'ideaRef'=$3 UNION ALL SELECT $4::text) accounts WHERE account_ref IS NOT NULL")
        .bind(domain).bind(work).bind(idea.to_string()).bind(doc.account_ref.map(|id| id.to_string())).fetch_one(&mut **tx).await?;
    if count > IDEA_ACCOUNT_LIMIT {
        return Err(WorkbenchError::Invalid("idea_account_limit"));
    }
    Ok(())
}

pub async fn read_work(db: &Database, work: Uuid) -> Result<WorkEnvelope, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let (domain, mut revision) = read_revision_in(&mut tx, work, None).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind("creation_assets:experience-gate")
        .execute(&mut *tx)
        .await?;
    let experience_reset_required = !super::experience_fragments::withdrawn_history(&mut tx, work)
        .await?
        .is_empty();
    let statuses = redact(&mut tx, domain, &mut revision.document).await?;
    let exports = super::exports::exports_in(&mut tx, work).await?;
    tx.commit().await?;
    Ok(WorkEnvelope {
        work_id: work,
        domain_ref: domain,
        saved_by: "local_machine".into(),
        revision,
        experience_reset_required,
        source_statuses: statuses,
        exports,
    })
}
/// Requalify exactly one historical revision, without loading the complete history.
pub async fn revision(
    db: &Database,
    work: Uuid,
    revision: Uuid,
) -> Result<Revision, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let (domain, mut item) = read_revision_in(&mut tx, work, Some(revision)).await?;
    redact(&mut tx, domain, &mut item.document).await?;
    tx.commit().await?;
    Ok(item)
}
/// Index contains no authored/source prose. Detail reads retain their strict qualification.
pub async fn revision_index(
    db: &Database,
    work: Uuid,
) -> Result<Vec<RevisionSummary>, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let rows=sqlx::query("SELECT revision_ref,revision_number,saved_at::text,CASE WHEN document->>'contract' IS DISTINCT FROM 'content-workbench.v1' OR jsonb_typeof(document->'excerpts') IS DISTINCT FROM 'array' THEN 'unsupported' WHEN EXISTS(SELECT 1 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(document->'excerpts')='array' THEN document->'excerpts' ELSE '[]'::jsonb END) e WHERE jsonb_typeof(e->'citation')='object' AND (NOT(e->'citation' ? 'blockRef') OR NOT(e->'citation' ? 'asOf'))) THEN 'legacy_reference' ELSE 'current' END AS reference_format FROM linggan_creation_revision WHERE work_ref=$1 ORDER BY revision_number DESC LIMIT 200").bind(work).fetch_all(&mut *tx).await?;
    let out = rows
        .into_iter()
        .map(|r| {
            Ok(RevisionSummary {
                id: r.try_get("revision_ref")?,
                number: r.try_get("revision_number")?,
                saved_at: r.try_get("saved_at")?,
                reference_format: r.try_get("reference_format")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    tx.commit().await?;
    Ok(out)
}

/// Bulk qualified documents for domain consumers; the UI uses the metadata-only index.
pub async fn revisions(db: &Database, work: Uuid) -> Result<Vec<Revision>, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT revision_ref FROM linggan_creation_revision WHERE work_ref=$1 ORDER BY revision_number DESC LIMIT 200").bind(work).fetch_all(&mut *tx).await?;
    let mut out = Vec::new();
    for id in ids {
        let (domain, mut r) = read_revision_in(&mut tx, work, Some(id)).await?;
        redact(&mut tx, domain, &mut r.document).await?;
        out.push(r);
    }
    tx.commit().await?;
    Ok(out)
}

pub(super) async fn append(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    previous: Option<&Revision>,
    doc: WorkDocument,
) -> Result<Revision, WorkbenchError> {
    let id = Uuid::new_v4();
    let number = previous.map_or(1, |r| r.number + 1);
    let (stored, fragments) =
        super::experience_fragments::prepare(tx, work, previous.map(|r| &r.document), &doc).await?;
    if let Some(selection) = &doc.writing_template
        && previous.and_then(|r| r.document.writing_template.as_ref()) != Some(selection)
        && (doc.idea_ref.is_none()
            || !crate::creation_assets::templates::qualifies_for_writing_in(tx, work, selection)
                .await?)
    {
        return Err(WorkbenchError::Invalid("writing_template_unavailable"));
    }
    // Experience reads and writes take the shared gate first; keep that order for idea links too.
    ensure_idea_box(tx, work, &doc).await?;
    let bytes = serde_json::to_vec(&stored)?;
    let saved_at:String=sqlx::query_scalar("INSERT INTO linggan_creation_revision(revision_ref,work_ref,revision_number,previous_revision_ref,document,document_sha256) VALUES($1,$2,$3,$4,$5,$6) RETURNING saved_at::text").bind(id).bind(work).bind(number).bind(previous.map(|r|r.id)).bind(serde_json::to_value(&stored)?).bind(hash(bytes)).fetch_one(&mut **tx).await?;
    super::experience_fragments::insert(tx, id, &fragments).await?;
    sqlx::query("UPDATE linggan_creation_work SET current_revision_ref=$2 WHERE work_ref=$1")
        .bind(work)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(Revision {
        id,
        number,
        saved_at,
        document: doc,
    })
}
pub async fn create_work(db: &Database, r: &CreateRequest) -> Result<SaveReceipt, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let result = create_work_in(&mut tx, r).await?;
    tx.commit().await?;
    Ok(result)
}
pub(super) async fn create_work_in(
    tx: &mut Transaction<'_, Postgres>,
    r: &CreateRequest,
) -> Result<SaveReceipt, WorkbenchError> {
    create_work_as_in(tx, r, None).await
}

pub async fn create_work_as_in(
    tx: &mut Transaction<'_, Postgres>,
    r: &CreateRequest,
    member: Option<Uuid>,
) -> Result<SaveReceipt, WorkbenchError> {
    create_work_with_origin_in(tx, r, member, None).await
}

/// The origin is command metadata, never part of the shared work document or its receipt.
#[derive(Clone, Copy)]
pub struct WritingOrigin {
    pub plan_ref: Uuid,
    pub revision: i32,
}

pub async fn create_work_with_origin_in(
    tx: &mut Transaction<'_, Postgres>,
    r: &CreateRequest,
    member: Option<Uuid>,
    origin: Option<WritingOrigin>,
) -> Result<SaveReceipt, WorkbenchError> {
    // Preserve old command identities. A request cannot be replayed to link a different plan.
    let command = hash(serde_json::to_vec(&match (member, origin) {
        (Some(member), Some(plan)) => json!(["create", r, member, plan.plan_ref, plan.revision]),
        (Some(member), None) => json!(["create", r, member]),
        (None, None) => json!(["create", r]),
        (None, Some(_)) => return Err(WorkbenchError::Invalid("writing_origin")),
    })?);
    ensure_request_owner_in(tx, r.request_id, RequestOwner::Work).await?;
    let mut result = if let Some(r) = replay(tx, r.request_id, &command).await? {
        r
    } else {
        let domain_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM observation_domain WHERE domain_ref=$1)",
        )
        .bind(r.domain_ref)
        .fetch_one(&mut **tx)
        .await?;
        if !domain_exists {
            return Err(WorkbenchError::Invalid("domainRef"));
        }
        if let (Some(owner), Some(plan)) = (member, origin) {
            let current: i32 = sqlx::query_scalar(
                "SELECT revision FROM insights_personal_writing_plan
                 WHERE plan_ref=$1 AND owner_member_ref=$2 AND domain_ref=$3 FOR SHARE",
            )
            .bind(plan.plan_ref)
            .bind(owner)
            .bind(r.domain_ref)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(WorkbenchError::NotFound)?;
            if current != plan.revision {
                return Err(WorkbenchError::Invalid("writing_plan_changed"));
            }
        }
        let work = Uuid::new_v4();
        if let Some(member) = member {
            sqlx::query("INSERT INTO linggan_creation_work(work_ref,domain_ref,saved_by,created_by_member_ref) VALUES($1,$2,'local_machine',$3)")
                .bind(work).bind(r.domain_ref).bind(member).execute(&mut **tx).await?;
        } else {
            sqlx::query("INSERT INTO linggan_creation_work(work_ref,domain_ref,saved_by) VALUES($1,$2,'local_machine')")
                .bind(work).bind(r.domain_ref).execute(&mut **tx).await?;
        }
        let mut doc = r.document.clone();
        prepare(tx, work, r.domain_ref, None, &mut doc).await?;
        let revision = append(tx, work, None, doc).await?;
        if let (Some(owner), Some(plan)) = (member, origin) {
            sqlx::query(
                "INSERT INTO insights_writing_handoff
                    (work_ref,plan_ref,plan_revision,owner_member_ref,domain_ref)
                 VALUES ($1,$2,$3,$4,$5)",
            )
            .bind(work)
            .bind(plan.plan_ref)
            .bind(plan.revision)
            .bind(owner)
            .bind(r.domain_ref)
            .execute(&mut **tx)
            .await?;
        }
        receipt(
            tx,
            work,
            r.request_id,
            &command,
            SaveReceipt {
                request_id: r.request_id,
                work_id: work,
                outcome: "accepted".into(),
                replayed: false,
                revision,
            },
        )
        .await?
    };
    redact(tx, r.domain_ref, &mut result.revision.document).await?;
    Ok(result)
}
pub async fn save(
    db: &Database,
    work: Uuid,
    r: &SaveRequest,
) -> Result<SaveReceipt, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let out = save_as_in(&mut tx, work, r, None).await?;
    tx.commit().await?;
    Ok(out)
}

pub async fn save_as_in(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    r: &SaveRequest,
    member: Option<Uuid>,
) -> Result<SaveReceipt, WorkbenchError> {
    let command = hash(serde_json::to_vec(&match member {
        Some(member) => json!(["save", work, r, member]),
        None => json!(["save", work, r]),
    })?);
    let mut out = save_in(
        tx,
        work,
        r.request_id,
        r.expected_revision,
        r.document.clone(),
        &command,
        None,
        false,
        false,
        false,
    )
    .await?;
    let (domain, _) = read_revision_in(tx, work, None).await?;
    redact(tx, domain, &mut out.revision.document).await?;
    Ok(out)
}

#[cfg(test)]
mod stored_document_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_citation_without_immutable_source_identity_is_distinguished() {
        let mut value = serde_json::to_value(WorkDocument::default()).unwrap();
        value["excerpts"] = json!([{
            "id": Uuid::new_v4(),
            "citation": {
                "sourceKind": "note",
                "sourceRef": Uuid::new_v4(),
                "workRef": Uuid::new_v4(),
                "field": "body",
                "sourceVersion": "legacy",
                "start": 0,
                "end": 1,
                "textHash": "hash",
                "location": null
            },
            "selectedText": "x",
            "textHash": "hash"
        }]);

        assert!(matches!(
            stored_document(value),
            Err(WorkbenchError::LegacyReferenceUnavailable)
        ));
    }

    #[test]
    fn current_document_still_decodes_strictly() {
        assert!(stored_document(serde_json::to_value(WorkDocument::default()).unwrap()).is_ok());
    }
}
pub async fn lock_save_in(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    request: Uuid,
) -> Result<(), WorkbenchError> {
    ensure_request_owner_in(tx, request, RequestOwner::Work).await?;
    lock(tx, work.to_string()).await
}

async fn save_in(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    request: Uuid,
    expected: Uuid,
    mut doc: WorkDocument,
    command: &str,
    adoption: Option<&AdoptionLink>,
    force_revision: bool,
    allow_epoch_rotation: bool,
    restore_adoption_parent: bool,
) -> Result<SaveReceipt, WorkbenchError> {
    lock_save_in(tx, work, request).await?;
    let mut submitted_experiences: Vec<Uuid> = doc
        .experience_slots
        .iter()
        .map(|slot| slot.experience_ref)
        .collect();
    submitted_experiences.sort_unstable();
    submitted_experiences.dedup();
    if !submitted_experiences.is_empty() {
        // A stale request can contain an experience even when the current server revision no
        // longer does. Serialize its fingerprint with withdrawal before accepting a receipt.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind("creation_assets:experience-gate")
            .execute(&mut **tx)
            .await?;
        let available: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_creation_experience WHERE experience_ref=ANY($1) AND state<>'withdrawn'")
            .bind(&submitted_experiences).fetch_one(&mut **tx).await?;
        if available != submitted_experiences.len() as i64 {
            let withdrawn: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_creation_experience WHERE experience_ref=ANY($1) AND state='withdrawn')")
                .bind(&submitted_experiences).fetch_one(&mut **tx).await?;
            return if withdrawn {
                let (_, current) = read_revision_in(tx, work, None).await?;
                if !allow_epoch_rotation
                    && current.id == expected
                    && doc.experience_epoch != current.document.experience_epoch
                {
                    Err(WorkbenchError::Invalid("experience_editor_reset_required"))
                } else {
                    Err(WorkbenchError::Invalid(
                        "experience_withdrawal_requires_reset",
                    ))
                }
            } else {
                Err(WorkbenchError::Source)
            };
        }
    }
    if let Some(r) = replay(tx, request, command).await? {
        return Ok(r);
    }
    let (domain, current) = read_revision_in(tx, work, None).await?;
    let (outcome, revision) = if current.id != expected {
        ("stale", current)
    } else {
        if !allow_epoch_rotation && doc.experience_epoch != current.document.experience_epoch {
            return Err(WorkbenchError::Invalid("experience_editor_reset_required"));
        }
        // An explicit immediate adoption undo restores the exact server-owned parent.
        // Its source lineage belongs to that parent, not to the candidate being undone.
        let restored = restore_adoption_parent.then(|| Box::new(doc.clone()));
        let lineage = restored.as_deref().unwrap_or(&current.document);
        prepare(tx, work, domain, Some(lineage), &mut doc).await?;
        if doc == current.document && adoption.is_none() && !force_revision {
            ("unchanged", current)
        } else {
            let revision = append(tx, work, Some(&current), doc).await?;
            if let Some(l) = adoption {
                sqlx::query("INSERT INTO linggan_creation_adoption(revision_ref,suggestion_ref,action,input_revision_ref,model_invocation_ref,method_version,work_ref) VALUES($1,$2,$3,$4,$5,$6,$7)").bind(revision.id).bind(l.suggestion_id).bind(&l.action).bind(l.input_revision).bind(l.model_invocation_ref).bind(&l.method_version).bind(work).execute(&mut **tx).await?;
            }
            ("accepted", revision)
        }
    };
    let out = receipt(
        tx,
        work,
        request,
        command,
        SaveReceipt {
            request_id: request,
            work_id: work,
            outcome: outcome.into(),
            replayed: false,
            revision,
        },
    )
    .await?;
    for experience in submitted_experiences {
        sqlx::query("INSERT INTO linggan_creation_experience_command_link(request_ref,experience_ref) VALUES($1,$2) ON CONFLICT DO NOTHING")
            .bind(request).bind(experience).execute(&mut **tx).await?;
    }
    Ok(out)
}
pub async fn adopt_in(
    tx: &mut Transaction<'_, Postgres>,
    work: Uuid,
    request: Uuid,
    expected: Uuid,
    doc: WorkDocument,
    link: &AdoptionLink,
) -> Result<SaveReceipt, WorkbenchError> {
    if link.input_revision != expected && link.action != "rewrite_selection" {
        return Err(WorkbenchError::Invalid("inputRevision"));
    }
    let command = hash(serde_json::to_vec(&json!([
        "adopt", work, request, expected, &doc, link
    ]))?);
    let mut receipt = save_in(
        tx,
        work,
        request,
        expected,
        doc,
        &command,
        Some(link),
        true,
        false,
        false,
    )
    .await?;
    let (domain, _) = read_revision_in(tx, work, None).await?;
    redact(tx, domain, &mut receipt.revision.document).await?;
    Ok(receipt)
}
pub async fn restore(
    db: &Database,
    work: Uuid,
    r: &RestoreRequest,
) -> Result<SaveReceipt, WorkbenchError> {
    let mut tx = db.pool().begin().await?;
    let command = hash(serde_json::to_vec(&json!(["restore", work, r]))?);
    ensure_request_owner_in(&mut tx, r.request_id, RequestOwner::Work).await?;
    lock(&mut tx, work.to_string()).await?;
    let (_, mut revision) = read_revision_in(&mut tx, work, Some(r.restore_revision)).await?;
    let (_, current) = read_revision_in(&mut tx, work, None).await?;
    // Restoring manuscript content must not silently sever or change its current idea box.
    revision.document.idea_ref = current.document.idea_ref;
    revision.document.idea_name = current.document.idea_name.clone();
    revision.document.writing_template = current.document.writing_template.clone();
    if current.document.idea_name.is_some() {
        revision.document.angle = current.document.angle.clone();
    }
    let undo_adoption: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_creation_revision r
         JOIN linggan_creation_adoption a USING (revision_ref)
         WHERE r.work_ref=$1 AND r.revision_ref=$2 AND r.previous_revision_ref=$3
           AND a.action='rewrite_selection')",
    )
    .bind(work)
    .bind(current.id)
    .bind(r.restore_revision)
    .fetch_one(&mut *tx)
    .await?;
    let mut out = save_in(
        &mut tx,
        work,
        r.request_id,
        r.expected_revision,
        revision.document,
        &command,
        None,
        true,
        false,
        undo_adoption,
    )
    .await?;
    let (domain, _) = read_revision_in(&mut tx, work, None).await?;
    redact(&mut tx, domain, &mut out.revision.document).await?;
    tx.commit().await?;
    Ok(out)
}

/// Resume after withdrawal from the stored server revision, never from the editor's stale body.
pub async fn reset_withdrawn(
    db: &Database,
    work: Uuid,
    r: &ResetWithdrawnRequest,
) -> Result<SaveReceipt, WorkbenchError> {
    let command = hash(serde_json::to_vec(&json!(["reset_withdrawn", work, r]))?);
    let mut tx = db.pool().begin().await?;
    ensure_request_owner_in(&mut tx, r.request_id, RequestOwner::Work).await?;
    lock(&mut tx, work.to_string()).await?;
    if let Some(mut result) = replay(&mut tx, r.request_id, &command).await? {
        let (domain, _) = read_revision_in(&mut tx, work, None).await?;
        redact(&mut tx, domain, &mut result.revision.document).await?;
        tx.commit().await?;
        return Ok(result);
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind("creation_assets:experience-gate")
        .execute(&mut *tx)
        .await?;
    let (domain, current) = read_revision_in(&mut tx, work, None).await?;
    let mut doc = current.document.clone();
    if current.id == r.expected_revision {
        let withdrawn = super::experience_fragments::withdrawn_history(&mut tx, work).await?;
        if withdrawn.is_empty() {
            return Err(WorkbenchError::Invalid("experience_reset_not_required"));
        }
        doc.experience_epoch = Some(Uuid::new_v4());
        let removed: Vec<Uuid> = doc
            .experience_slots
            .iter()
            .filter(|slot| withdrawn.contains(&slot.experience_ref))
            .map(|slot| slot.paragraph_id)
            .collect();
        doc.paragraphs
            .retain(|paragraph| !removed.contains(&paragraph.id));
        doc.experience_slots
            .retain(|slot| !withdrawn.contains(&slot.experience_ref));
        doc.experience_gaps.retain(|id| !removed.contains(id));
        doc.paragraph_steps
            .retain(|tag| !removed.contains(&tag.paragraph_id));
        doc.uses.retain(|usage| !matches!(usage.target, UseTarget::Paragraph { paragraph_id } if removed.contains(&paragraph_id)));
        for id in withdrawn {
            sqlx::query("INSERT INTO linggan_creation_experience_reset(request_ref,work_ref,experience_ref) VALUES($1,$2,$3)")
                .bind(r.request_id).bind(work).bind(id).execute(&mut *tx).await?;
        }
    }
    let mut out = save_in(
        &mut tx,
        work,
        r.request_id,
        r.expected_revision,
        doc,
        &command,
        None,
        true,
        true,
        false,
    )
    .await?;
    redact(&mut tx, domain, &mut out.revision.document).await?;
    tx.commit().await?;
    Ok(out)
}
pub async fn place(
    db: &Database,
    work: Uuid,
    r: &PlaceRequest,
) -> Result<SaveReceipt, WorkbenchError> {
    let command = hash(serde_json::to_vec(&json!(["place", work, r]))?);
    let mut tx = db.pool().begin().await?;
    ensure_request_owner_in(&mut tx, r.request_id, RequestOwner::Work).await?;
    lock(&mut tx, work.to_string()).await?;
    let mut out = if let Some(out) = replay(&mut tx, r.request_id, &command).await? {
        out
    } else {
        let (domain, current) = read_revision_in(&mut tx, work, None).await?;
        if current.id != r.expected_revision {
            receipt(
                &mut tx,
                work,
                r.request_id,
                &command,
                SaveReceipt {
                    request_id: r.request_id,
                    work_id: work,
                    outcome: "stale".into(),
                    replayed: false,
                    revision: current,
                },
            )
            .await?
        } else {
            let mut doc = current.document.clone();
            let c = doc
                .canvas
                .iter()
                .find(|c| c.id == r.canvas_id)
                .cloned()
                .ok_or(WorkbenchError::Invalid("canvasId"))?;
            if r.targets.is_empty() || r.targets.len() > 30 {
                return Err(WorkbenchError::Invalid("targets"));
            }
            let text = if c.expression.is_empty() {
                let e = doc
                    .excerpts
                    .iter()
                    .find(|e| Some(e.id) == c.excerpt_id)
                    .ok_or(WorkbenchError::Invalid("excerptId"))?;
                let v = crate::content_workbench_sources::validate_citation_in_domain(
                    &mut tx,
                    &e.citation,
                    domain,
                )
                .await
                .map_err(|_| WorkbenchError::Source)?;
                v.selected_text
            } else {
                if let Some(id) = c.excerpt_id {
                    let e = doc
                        .excerpts
                        .iter()
                        .find(|e| e.id == id)
                        .ok_or(WorkbenchError::Invalid("excerptId"))?;
                    crate::content_workbench_sources::validate_citation_in_domain(
                        &mut tx,
                        &e.citation,
                        domain,
                    )
                    .await
                    .map_err(|_| WorkbenchError::Source)?;
                }
                c.expression.clone()
            };
            for target in &r.targets {
                if validation::target_text(&doc, target).is_none() {
                    return Err(WorkbenchError::Invalid("target"));
                }
            }
            for target in &r.targets {
                if doc.uses.iter().any(|u| {
                    u.canvas_id == c.id
                        && u.expression_revision == c.expression_revision
                        && u.target == *target
                }) {
                    continue;
                }
                let dest = target_mut(&mut doc, target).ok_or(WorkbenchError::Invalid("target"))?;
                if !dest.is_empty() {
                    dest.push_str("\n\n");
                }
                dest.push_str(&text);
                let placed = hash(dest.as_bytes());
                doc.uses.push(MaterialUse {
                    source_span: None,
                    id: Uuid::new_v4(),
                    canvas_id: c.id,
                    expression_revision: c.expression_revision,
                    excerpt_id: c.excerpt_id,
                    target: target.clone(),
                    placed_text_hash: placed,
                    state: UseState::Current,
                    content_origin: if c.expression.is_empty()
                        || doc
                            .excerpts
                            .iter()
                            .find(|e| Some(e.id) == c.excerpt_id)
                            .and_then(|e| e.selected_text.as_deref())
                            .is_some_and(|raw| raw_present(&text, raw))
                    {
                        ContentOrigin::Excerpt
                    } else {
                        ContentOrigin::Expression
                    },
                });
            }
            prepare(&mut tx, work, domain, Some(&current.document), &mut doc).await?;
            let revision = if doc == current.document {
                current
            } else {
                append(&mut tx, work, Some(&current), doc).await?
            };
            receipt(
                &mut tx,
                work,
                r.request_id,
                &command,
                SaveReceipt {
                    request_id: r.request_id,
                    work_id: work,
                    outcome: "accepted".into(),
                    replayed: false,
                    revision,
                },
            )
            .await?
        }
    };
    let (domain, _) = read_revision_in(&mut tx, work, None).await?;
    redact(&mut tx, domain, &mut out.revision.document).await?;
    tx.commit().await?;
    Ok(out)
}
