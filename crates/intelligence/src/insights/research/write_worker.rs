//! The worker can act only for a recorded change. Human commands keep their
//! existing administrator check; no public command accepts a system principal.
use super::super::read;
use super::*;
use std::collections::BTreeSet;

pub(super) fn member(actor: Uuid) -> Option<Uuid> {
    (!actor.is_nil()).then_some(actor)
}

pub(super) async fn authorize(
    conn: &mut PgConnection,
    actor: Uuid,
    domain: Uuid,
    work: Uuid,
    change: Option<Uuid>,
    withdrawal: bool,
) -> Result<bool> {
    let Some(change) = change else {
        return lock_domain(conn, actor, domain).await;
    };
    if !actor.is_nil() {
        return Ok(false);
    }
    // Disabling a policy must not prevent the corresponding withdrawals.
    Ok(sqlx::query_scalar::<_, Uuid>(
        "SELECT d.domain_ref FROM observation_domain d
         JOIN insights_research_change c USING(domain_ref)
         WHERE c.change_ref=$1 AND d.domain_ref=$2 AND c.work_ref=$3
          AND c.state IN ('received','retry')
          AND ($4 OR EXISTS(SELECT FROM insights_research_active_scope s
           JOIN insights_external_scope e USING(domain_ref)
           WHERE s.domain_ref=d.domain_ref AND e.content_public_ref=$3))
         FOR UPDATE OF d",
    )
    .bind(change)
    .bind(domain)
    .bind(work)
    .bind(withdrawal)
    .fetch_optional(conn)
    .await?
    .is_some())
}

pub(in crate::insights::research) async fn worker_evidence(
    db: &Database,
    change: Uuid,
    command: &EvidenceCommand,
) -> Result<WriteOutcome> {
    register_evidence_from(db, command, Some(change)).await
}
pub(in crate::insights::research) async fn worker_revision(
    db: &Database,
    change: Uuid,
    command: &RevisionCommand,
) -> Result<WriteOutcome> {
    if command.kind != "block" || command.origin != "computed" {
        return Ok(WriteOutcome::Rejected("invalid_worker_output"));
    }
    accept_revision_from(db, command, Some(change)).await
}
pub(in crate::insights::research) async fn worker_recheck(
    db: &Database,
    id: Uuid,
    change: &SourceChange,
) -> Result<SourceChangeOutcome> {
    if change.kind == SourceChangeKind::Restore {
        return Ok(SourceChangeOutcome {
            error: Some("manual_restore_required"),
            ..Default::default()
        });
    }
    recheck::recheck_from(db, change, Some(id)).await
}

/// Link only the exact visible revision. Legacy cards have no producer link;
/// a new production claim needs a verified, unique originating invocation.
async fn link(
    conn: &mut PgConnection,
    request: Uuid,
    need: Uuid,
    revision: Uuid,
    slot: &str,
    domain: Uuid,
) -> Result<()> {
    let receipts:Vec<(Uuid,String,bool)>=sqlx::query_as(
        "SELECT DISTINCT p.invocation_ref,b.disposition,(i.budget_domain_ref IS NOT DISTINCT FROM $3) AS attributable
         FROM insights_research_provenance p JOIN insights_research_binding b USING(binding_ref)
         JOIN linggan_model_invocation i USING(invocation_ref)
         WHERE b.need_ref=$1 AND p.revision_ref=$2 AND b.disposition IN ('shared','produced')
           AND i.state='succeeded' AND i.dispatch_state='started' AND EXISTS (
             SELECT FROM insights_research_demand d WHERE d.need_ref=b.need_ref
             AND d.request_ref=$4 AND d.state='active' AND d.created_at <= i.finished_at)
           AND NOT EXISTS(SELECT FROM insights_research_provenance other
             WHERE other.revision_ref=p.revision_ref AND other.invocation_ref IS DISTINCT FROM i.invocation_ref)
           AND EXISTS (SELECT FROM linggan_ai_batch_item bi WHERE bi.item_ref=b.item_ref AND bi.batch_ref=i.batch_ref)
           AND b.batch_ref=i.batch_ref AND b.accepted_result_ref=p.result_ref
           AND EXISTS(SELECT FROM insights_research_dependency e WHERE e.revision_ref=p.revision_ref
                      AND e.fragment_key=p.fragment_key)
           AND ((b.producer_kind='core' AND EXISTS(
            SELECT FROM linggan_content_understanding_result r JOIN linggan_content_understanding_request req USING(request_ref) WHERE r.request_ref=b.supplier_request_ref
            AND req.item_ref=b.item_ref AND r.request_ref=p.result_ref AND r.invocation_ref=i.invocation_ref AND r.result IS NOT NULL))
           OR (b.producer_kind='deep' AND EXISTS(
            SELECT FROM linggan_content_understanding_deep a WHERE a.analysis_ref=p.result_ref
            AND EXISTS (SELECT FROM linggan_content_understanding_deep_request r WHERE r.request_ref=a.analysis_ref AND r.item_ref=b.item_ref)
            AND a.analysis_ref=b.supplier_request_ref AND a.invocation_ref=i.invocation_ref)))"
    ).bind(need).bind(revision).bind(domain).bind(request).fetch_all(&mut *conn).await?;
    let (invocation, basis) = match receipts.as_slice() {
        [(id, basis, true)] => (Some(*id), basis.as_str()),
        // Historical calls can have a known subscription but no budget domain.
        // Preserve the indirect trace without asserting a direct charge.
        [(_, basis, false)] if basis == "shared" => (None, "shared"),
        _ => (None, "existing"),
    };
    sqlx::query(
        "INSERT INTO insights_research_fulfillment
       (request_ref,component_key,revision_ref,invocation_ref,basis) VALUES($1,$2,$3,$4,$5)
       ON CONFLICT DO NOTHING",
    )
    .bind(request)
    .bind(slot)
    .bind(revision)
    .bind(invocation)
    .bind(basis)
    .execute(conn)
    .await?;
    Ok(())
}

