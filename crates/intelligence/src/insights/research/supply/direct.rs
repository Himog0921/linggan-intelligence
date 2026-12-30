//! Append approved Codex session research to an existing P13 component.
//! No supplier, dispatch receipt or model invocation is created.

mod ledger;
mod manifest;

use self::{
    ledger::{Approval, Replay, append, recorded_replay},
    manifest::{Batch, Slot},
};
use super::{Need, preview::current_need, publish, recipe, shared_supply, storage_error};
use crate::{
    insights::research::{
        scope,
        source::{self, SourceSpec},
        work_lane, write,
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

const METHOD: &str = "codex-session-original-research.v1";
const PRODUCER: &str = "codex_session";

fn fail(reason: &'static str) -> sqlx::Error {
    sqlx::Error::Protocol(reason.into())
}

#[derive(Serialize)]
pub struct Preview {
    pub approval_sha256: String,
    pub manifest_sha256: String,
    pub slots: Vec<SlotPreview>,
}

#[derive(Serialize)]
pub struct SlotPreview {
    pub work_ref: Uuid,
    pub profile_ref: Uuid,
    pub slot: String,
    pub need_ref: Uuid,
    pub expected_revision_ref: Option<Uuid>,
    pub append_keys: Vec<String>,
    pub retained_keys: Vec<String>,
    pub text_satisfied_before: bool,
    pub text_satisfied_after: bool,
    pub gap_codes: Value,
}

#[derive(Serialize)]
pub struct ApplyReport {
    pub approval_sha256: String,
    pub manifest_sha256: String,
    pub slots: Vec<SlotReport>,
    pub appended: usize,
    pub replayed: usize,
}

#[derive(Serialize)]
pub struct SlotReport {
    pub work_ref: Uuid,
    pub profile_ref: Uuid,
    pub slot: String,
    pub revision_ref: Uuid,
    pub replayed: bool,
}

struct ReviewedSlot<'a> {
    slot: &'a Slot,
    need: Need<'a>,
    need_detail: Value,
    replay: Option<Replay>,
    material_snapshot: String,
    previous: publish::Previous,
    plan: recipe::Plan,
    satisfied: bool,
    sources: Vec<Vec<SourceSpec>>,
}

impl ReviewedSlot<'_> {
    fn keys(&self) -> Vec<&str> {
        self.slot.fragments.iter().map(|f| f.key.as_str()).collect()
    }

    fn projection(&self) -> (Value, bool) {
        let mut fragments = self.previous.fragments.clone();
        fragments.extend(self.slot.fragments.iter().map(|f| {
            (
                f.key.clone(),
                json!({"fragment_key": f.key, "text": f.text, "claim_kind": f.claim_kind()}),
            )
        }));
        publish::projection_payload(
            &self.previous.payload,
            &fragments,
            &self.slot.slot,
            &self.plan,
            self.satisfied,
            self.previous
                .withdrawals
                .clone()
                .and_then(|pending| pending.after_research(self.keys())),
        )
    }

    fn check_previous(&self) -> sqlx::Result<()> {
        if self.previous.reference != self.slot.expected_revision_ref {
            return Err(fail("direct_research_revision_changed"));
        }
        if !self.previous.fully_preservable() {
            return Err(fail("direct_research_prior_proof_unavailable"));
        }
        if self
            .keys()
            .iter()
            .any(|k| self.previous.fragments.contains_key(*k))
        {
            return Err(fail("direct_research_key_already_present"));
        }
        Ok(())
    }

    fn preview(&self) -> SlotPreview {
        let (payload, _) = self.projection();
        SlotPreview {
            work_ref: self.slot.work_ref,
            profile_ref: self.slot.profile_ref,
            slot: self.slot.slot.clone(),
            need_ref: self.need.reference,
            expected_revision_ref: self.slot.expected_revision_ref,
            append_keys: self.slot.fragments.iter().map(|f| f.key.clone()).collect(),
            retained_keys: self.previous.fragments.keys().cloned().collect(),
            text_satisfied_before: self.previous.satisfies(&self.slot.slot),
            text_satisfied_after: self.satisfied,
            gap_codes: payload["gap_codes"].clone(),
        }
    }
}

