use super::{
    Need, Packet, Resolution, publish, recipe, resolve_candidates, scope::SourceScope,
    shared_supply, storage_error,
};
use crate::insights::research::source::{self, SourceSpec};
use crate::insights::research::work_lane;
use crate::research_text::content_hash;
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(in crate::insights::research) async fn preview_work(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    profile: Uuid,
    work: Uuid,
    scope: &SourceScope,
) -> sqlx::Result<Value> {
    let packet = shared_supply::packet(tx, domain, work)
        .await
        .map_err(storage_error)?;
    let core = match &packet {
        Some(packet) => Some(
            shared_supply::core(tx, domain, packet)
                .await
                .map_err(storage_error)?,
        ),
        None => None,
    };
    let core_view = core.as_ref().map(|core| match core {
        shared_supply::CoreLookup::Published(core) => json!({
            "disposition":"existing", "request_ref":core.attempt.request,
            "result_ref":core.result(), "invocation_ref":core.attempt.invocation
        }),
        shared_supply::CoreLookup::Attempted(attempt) => json!({
            "disposition":if attempt.in_flight() || attempt.reason.as_deref()==Some("ai_dispatch_unknown") {
                "in_flight"
            } else {
                "attempted"
            },
            "request_ref":attempt.request, "invocation_ref":attempt.invocation,
            "state":attempt.state, "reason":attempt.reason
        }),
        shared_supply::CoreLookup::Missing { snapshot_changed } => json!({
            "disposition":"missing","snapshot_changed":snapshot_changed
        }),
    });
    let task_source = work_lane::preview_input(tx, domain, work).await?;
    let compatible_old = match (&packet, &core) {
        (
            Some(packet),
            Some(shared_supply::CoreLookup::Missing {
                snapshot_changed: true,
            }),
        ) => shared_supply::compatible_saved_cores(tx, domain, packet)
            .await
            .map_err(storage_error)?,
        _ => Vec::new(),
    };
    let mut components = Vec::new();
    for slot in ["conclusion", "construction", "expression"] {
        let need = Need {
            domain,
            profile,
            work,
            slot,
            reference: current_need(tx, domain, profile, work, slot)
                .await?
                .unwrap_or_default(),
            change: Uuid::nil(),
        };
        components.push(
            preview_component(
                tx,
                &need,
                scope,
                packet.as_ref().zip(core.as_ref()),
                &compatible_old,
            )
            .await?,
        );
    }
    Ok(json!({
        "work_ref":work, "profile_ref":profile, "core":core_view,
        "material_snapshot_identity":packet.as_ref().map(|p| &p.snapshot.material_snapshot_identity),
        "readiness":packet.as_ref().map(|p| &p.coverage["materialReadiness"]),
        "components":components, "task_source":task_source,
        "compatible_historical_requests":compatible_old.iter().map(|old| old.attempt.request).collect::<Vec<_>>(),
    }))
}

async fn preview_component(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need<'_>,
    scope: &SourceScope,
    supply: Option<(&Packet, &shared_supply::CoreLookup)>,
    compatible_old: &[shared_supply::CoreSupply],
) -> sqlx::Result<Value> {
    let slot = need.slot;
    let previous = publish::current(tx, need, scope).await?;
    let mut row = json!({
        "slot":slot, "prior_revision_ref":previous.revision(),
        "prior_admitted_fragments":previous.admitted_fragments(),
        "prior_satisfies":previous.satisfies(slot),
    });
    if let Some((packet, core)) = supply {
        let (plan, resolution) =
            resolve_candidates(tx, need, packet, &previous, slot == "expression", core).await?;
        let mut candidates = Vec::new();
        for (index, candidate) in resolution.candidates.iter().enumerate() {
            let binding = resolution
                .bindings
                .iter()
                .find(|item| item.fragments.contains(&index));
            if !previous.can_attach(candidate, binding.is_some()) {
                continue;
            }
            candidates.push(json!({
                "fragment_key":candidate.key, "claim_kind":candidate.claim_kind,
                "producer":binding.map_or("local", |link| link.producer),
                "request_ref":binding.map(|link| link.attempt.request),
                "result_ref":binding.and_then(|link| link.result),
                "invocation_ref":binding.and_then(|link| link.attempt.invocation),
                "verified":verify_sources(tx, &candidate.sources).await?,
                "source_count":candidate.sources.len(),
            }));
        }
        row["candidates"] = json!(candidates);
        row["gaps"] = plan.detail();
        let suppliers = match core {
            shared_supply::CoreLookup::Published(core) => ReuseSupply::Exact(core),
            _ => ReuseSupply::Compatible(compatible_old),
        };
        if let Some(proof) = select_historical(tx, need, &previous, packet, suppliers).await? {
            row["historical_reuse"] = proof.summary;
        }
    } else {
        row["candidates"] = json!([]);
        row["gaps"] = json!({"text_gap":"current_packet_unavailable"});
    }
    Ok(row)
}

