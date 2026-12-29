//! Read the original research producers and their published results at current material identity.
use super::{FoundationError, METHOD, Packet, deep, deep_manifest, source};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(crate) use super::deep_v2::{answers_question, reusable_expression_text};
pub(crate) use deep_manifest::{SubQuestion, default_sub_questions};

pub(crate) const CORE_METHOD: &str = METHOD;
pub(crate) const DEEP_METHOD: &str = "content-understanding.l2.model.v2";

#[derive(Clone)]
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
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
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
    let rows = sqlx::query(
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
                  r.created_at DESC,r.request_ref DESC",
    )
    .bind(work)
    .bind(identity)
    .bind(CORE_METHOD)
    .bind(domain)
    .fetch_all(&mut **tx)
    .await?;
    for row in &rows {
        if !row.try_get::<bool, _>("published")? {
            continue;
        }
        let attempt = Attempt::from_row(row)?;
        if let Some((card, basis)) =
            deep::current_card_basis_in(tx, work, attempt.request, identity).await?
            && card["core"]["knowledgeUnits"].is_array()
            && card["evidence"].is_array()
        {
            return Ok(CoreLookup::Published(CoreSupply {
                attempt,
                card,
                basis,
            }));
        }
    }
    if let Some(row) = rows
        .iter()
        .find(|row| {
            row.get::<Option<String>, _>("reason").as_deref() == Some("ai_dispatch_unknown")
                || matches!(row.get::<&str, _>("state"), "pending" | "running")
        })
        .or_else(|| rows.first())
    {
        let mut attempt = Attempt::from_row(row)?;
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

async fn proven_saved_core_rows(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    packet: &Packet,
    exact_request: Option<Uuid>,
) -> sqlx::Result<Vec<PgRow>> {
    sqlx::query(
        "SELECT r.request_ref,r.command_ref,r.batch_ref,r.item_ref,c.state,c.invocation_ref,
                r.input_hash AS input_fingerprint,coalesce(c.failure_code,c.wait_reason) AS reason,
                r.input_manifest,r.material_snapshot_identity
         FROM linggan_content_understanding_request r
         JOIN linggan_content_understanding_saved_core s USING(request_ref)
         JOIN linggan_ai_research_item_outcome c USING(item_ref)
         JOIN linggan_content_understanding_result result ON result.request_ref=r.request_ref
              AND result.invocation_ref=c.invocation_ref AND result.work_ref=r.work_ref
              AND result.material_snapshot_identity=r.material_snapshot_identity
              AND result.method_version=r.method_version AND result.result IS NOT NULL
         JOIN linggan_model_invocation i ON i.invocation_ref=c.invocation_ref AND i.batch_ref=r.batch_ref
         JOIN linggan_model_egress_event e ON e.event_ref=i.egress_event_ref AND e.task_key=i.task_key
         WHERE r.work_ref=$1 AND r.domain_ref=$2 AND r.method_version=$3
           AND (($5::uuid IS NULL AND r.material_snapshot_identity<>$4)
             OR (r.request_ref=$5 AND r.material_snapshot_identity=$4))
           AND NOT s.offline_recovery AND c.state='succeeded'
           AND i.task_key='content_understanding' AND i.state='succeeded' AND i.dispatch_state='started'
           AND e.allowed AND e.material_class='note_material'
           AND NOT EXISTS(
             SELECT FROM linggan_content_understanding_request prior
             JOIN linggan_ai_research_item_outcome o USING(item_ref)
             LEFT JOIN linggan_model_invocation p ON p.invocation_ref=o.invocation_ref
             WHERE prior.work_ref=r.work_ref AND (o.state IN ('pending','running')
                 OR o.failure_code='ai_dispatch_unknown' OR p.dispatch_state='unknown')
           )
         ORDER BY s.created_at DESC,r.request_ref DESC",
    )
    .bind(packet.snapshot.work_ref)
    .bind(domain)
    .bind(CORE_METHOD)
    .bind(&packet.snapshot.material_snapshot_identity)
    .bind(exact_request)
    .fetch_all(&mut **tx)
    .await
}

pub(crate) async fn proven_exact_core(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    packet: &Packet,
    core: &CoreSupply,
) -> sqlx::Result<bool> {
    if core.basis["kind"] != "base" || core.result() != core.attempt.request {
        return Ok(false);
    }
    let rows = proven_saved_core_rows(tx, domain, packet, Some(core.attempt.request)).await?;
    let Some(row) = rows.first() else {
        return Ok(false);
    };
    Ok(core.attempt.invocation.is_some()
        && core.attempt.invocation == row.try_get::<Option<Uuid>, _>("invocation_ref")?)
}

/// Find earlier published cards whose complete frozen material still appears in
/// the current packet. A component must independently check each cited passage.
pub(crate) async fn compatible_saved_cores(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    packet: &Packet,
) -> Result<Vec<CoreSupply>, FoundationError> {
    let work = packet.snapshot.work_ref;
    let rows = proven_saved_core_rows(tx, domain, packet, None).await?;
    let mut compatible = Vec::new();
    for row in rows {
        let Ok(saved) = serde_json::from_value::<Packet>(row.try_get("input_manifest")?) else {
            continue;
        };
        let identity: &str = row.try_get("material_snapshot_identity")?;
        if saved.snapshot.material_snapshot_identity != identity
            || !source::saved_sources_available(&saved, packet)
        {
            continue;
        }
        let attempt = Attempt::from_row(&row)?;
        if let Some((card, basis)) =
            deep::current_card_basis_in(tx, work, attempt.request, identity).await?
            && basis["kind"] == "base"
            && card["core"]["knowledgeUnits"].is_array()
            && card["evidence"].is_array()
        {
            compatible.push(CoreSupply {
                attempt,
                card,
                basis,
            });
        }
    }
    Ok(compatible)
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

/// Compatibility reads never admit a new attempt. Match question wording in the
/// same mode family and validate the original frozen input; the consumer then
/// checks each selected finding and its evidence against the live work.
pub(crate) struct HistoricalDeep {
    pub supply: DeepSupply,
    pub manifest: Value,
    pub core_result: Uuid,
    #[cfg(test)]
    pub exact_basis: bool,
    compatible_units: BTreeSet<String>,
}

impl HistoricalDeep {
    pub(crate) fn admits_basis_units(&self, finding: &Value) -> bool {
        finding.get("basisUnitIds").is_none_or(|ids| {
            ids.as_array().is_some_and(|ids| {
                ids.iter().all(|id| {
                    id.as_str()
                        .is_some_and(|id| self.compatible_units.contains(id))
                })
            })
        })
    }
}

fn core_units(old: &Value, current: Option<&CoreSupply>) -> BTreeSet<String> {
    let Some(current) = current else {
        return BTreeSet::new();
    };
    let index = |card: &Value, path: &str| {
        card.pointer(path)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|value| Some((value["id"].as_str()?.to_owned(), value.clone())))
            .collect::<BTreeMap<_, _>>()
    };
    let current_units = index(&current.card, "/core/knowledgeUnits");
    let current_evidence = index(&current.card, "/evidence");
    let old_evidence = index(old, "/evidence");
    index(old, "/core/knowledgeUnits")
        .into_iter()
        .filter_map(|(id, unit)| {
            let refs = unit["evidenceRefs"].as_array()?;
            (!refs.is_empty()
                && current_units.get(&id) == Some(&unit)
                && refs.iter().all(|reference| {
                    reference.as_str().is_some_and(|reference| {
                        old_evidence.contains_key(reference)
                            && old_evidence.get(reference) == current_evidence.get(reference)
                    })
                }))
            .then_some(id)
        })
        .collect()
}

async fn historical_deep_rows(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: Uuid,
    mode: &str,
    expression: bool,
) -> sqlx::Result<Vec<PgRow>> {
    sqlx::query(
        "SELECT r.request_ref,r.request_ref AS command_ref,r.batch_ref,r.item_ref,
                r.core_ref,r.core_basis,r.research_mode,r.base_mode,r.input_manifest,
                r.input_fingerprint,r.sub_questions,c.state,c.invocation_ref,
                coalesce(c.failure_code,c.wait_reason) AS reason,d.findings,d.sub_question_status,
                CASE r.core_basis->>'kind'
                    WHEN 'base' THEN saved.result->'card'
                    WHEN 'revision' THEN review.result->'card'
                END AS basis_card
         FROM linggan_content_understanding_deep_request r
         JOIN linggan_content_understanding_request base ON base.request_ref=r.core_ref
         JOIN linggan_content_understanding_saved_core saved
           ON saved.request_ref=base.request_ref AND saved.work_ref=base.work_ref
           AND saved.method_version=$6
         LEFT JOIN linggan_content_understanding_core_revision review
           ON review.base_request_ref=base.request_ref
           AND review.revision_ref::text=r.core_basis->>'revisionRef'
         JOIN linggan_content_understanding_deep d ON d.analysis_ref=r.request_ref
              AND d.core_ref=r.core_ref AND d.domain_ref=r.domain_ref
              AND d.research_mode=r.research_mode AND d.method_version=$5
         JOIN linggan_ai_research_item_outcome c ON c.item_ref=r.item_ref
             AND c.invocation_ref=d.invocation_ref
         WHERE base.work_ref=$1 AND coalesce(r.base_mode,r.research_mode)=$3
           AND (r.domain_ref=$2 OR ($4 AND EXISTS (
               SELECT FROM insights_external_scope u
               CROSS JOIN LATERAL (
                 SELECT read_enabled,purpose FROM insights_research_policy_revision p
                 WHERE p.domain_ref=u.domain_ref ORDER BY revision DESC LIMIT 1
               ) p
               WHERE u.domain_ref=r.domain_ref AND u.content_public_ref=base.work_ref
                 AND p.read_enabled AND p.purpose IN ('operating','expression'))))
         ORDER BY (r.domain_ref=$2) DESC,d.revision DESC",
    )
    .bind(work)
    .bind(domain)
    .bind(mode)
    .bind(expression)
    .bind(DEEP_METHOD)
    .bind(CORE_METHOD)
    .fetch_all(&mut **tx)
    .await
}

pub(crate) async fn historical_deep(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: Uuid,
    core: Option<&CoreSupply>,
    request: &DeepRequest<'_>,
    expression: bool,
) -> Result<(Vec<HistoricalDeep>, Option<&'static str>), FoundationError> {
    let rows = historical_deep_rows(
        tx,
        domain,
        work,
        request.base_mode.unwrap_or(request.mode),
        expression,
    )
    .await?;

    let mut supplies = Vec::new();
    let mut incompatible = None;
    for row in rows {
        let mode: &str = row.try_get("research_mode")?;
        let base_mode: Option<&str> = row.try_get("base_mode")?;
        let basis: Value = row.try_get("core_basis")?;
        let manifest: Value = row.try_get("input_manifest")?;
        let core_request: Uuid = row.try_get("core_ref")?;
        let question_list: Value = row.try_get("sub_questions")?;
        let Ok(questions) = serde_json::from_value::<Vec<SubQuestion>>(question_list) else {
            incompatible = Some("incompatible_deep_question");
            continue;
        };
        if !request
            .questions
            .iter()
            .any(|current| questions.iter().any(|old| old.same_meaning(current)))
        {
            incompatible = Some("incompatible_deep_question");
            continue;
        }
        let attempt = Attempt::from_row(&row)?;
        let Ok(fingerprint) = deep_manifest::input_fingerprint(
            &manifest,
            mode,
            base_mode,
            &questions,
            DEEP_METHOD,
            &basis,
        ) else {
            incompatible = Some("incompatible_deep_basis");
            continue;
        };
        if fingerprint != attempt.fingerprint {
            incompatible = Some("incompatible_deep_basis");
            continue;
        }
        let core_result = match basis["kind"].as_str() {
            Some("base") => core_request,
            Some("revision") => {
                let Some(revision) = basis["revisionRef"].as_str().and_then(|v| v.parse().ok())
                else {
                    continue;
                };
                revision
            }
            _ => continue,
        };
        let Some(basis_card) = row.try_get::<Option<Value>, _>("basis_card")? else {
            incompatible = Some("incompatible_deep_basis");
            continue;
        };
        supplies.push(HistoricalDeep {
            supply: DeepSupply {
                attempt,
                questions,
                findings: row.try_get("findings")?,
                statuses: row.try_get("sub_question_status")?,
            },
            manifest,
            core_result,
            compatible_units: core_units(&basis_card, core),
            #[cfg(test)]
            exact_basis: core
                .is_some_and(|core| core.attempt.request == core_request && core.basis == basis),
        });
    }
    Ok((supplies, incompatible))
}