/// Preview validates the live base and freezes the literal manifest bytes.
pub async fn preview(
    db: &Database,
    actor: Uuid,
    domain: Uuid,
    input: &str,
) -> sqlx::Result<Preview> {
    let batch = Batch::parse(input)?;
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    if !preview_admin(&mut tx, actor, domain).await? {
        return Err(fail("direct_research_admin_required"));
    }
    let prepared = review_batch(&mut tx, domain, &batch, None).await?;
    for slot in &prepared {
        slot.check_previous()?;
    }
    let manifest_sha256 = content_hash(input);
    let approval_sha256 = approval(&manifest_sha256, actor, domain, &prepared);
    let slots = prepared.iter().map(ReviewedSlot::preview).collect();
    tx.rollback().await?;
    Ok(Preview {
        approval_sha256,
        manifest_sha256,
        slots,
    })
}

/// Revalidate the approved snapshot before entering the existing writer.
pub async fn apply(
    db: &Database,
    actor: Uuid,
    domain: Uuid,
    input: &str,
    approval_sha256: &str,
) -> sqlx::Result<ApplyReport> {
    let batch = Batch::parse(input)?;
    let mut tx = db.pool().begin().await?;
    if !write::lock_domain(&mut tx, actor, domain).await? {
        return Err(fail("direct_research_admin_required"));
    }
    let manifest_sha256 = content_hash(input);
    let authorization = Approval {
        actor,
        digest: approval_sha256,
        manifest: &manifest_sha256,
    };
    let prepared = review_batch(&mut tx, domain, &batch, Some(&authorization)).await?;
    if approval_sha256 != approval(&manifest_sha256, actor, domain, &prepared) {
        return Err(fail("direct_research_approval_mismatch"));
    }
    let mut results = Vec::with_capacity(prepared.len());
    for slot in prepared {
        let revision = if let Some(replay) = &slot.replay {
            replay.revision
        } else {
            slot.check_previous()?;
            append(
                &mut tx,
                &slot,
                actor,
                &authorization.event_key(slot.slot),
                approval_sha256,
            )
            .await?
        };
        results.push(SlotReport {
            work_ref: slot.slot.work_ref,
            profile_ref: slot.slot.profile_ref,
            slot: slot.slot.slot.clone(),
            revision_ref: revision,
            replayed: slot.replay.is_some(),
        });
    }
    let replayed = results.iter().filter(|result| result.replayed).count();
    let appended = results.len() - replayed;
    tx.commit().await?;
    Ok(ApplyReport {
        approval_sha256: approval_sha256.into(),
        manifest_sha256,
        slots: results,
        appended,
        replayed,
    })
}

async fn preview_admin(conn: &mut PgConnection, actor: Uuid, domain: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM observation_domain d
         JOIN linggan_ops_member m ON m.member_ref=$1 AND m.state='active' AND m.role='admin'
         WHERE d.domain_ref=$2)",
    )
    .bind(actor)
    .bind(domain)
    .fetch_one(conn)
    .await
}

fn approval(manifest: &str, actor: Uuid, domain: Uuid, prepared: &[ReviewedSlot<'_>]) -> String {
    let observations: Vec<_> = prepared
        .iter()
        .map(|slot| {
            (
                slot.need.reference,
                slot.need.change,
                &slot.material_snapshot,
            )
        })
        .collect();
    content_hash(&json!([METHOD, actor, domain, manifest, observations]).to_string())
}

async fn review_batch<'a>(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    batch: &'a Batch,
    approval: Option<&Approval<'_>>,
) -> sqlx::Result<Vec<ReviewedSlot<'a>>> {
    let mut slots = Vec::with_capacity(batch.slots.len());
    for slot in &batch.slots {
        slots.push(review_slot(tx, domain, slot, approval).await?);
    }
    Ok(slots)
}