pub(in crate::insights::research) async fn current_need(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    profile: Uuid,
    work: Uuid,
    slot: &str,
) -> sqlx::Result<Option<Uuid>> {
    if !matches!(slot, "conclusion" | "construction") {
        return Ok(None);
    }
    sqlx::query_scalar(
        "SELECT n.need_ref FROM insights_research_need n
         JOIN insights_research_active_scope a USING(domain_ref,policy_revision)
         WHERE n.domain_ref=$1 AND n.profile_ref=$2 AND n.work_ref=$3 AND n.lane='A'
           AND n.question_key=$4 AND n.state IN ('waiting','partial','failed')
           AND n.reason IS DISTINCT FROM 'ai_prior_dispatch_unresolved'
           AND EXISTS(SELECT FROM insights_research_demand d WHERE d.need_ref=n.need_ref
                       AND d.source_kind='auto' AND d.source_ref=n.profile_ref
                       AND d.component_key=n.question_key AND d.state='active')",
    )
    .bind(domain)
    .bind(profile)
    .bind(work)
    .bind(slot)
    .fetch_optional(&mut **tx)
    .await
}

struct HistoricalProof {
    plan: recipe::Plan,
    resolution: Resolution,
    version: String,
    result: Uuid,
    invocation: Uuid,
    summary: Value,
}

enum ReuseSupply<'a> {
    Compatible(&'a [shared_supply::CoreSupply]),
    Exact(&'a shared_supply::CoreSupply),
}

async fn select_historical(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need<'_>,
    previous: &publish::Previous,
    packet: &Packet,
    suppliers: ReuseSupply<'_>,
) -> sqlx::Result<Option<HistoricalProof>> {
    if need.reference.is_nil() || previous.satisfies(need.slot) {
        return Ok(None);
    }
    let plan = recipe::Plan::new(need.slot, packet, previous, false);
    if !plan.needs_core() {
        return Ok(None);
    }
    let (compatible, exact, stored_keys) = match suppliers {
        ReuseSupply::Compatible(old) => (old, false, BTreeSet::new()),
        ReuseSupply::Exact(current) => {
            let Some(stored_keys) =
                exact_reuse_existing_keys(tx, need, previous, packet, current).await?
            else {
                return Ok(None);
            };
            (std::slice::from_ref(current), true, stored_keys)
        }
    };
    for old in compatible {
        let Some(invocation) = old.attempt.invocation else {
            continue;
        };
        let result = old.result();
        let output = recipe::from_core(tx, need, packet, old).await?;
        let mut admitted = Vec::new();
        let mut fragments = Vec::new();
        for candidate in output {
            if !stored_keys.contains(&candidate.key)
                && previous.can_attach(&candidate, true)
                && verify_sources(tx, &candidate.sources).await?
            {
                fragments.push(json!({
                    "key":candidate.key, "sources":candidate.sources.iter().map(|s|
                        json!([s.kind,s.source_ref,s.source_version,s.raw_digest,s.locator])
                    ).collect::<Vec<_>>()
                }));
                admitted.push(candidate);
            }
        }
        if admitted.is_empty() {
            continue;
        }
        let mut plan = plan;
        plan.core_covers(&admitted);
        plan.origin("reuse_core");
        let version = content_hash(
            &json!([
                if exact {
                    "history-work-exact-core.v1"
                } else {
                    "history-work-reuse.v1"
                },
                need.domain,
                need.profile,
                need.work,
                need.reference,
                need.slot,
                previous.revision(),
                packet.snapshot.material_snapshot_identity,
                old.attempt.request,
                invocation,
                &fragments
            ])
            .to_string(),
        );
        let summary = json!({
            "version":version, "need_ref":need.reference, "request_ref":old.attempt.request,
            "result_ref":result, "invocation_ref":invocation,
            "fragments":admitted.iter().map(|c| json!({
                "fragment_key":c.key, "source_count":c.sources.len()
            })).collect::<Vec<_>>(),
        });
        let mut resolution = Resolution::default();
        resolution.add("core", &old.attempt, result, admitted);
        return Ok(Some(HistoricalProof {
            plan,
            resolution,
            version,
            result,
            invocation,
            summary,
        }));
    }
    Ok(None)
}

async fn exact_reuse_existing_keys(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need<'_>,
    previous: &publish::Previous,
    packet: &Packet,
    core: &shared_supply::CoreSupply,
) -> sqlx::Result<Option<BTreeSet<String>>> {
    if !shared_supply::proven_exact_core(tx, need.domain, packet, core).await?
        || work_lane::preview_input(tx, need.domain, need.work).await? != "current_source_ready"
    {
        return Ok(None);
    }
    let Some(revision) = previous.revision() else {
        return Ok(Some(BTreeSet::new()));
    };
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT fragment->>'fragment_key' FROM insights_research_revision r
         CROSS JOIN LATERAL jsonb_array_elements(r.payload->'fragments') fragment
         WHERE r.revision_ref=$1",
    )
    .bind(revision)
    .fetch_all(&mut **tx)
    .await?;
    let keys: BTreeSet<_> = keys.into_iter().collect();
    // Republishing must keep every stored key alongside the newly proven keys.
    Ok((keys.len() == previous.admitted_fragments()).then_some(keys))
}

