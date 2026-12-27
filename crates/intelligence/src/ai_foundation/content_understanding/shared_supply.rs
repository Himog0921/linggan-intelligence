//! Read the original research producers and their published results at current material identity.
use super::{FoundationError, METHOD, Packet, Receipt, deep, deep_manifest, generate_deep, source};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub(crate) use deep_manifest::{SubQuestion, default_sub_questions};

pub(crate) const CORE_METHOD: &str = METHOD;
pub(crate) const DEEP_METHOD: &str = generate_deep::METHOD;

pub(crate) struct Attempt {
    pub request: Uuid,
    pub command: Uuid,
    pub batch: Uuid,
    pub item: Uuid,
    pub invocation: Option<Uuid>,
    pub fingerprint: String,
    pub state: String,
    pub reason: Option<String>,
}

impl Attempt {
    fn from_row(row: &sqlx::postgres::PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            request: row.try_get("request_ref")?,
            command: row.try_get("command_ref")?,
            batch: row.try_get("batch_ref")?,
            item: row.try_get("item_ref")?,
            invocation: row.try_get("invocation_ref")?,
            fingerprint: row.try_get("input_fingerprint")?,
            state: row.try_get("state")?,
            reason: row.try_get("reason")?,
        })
    }

    pub(crate) fn in_flight(&self) -> bool {
        matches!(self.state.as_str(), "pending" | "running")
    }

    fn reused(&self) -> Receipt {
        Receipt {
            request_ref: self.request,
            batch_ref: self.batch,
            item_ref: self.item,
            reused: true,
        }
    }
}

pub(crate) struct CoreSupply {
    pub attempt: Attempt,
    pub card: Value,
    pub basis: Value,
}

impl CoreSupply {
    pub(crate) fn result(&self) -> Uuid {
        self.basis["revisionRef"]
            .as_str()
            .and_then(|value| value.parse().ok())
            .unwrap_or(self.attempt.request)
    }
}

pub(crate) async fn packet(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: Uuid,
) -> Result<Option<Packet>, FoundationError> {
    let cutoff = linggan_evidence::research_dossier::cutoff_in(tx, None).await?;
    match source::load(tx, domain, work, &cutoff).await {
        Ok(packet) => Ok(Some(packet)),
        Err(FoundationError::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) enum CoreLookup {
    Published(CoreSupply),
    Attempted(Attempt),
    Missing { snapshot_changed: bool },
}

/// Match the original L1 shared work identity. Every candidate still needs a live source grant.
pub(crate) async fn core(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    packet: &Packet,
) -> Result<CoreLookup, FoundationError> {
    let work = packet.snapshot.work_ref;
    let identity = &packet.snapshot.material_snapshot_identity;
    let row = sqlx::query(
        "SELECT r.request_ref,r.domain_ref,r.command_ref,r.batch_ref,r.item_ref,c.state,
                c.invocation_ref,r.input_hash AS input_fingerprint,
                coalesce(c.failure_code,c.wait_reason) AS reason,
                s.request_ref IS NOT NULL AS published
         FROM linggan_content_understanding_request r
         JOIN linggan_ai_research_item_outcome c USING(item_ref)
         LEFT JOIN linggan_content_understanding_saved_core s USING(request_ref)
         WHERE r.work_ref=$1 AND r.material_snapshot_identity=$2 AND r.method_version=$3
           AND EXISTS (SELECT FROM insights_research_usage u
                WHERE u.domain_ref=r.domain_ref AND u.content_public_ref=r.work_ref)
         ORDER BY published DESC,(c.failure_code IS NOT DISTINCT FROM 'ai_dispatch_unknown') DESC,
                  (c.state IN ('pending','running')) DESC,(r.domain_ref=$4) DESC,
                  r.created_at DESC,r.request_ref DESC LIMIT 1",
    )
    .bind(work)
    .bind(identity)
    .bind(CORE_METHOD)
    .bind(domain)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(row) = row {
        let mut attempt = Attempt::from_row(&row)?;
        if row.try_get::<bool, _>("published")?
            && let Some((card, basis)) =
                deep::current_card_basis_in(tx, work, attempt.request, identity).await?
        {
            return Ok(CoreLookup::Published(CoreSupply {
                attempt,
                card,
                basis,
            }));
        }
        if attempt.reason.as_deref() == Some("ai_dispatch_unknown")
            && !super::prior_dispatch_unresolved_in(tx, packet).await?
        {
            attempt.reason = Some("automatic_material_already_attempted".into());
        }
        return Ok(CoreLookup::Attempted(attempt));
    }
    let snapshot_changed = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM linggan_content_understanding_saved_core s
          JOIN linggan_content_understanding_request r USING(request_ref)
          WHERE s.work_ref=$1 AND s.method_version=$2 AND s.material_snapshot_identity<>$3
            AND EXISTS (SELECT FROM insights_research_usage u
              WHERE u.domain_ref=r.domain_ref AND u.content_public_ref=s.work_ref))",
    )
    .bind(work)
    .bind(CORE_METHOD)
    .bind(identity)
    .fetch_one(&mut **tx)
    .await?;
    Ok(CoreLookup::Missing { snapshot_changed })
}

pub(crate) struct DeepRequest<'a> {
    pub mode: &'a str,
    pub base_mode: Option<&'a str>,
    pub questions: &'a [SubQuestion],
}