async fn review_slot<'a>(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    slot: &'a Slot,
    approval: Option<&Approval<'_>>,
) -> sqlx::Result<ReviewedSlot<'a>> {
    let eligible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_note_semantic_profile p
         WHERE p.profile_ref=$1 AND p.domain_ref=$2 AND p.subject_ref=$3
           AND p.source_kind='external_material' AND p.visible
           AND NOT EXISTS(SELECT FROM insights_owned_content o WHERE o.content_public_ref=p.subject_ref))",
    ).bind(slot.profile_ref).bind(domain).bind(slot.work_ref).fetch_one(&mut **tx).await?;
    let source_scope = scope::source_scope(tx, domain, slot.work_ref).await?;
    let Some(source_scope) = source_scope.filter(|s| {
        eligible
            && s.read_enabled
            && s.purpose.as_deref() == Some("operating")
            && s.role == "primary"
    }) else {
        return Err(fail("direct_research_profile_unavailable"));
    };
    let replay = match approval {
        Some(approval) => recorded_replay(tx, domain, slot, approval).await?,
        None => None,
    };
    let need_ref = match &replay {
        Some(recorded) => recorded.need_ref,
        None => current_need(tx, domain, slot.profile_ref, slot.work_ref, &slot.slot)
            .await?
            .ok_or_else(|| fail("direct_research_need_unavailable"))?,
    };
    let (change, detail): (Uuid, Value) = sqlx::query_as(
        "SELECT n.last_change,n.detail FROM insights_research_need n
         JOIN insights_research_active_scope a USING(domain_ref,policy_revision)
         WHERE n.need_ref=$1 AND n.state NOT IN ('cancelled','superseded')
           AND EXISTS(SELECT FROM insights_research_demand d WHERE d.need_ref=n.need_ref
                       AND d.source_kind='auto' AND d.source_ref=n.profile_ref
                       AND d.component_key=n.question_key AND d.state='active')",
    )
    .bind(need_ref)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| fail("direct_research_need_unavailable"))?;
    let need = Need {
        domain,
        profile: slot.profile_ref,
        work: slot.work_ref,
        slot: &slot.slot,
        reference: need_ref,
        change,
    };
    let previous = publish::current(tx, &need, &source_scope).await?;
    if let Some(recorded) = &replay {
        recorded.verify(slot, &previous)?;
    }
    let packet = shared_supply::packet(tx, domain, slot.work_ref)
        .await
        .map_err(storage_error)?
        .ok_or_else(|| fail("direct_research_material_unavailable"))?;
    let satisfied = publish::satisfies(
        previous
            .fragments
            .keys()
            .filter(|key| previous.attributed.contains(*key))
            .map(String::as_str)
            .chain(slot.fragments.iter().map(|fragment| fragment.key.as_str())),
        &slot.slot,
    );
    let mut plan = recipe::Plan::new(&slot.slot, &packet, &previous, false);
    if satisfied {
        plan.settle_direct_text(&slot.slot);
    }
    if previous.has_content() {
        plan.origin("reuse_published");
    }
    plan.origin(PRODUCER);
    let sources = review_sources(tx, domain, slot).await?;
    Ok(ReviewedSlot {
        slot,
        need,
        need_detail: detail,
        replay,
        material_snapshot: packet.snapshot.material_snapshot_identity,
        previous,
        plan,
        satisfied,
        sources,
    })
}

async fn review_sources(
    conn: &mut PgConnection,
    domain: Uuid,
    slot: &Slot,
) -> sqlx::Result<Vec<Vec<SourceSpec>>> {
    let basis = work_lane::direct_basis(conn, domain, slot.work_ref)
        .await?
        .ok_or_else(|| fail("direct_research_source_unavailable"))?;
    let mut sources = Vec::with_capacity(slot.fragments.len());
    for fragment in &slot.fragments {
        let mut citations = Vec::with_capacity(fragment.citations.len());
        for item in &fragment.citations {
            let spec = item
                .source(slot, domain, &basis)
                .ok_or_else(|| fail("direct_research_source_changed"))?;
            if source::recheck(conn, &spec).await?.is_none() {
                return Err(fail("direct_research_quote_unverified"));
            }
            citations.push(spec);
        }
        sources.push(citations);
    }
    Ok(sources)
}