pub(in crate::insights::research) async fn apply_historical(
    db: &Database,
    mut tx: Transaction<'_, Postgres>,
    need: &Need<'_>,
    scope: &SourceScope,
    version: &str,
) -> sqlx::Result<bool> {
    let previous = publish::current(&mut tx, need, scope).await?;
    let Some(packet) = shared_supply::packet(&mut tx, need.domain, need.work)
        .await
        .map_err(storage_error)?
    else {
        return Ok(false);
    };
    let core = shared_supply::core(&mut tx, need.domain, &packet)
        .await
        .map_err(storage_error)?;
    let compatible;
    let supply = match &core {
        shared_supply::CoreLookup::Published(core) => ReuseSupply::Exact(core),
        shared_supply::CoreLookup::Missing {
            snapshot_changed: true,
        } => {
            compatible = shared_supply::compatible_saved_cores(&mut tx, need.domain, &packet)
                .await
                .map_err(storage_error)?;
            ReuseSupply::Compatible(&compatible)
        }
        _ => return Ok(false),
    };
    let Some(proof) = select_historical(&mut tx, need, &previous, &packet, supply).await? else {
        return Ok(false);
    };
    if proof.version != version {
        return Ok(false);
    }
    let candidates = proof.resolution.record(&mut tx, need).await?;
    sqlx::query("UPDATE insights_research_need SET last_change=$2 WHERE need_ref=$1")
        .bind(need.reference)
        .bind(need.change)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let published = publish::apply(db, need, previous, &proof.plan, candidates).await?;
    let mut conn = db.pool().acquire().await?;
    let published_here: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_event e
         JOIN insights_research_brief_item i ON i.revision_ref=e.after_ref AND i.profile_ref=e.profile_ref
         JOIN insights_research_provenance p ON p.revision_ref=i.revision_ref
         JOIN insights_research_binding b USING(binding_ref)
         WHERE e.change_ref=$1 AND e.event_kind='revision_accepted' AND i.profile_ref=$2 AND i.slot=$3
           AND b.need_ref=$4 AND b.supplier_request_ref=$5 AND b.accepted_result_ref=$5
           AND p.result_ref=$5 AND p.invocation_ref=$6)",
    )
    .bind(need.change)
    .bind(need.profile)
    .bind(need.slot)
    .bind(need.reference)
    .bind(proof.result)
    .bind(proof.invocation)
    .fetch_one(&mut *conn)
    .await?;
    if published == publish::Publication::Unverified || !published_here {
        return Ok(false);
    }
    let (state, reason) = proof.plan.status(published);
    super::status(&mut conn, need, state, reason, proof.plan.detail()).await?;
    Ok(true)
}

async fn verify_sources(
    tx: &mut Transaction<'_, Postgres>,
    sources: &[SourceSpec],
) -> sqlx::Result<bool> {
    for source in sources {
        if !current_source(tx, source).await? {
            return Ok(false);
        }
    }
    Ok(!sources.is_empty())
}

async fn current_source(
    tx: &mut Transaction<'_, Postgres>,
    spec: &SourceSpec,
) -> sqlx::Result<bool> {
    if source::recheck(tx, spec).await?.is_none() {
        return Ok(false);
    }
    let withdrawn: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_source_version s
          JOIN insights_research_event w ON w.target_ref=s.evidence_ref AND w.event_kind='source_withdrawn'
          WHERE s.source_domain_ref=$1 AND s.content_public_ref=$2 AND s.kind=$3 AND s.stable_key=$4
            AND s.source_version=$5 AND s.locator_digest=$6
            AND NOT EXISTS(SELECT FROM insights_research_event r
                       WHERE r.event_kind='source_restored' AND r.before_ref=w.event_ref))",
    )
    .bind(spec.source_domain_ref)
    .bind(spec.content_public_ref)
    .bind(&spec.kind)
    .bind(&spec.stable_key)
    .bind(&spec.source_version)
    .bind(content_hash(&spec.locator.to_string()))
    .fetch_one(&mut **tx)
    .await?;
    Ok(!withdrawn)
}