pub(crate) struct DeepSupply {
    pub attempt: Attempt,
    pub questions: Vec<SubQuestion>,
    pub findings: Option<Value>,
    pub statuses: Option<Value>,
}

impl DeepSupply {
    pub(crate) fn contains(&self, question: &SubQuestion) -> bool {
        self.questions.iter().any(|old| old == question)
    }

    pub(crate) fn status(&self, question: &SubQuestion) -> Option<&str> {
        if !self.contains(question) {
            return None;
        }
        self.statuses
            .as_ref()?
            .as_array()?
            .iter()
            .find_map(|status| {
                (status["id"].as_str() == Some(question.id.as_str()))
                    .then(|| status["status"].as_str())
                    .flatten()
            })
    }
}

pub(crate) async fn deep_results(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    packet: &Packet,
    core: &CoreSupply,
    request: &DeepRequest<'_>,
) -> Result<(Value, Vec<DeepSupply>), FoundationError> {
    let (manifest, _) = deep_manifest::build(
        packet,
        &core.card,
        request.mode,
        request.base_mode,
        request.questions,
        DEEP_METHOD,
        &core.basis,
    )
    .map_err(|_| FoundationError::Invalid)?;
    let attempts = stored_deep(
        tx,
        domain,
        core.attempt.request,
        request,
        &core.basis,
        &manifest,
    )
    .await?;
    Ok((manifest, attempts))
}

async fn stored_deep(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    core: Uuid,
    request: &DeepRequest<'_>,
    basis: &Value,
    manifest: &Value,
) -> Result<Vec<DeepSupply>, FoundationError> {
    let rows = sqlx::query(
        "SELECT r.request_ref,r.request_ref AS command_ref,r.domain_ref,r.batch_ref,r.item_ref,
                r.input_fingerprint,r.sub_questions,c.state,c.invocation_ref,
                coalesce(c.failure_code,c.wait_reason) AS reason,d.findings,d.sub_question_status
         FROM linggan_content_understanding_deep_request r
         JOIN linggan_ai_batch_item a ON a.item_ref=r.item_ref AND a.batch_ref=r.batch_ref
         JOIN linggan_ai_research_item_outcome c ON c.item_ref=a.item_ref
         LEFT JOIN linggan_content_understanding_deep d ON d.analysis_ref=r.request_ref
              AND d.core_ref=r.core_ref AND d.domain_ref=r.domain_ref AND d.research_mode=r.research_mode
              AND d.invocation_ref=c.invocation_ref AND d.method_version=$7
         WHERE r.domain_ref=$1 AND r.core_ref=$2 AND r.research_mode=$3
           AND r.base_mode IS NOT DISTINCT FROM $4 AND r.core_basis=$5 AND r.input_manifest=$6
         ORDER BY (d.analysis_ref IS NOT NULL) DESC,d.revision DESC NULLS LAST,
                  (c.failure_code IS NOT DISTINCT FROM 'ai_dispatch_unknown') DESC,
                  (c.state IN ('pending','running')) DESC, r.request_ref",
    )
    .bind(domain)
    .bind(core)
    .bind(request.mode)
    .bind(request.base_mode)
    .bind(basis)
    .bind(manifest)
    .bind(DEEP_METHOD)
    .fetch_all(&mut **tx)
    .await?;
    let mut supplies = Vec::new();
    for row in rows {
        let question_list: Value = row.try_get("sub_questions")?;
        let Ok(questions) = serde_json::from_value::<Vec<SubQuestion>>(question_list) else {
            continue;
        };
        if !request
            .questions
            .iter()
            .any(|question| questions.contains(question))
        {
            continue;
        }
        let attempt = Attempt::from_row(&row)?;
        let Ok(fingerprint) = deep_manifest::input_fingerprint(
            manifest,
            request.mode,
            request.base_mode,
            &questions,
            DEEP_METHOD,
            basis,
        ) else {
            continue;
        };
        if fingerprint != attempt.fingerprint {
            continue;
        }
        supplies.push(DeepSupply {
            attempt,
            questions,
            findings: row.try_get("findings")?,
            statuses: row.try_get("sub_question_status")?,
        });
    }
    Ok(supplies)
}

pub(super) async fn automatic_deep_reuse(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    core: Uuid,
    request: &DeepRequest<'_>,
    basis: &Value,
    manifest: &Value,
) -> Result<Option<Receipt>, FoundationError> {
    let questions = request.questions;
    let attempts = stored_deep(tx, domain, core, request, basis, manifest).await?;
    if let Some(found) = attempts.iter().find(|result| {
        questions
            .iter()
            .all(|question| result.status(question) == Some("answered"))
    }) {
        return Ok(Some(found.attempt.reused()));
    }
    if attempts
        .iter()
        .any(|result| result.attempt.reason.as_deref() == Some("ai_dispatch_unknown"))
    {
        return Err(FoundationError::AdmissionDenied(vec![
            "ai_prior_dispatch_unresolved".into(),
        ]));
    }
    if let Some(found) = attempts.iter().find(|result| {
        result.attempt.in_flight() && questions.iter().all(|question| result.contains(question))
    }) {
        return Ok(Some(found.attempt.reused()));
    }
    if !attempts.is_empty() {
        // A partial match has already been supplied, requested or attempted. The
        // caller must replan the remaining questions instead of resending the group.
        return Err(FoundationError::AdmissionDenied(vec![
            "automatic_deep_questions_already_attempted".into(),
        ]));
    }
    Ok(None)
}