pub(in crate::insights::research) async fn fulfill_current(
    db: &Database,
    profile: Uuid,
) -> Result<usize> {
    let mut tx = db.pool().begin().await?;
    let pending=sqlx::query(
        "SELECT r.request_ref,r.member_ref,r.requested_component,p.domain_ref,e.role,s.purpose,s.policy_revision
         FROM insights_research_request r JOIN insights_note_semantic_profile p USING(profile_ref)
         JOIN insights_research_active_scope s USING(domain_ref)
         JOIN insights_external_scope e ON e.domain_ref=p.domain_ref AND e.content_public_ref=p.subject_ref
         WHERE p.profile_ref=$1 AND p.visible AND p.source_kind='external_material'
           AND r.status='pending' AND NOT r.historical AND r.created_at>=s.enabled_at
         ORDER BY r.request_ref FOR UPDATE OF r"
    ).bind(profile).fetch_all(&mut *tx).await?;
    let mut completed = 0;
    for row in pending {
        let request: Uuid = row.try_get("request_ref")?;
        let member: Uuid = row.try_get("member_ref")?;
        let domain: Uuid = row.try_get("domain_ref")?;
        let expected: &[&str] = if row.try_get::<&str, _>("role")? == "primary"
            && row.try_get::<&str, _>("purpose")? == "operating"
        {
            &["conclusion", "construction"]
        } else {
            &["expression"]
        };
        let requested: Option<String> = row.try_get("requested_component")?;
        let expected = match requested.as_deref() {
            Some(component) if expected.contains(&component) => &[component][..],
            Some(_) => continue,
            None => expected,
        };
        let bindings: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
            "SELECT n.need_ref,d.component_key,n.state,
                (n.detail->'text_satisfied_visual_pending'='true'::jsonb
                 AND n.reason IN ('missing_image','missing_material','dispatch_closed')) IS TRUE
             FROM insights_research_demand d JOIN insights_research_need n USING(need_ref)
             WHERE d.request_ref=$1 AND d.source_kind='member' AND d.source_ref=$1
               AND d.required AND d.state='active' AND n.profile_ref=$2 AND n.domain_ref=$3
               AND d.component_key=n.question_key AND n.lane='A' AND n.policy_revision=$4
               AND n.state NOT IN ('cancelled','superseded')",
        )
        .bind(request)
        .bind(profile)
        .bind(domain)
        .bind(row.try_get::<i32, _>("policy_revision")?)
        .fetch_all(&mut *tx)
        .await?;
        if bindings.is_empty() {
            continue;
        }
        let blocks = read::member_blocks(&mut tx, profile, member).await?;
        let mut fulfilled = BTreeSet::new();
        for (need, slot, state, visual_pending) in &bindings {
            let ready_for_member = matches!(state.as_str(), "reused" | "available")
                || (*visual_pending && slot == "construction" && state == "waiting");
            if !ready_for_member || !expected.contains(&slot.as_str()) {
                continue;
            }
            let Some(block) = blocks.iter().find(|b| b["slot"] == *slot) else {
                continue;
            };
            let Some(revision) = read::complete_revision(&mut tx, block, slot).await? else {
                continue;
            };
            link(&mut tx, request, *need, revision, slot, domain).await?;
            fulfilled.insert(slot.as_str());
        }
        if bindings.len() == expected.len() && expected.iter().all(|k| fulfilled.contains(k)) {
            completed += sqlx::query(
                "UPDATE insights_research_request SET status='fulfilled',ended_at=scope_001_now(),
              reason='required_components_available' WHERE request_ref=$1 AND status='pending'",
            )
            .bind(request)
            .execute(&mut *tx)
            .await?
            .rows_affected() as usize;
            sqlx::query(
                "UPDATE insights_research_demand SET state='ended',ended_at=scope_001_now()
                       WHERE request_ref=$1 AND state='active'",
            )
            .bind(request)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(completed)
}
