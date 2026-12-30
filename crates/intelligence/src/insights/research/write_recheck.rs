use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceChangeKind {
    Inspect,
    Withdraw,
    Restore,
}

pub struct SourceChange {
    pub event_key: String,
    pub actor_ref: Uuid,
    pub domain_ref: Uuid,
    pub content_public_ref: Uuid,
    pub stable_key: Option<String>,
    pub evidence_ref: Option<Uuid>,
    pub source_version: Option<String>,
    pub kind: SourceChangeKind,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SourceChangeOutcome {
    pub event_ref: Option<Uuid>,
    pub superseded: Vec<Uuid>,
    pub kept: Vec<Uuid>,
    pub pending: Vec<Uuid>,
    pub replay: bool,
    pub error: Option<&'static str>,
}

pub async fn recheck_source(db: &Database, change: &SourceChange) -> Result<SourceChangeOutcome> {
    recheck_from(db, change, None).await
}

pub(super) async fn recheck_from(
    db: &Database,
    change: &SourceChange,
    change_ref: Option<Uuid>,
) -> Result<SourceChangeOutcome> {
    let mut tx = db.pool().begin().await?;
    if change.event_key.trim().is_empty()
        || !worker::authorize(
            &mut tx,
            change.actor_ref,
            change.domain_ref,
            change.content_public_ref,
            change_ref,
            true,
        )
        .await?
    {
        return Ok(SourceChangeOutcome {
            error: Some("invalid_actor_or_event"),
            ..Default::default()
        });
    }
    let event = Event {
        key: &change.event_key,
        digest: content_hash(
            &json!([
                "recheck",
                change.actor_ref,
                change.domain_ref,
                change.content_public_ref,
                change.stable_key,
                change.evidence_ref,
                change.source_version,
                change.kind
            ])
            .to_string(),
        ),
        domain: change.domain_ref,
        profile: None,
        target: change.content_public_ref,
        actor: change.actor_ref,
        change_ref,
    };
    if let Some(result) = event.seen(&mut tx).await? {
        let event_ref = match result {
            WriteOutcome::Duplicate(_) => {
                sqlx::query_scalar(
                    "SELECT event_ref FROM insights_research_event WHERE event_key=$1",
                )
                .bind(event.key)
                .fetch_optional(&mut *tx)
                .await?
            }
            _ => None,
        };
        tx.commit().await?;
        return Ok(match result {
            WriteOutcome::Duplicate(_) => SourceChangeOutcome {
                event_ref,
                replay: true,
                ..Default::default()
            },
            _ => SourceChangeOutcome {
                error: Some("event_key_conflict"),
                ..Default::default()
            },
        });
    }

    let selected: Vec<Uuid> = sqlx::query_scalar(
        "SELECT evidence_ref FROM insights_research_source_version WHERE content_public_ref=$1
         AND source_domain_ref=$2 AND ($3::text IS NULL OR stable_key=$3)
         AND ($4::uuid IS NULL OR evidence_ref=$4)
         ORDER BY evidence_ref",
    )
    .bind(change.content_public_ref)
    .bind(change.domain_ref)
    .bind(&change.stable_key)
    .bind(change.evidence_ref)
    .fetch_all(&mut *tx)
    .await?;
    let mut unavailable = BTreeSet::new();
    for reference in &selected {
        if apply_change(&mut tx, change, &event, *reference).await? {
            unavailable.insert(*reference);
        }
    }

    let mut outcome = update_affected(&mut tx, &event, &selected, &unavailable).await?;
    outcome.event_ref = Some(
        event
            .record(
                &mut tx,
                "source_rechecked",
                None,
                None,
                "targeted_source_check",
            )
            .await?,
    );
    tx.commit().await?;
    Ok(outcome)
}

async fn apply_change(
    conn: &mut PgConnection,
    change: &SourceChange,
    parent: &Event<'_>,
    evidence: Uuid,
) -> Result<bool> {
    let withdrawals = check::withdrawals(conn, evidence).await?;
    let operation = if change.kind == SourceChangeKind::Withdraw {
        Some("source_withdrawn")
    } else {
        let spec = check::evidence_spec(conn, evidence)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        let allowed = scope::source_scope(conn, spec.source_domain_ref, spec.content_public_ref)
            .await?
            .is_some_and(|scope| {
                matches!(scope.purpose.as_deref(), Some("operating" | "expression"))
            });
        let live = allowed && source::recheck(conn, &spec).await?.is_some();
        match (change.kind, live) {
            (SourceChangeKind::Inspect, false) => Some("source_withdrawn"),
            (SourceChangeKind::Restore, true) => Some("source_restored"),
            _ => None,
        }
    };

    if operation == Some("source_withdrawn") && withdrawals.is_empty() {
        let key = content_hash(&json!([parent.key, "withdraw", evidence]).to_string());
        Event {
            key: &key,
            target: evidence,
            digest: parent.digest.clone(),
            ..*parent
        }
        .record(conn, "source_withdrawn", None, None, "source_unavailable")
        .await?;
    }
    if operation == Some("source_restored") {
        for withdrawal in withdrawals {
            let key =
                content_hash(&json!([parent.key, "restore", evidence, withdrawal]).to_string());
            Event {
                key: &key,
                target: evidence,
                digest: parent.digest.clone(),
                ..*parent
            }
            .record(
                conn,
                "source_restored",
                Some(withdrawal),
                Some(evidence),
                "source_reverified",
            )
            .await?;
        }
        return Ok(false);
    }
    Ok(operation == Some("source_withdrawn") || !withdrawals.is_empty())
}

async fn affected_objects(
    conn: &mut PgConnection,
    selected: &[Uuid],
) -> Result<Vec<(Uuid, Uuid, Uuid, String)>> {
    let touched: Vec<(Uuid, Uuid, Uuid, String)> = sqlx::query_as(
        "WITH RECURSIVE reach(revision_ref) AS (
           SELECT revision_ref FROM insights_research_dependency WHERE evidence_ref=ANY($1)
           UNION SELECT d.revision_ref FROM reach
             JOIN insights_research_dependency d ON d.upstream_revision_ref=reach.revision_ref
         )
         SELECT o.object_ref,o.domain_ref,r.revision_ref,o.kind FROM reach
         JOIN insights_research_revision r USING(revision_ref) JOIN insights_research_object o USING(object_ref)
         WHERE NOT EXISTS(SELECT FROM insights_research_revision newer
                          WHERE newer.object_ref=o.object_ref AND newer.revision>r.revision)
         ORDER BY o.object_ref FOR UPDATE OF o",
    ).bind(selected).fetch_all(&mut *conn).await?;
    Ok(touched)
}

async fn update_affected(
    conn: &mut PgConnection,
    event: &Event<'_>,
    selected: &[Uuid],
    unavailable: &BTreeSet<Uuid>,
) -> Result<SourceChangeOutcome> {
    let touched = affected_objects(conn, selected).await?;
    let mut pending = BTreeMap::new();
    let selected: BTreeSet<_> = selected.iter().copied().collect();
    for (object, domain, reference, kind) in touched {
        if let Some(revision) = head(conn, object)
            .await?
            .filter(|revision| revision.reference == reference)
        {
            let dependencies = edges(conn, reference).await?;
            pending.insert(reference, (revision, domain, kind, dependencies));
        }
    }
    let mut outcomes = SourceChangeOutcome::default();
    let mut replaced = BTreeMap::new();
    while !pending.is_empty() {
        let reference = pending
            .iter()
            .find(|(_, (_, _, _, dependencies))| {
                dependencies.iter().all(|edge| {
                    edge.upstream_revision_ref
                        .is_none_or(|upstream| !pending.contains_key(&upstream))
                })
            })
            .map(|(reference, _)| *reference)
            .ok_or_else(|| sqlx::Error::Protocol("cyclic research dependency".into()))?;
        let (old, domain, kind, dependencies) =
            pending.remove(&reference).ok_or(sqlx::Error::RowNotFound)?;
        let (profile, unavailable_in_scope) =
            scoped_availability(conn, &old, domain, &dependencies, &selected, unavailable).await?;
        let current = reduce_groups(&dependencies, &unavailable_in_scope, &replaced);
        if current == dependencies {
            outcomes.kept.push(reference);
            continue;
        }
        let live_keys = supported_fragments(&current);
        let complete = supported_fragments(&dependencies) == live_keys;
        let mut next = next_revision(&old, &kind, &live_keys, complete);
        if kind == "proposal" && old.schema == super::super::composition::PLAN_SCHEMA {
            super::super::composition::preserve_unverified_relations(
                &mut next.payload,
                &old.payload,
                &supported_fragments(&dependencies),
            );
        }
        if kind == "material"
            && old.schema == crate::insights::research::reader_assets::MATERIAL_SCHEMA
            && !live_keys.is_empty()
        {
            retain_reader_sources(&mut next.payload, &old.payload, &current);
        }
        let key = content_hash(&json!([event.key, "dependency_recheck", old.object]).to_string());
        insert_revision(
            conn,
            &next,
            Some(reference),
            &key,
            if event.change_ref.is_some() {
                "computed"
            } else {
                "reviewed"
            },
            event.actor,
            &current,
        )
        .await?;
        keep_provenance(conn, reference, next.reference, &live_keys).await?;
        sqlx::query("UPDATE insights_research_brief_item SET revision_ref=$2,updated_at=scope_001_now() WHERE revision_ref=$1")
            .bind(reference).bind(next.reference).execute(&mut *conn).await?;
        Event {
            key: &key,
            profile,
            domain,
            target: old.object,
            digest: event.digest.clone(),
            ..*event
        }
        .record(
            conn,
            "projection_rechecked",
            Some(reference),
            Some(next.reference),
            "source_dependencies_changed",
        )
        .await?;
        replaced.insert(reference, complete.then_some(next.reference));
        if complete {
            outcomes.kept.push(next.reference);
        } else {
            outcomes.pending.push(next.reference);
        }
        outcomes.superseded.push(reference);
    }
    Ok(outcomes)
}

fn retain_reader_sources(payload: &mut Value, previous: &Value, edges: &[Dependency]) {
    let mut remaining = edges
        .iter()
        .filter(|edge| check::positive(edge))
        .filter_map(|edge| edge.evidence_ref)
        .collect::<BTreeSet<_>>();
    let mut ordered: Vec<Uuid> = previous["source_refs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|reference| reference.as_str()?.parse().ok())
        .filter(|reference| remaining.remove(reference))
        .collect();
    ordered.extend(remaining);
    payload["source_refs"] = json!(ordered);
}

async fn keep_provenance(
    conn: &mut PgConnection,
    reference: Uuid,
    next: Uuid,
    live_keys: &BTreeSet<&str>,
) -> Result<()> {
    // Preserve only the origins of surviving statements. A withdrawal
    // creates a new revision but never a new model attempt.
    if !live_keys.is_empty() {
        sqlx::query(
            "INSERT INTO insights_research_provenance
             (revision_ref,fragment_key,binding_ref,result_ref,invocation_ref,relation)
             SELECT $2,fragment_key,binding_ref,result_ref,invocation_ref,relation
             FROM insights_research_provenance WHERE revision_ref=$1 AND fragment_key=ANY($3)",
        )
        .bind(reference)
        .bind(next)
        .bind(live_keys.iter().copied().collect::<Vec<_>>())
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn scoped_availability(
    conn: &mut PgConnection,
    revision: &Revision,
    domain: Uuid,
    dependencies: &[Dependency],
    selected: &BTreeSet<Uuid>,
    unavailable: &BTreeSet<Uuid>,
) -> Result<(Option<Uuid>, BTreeSet<Uuid>)> {
    let profile_and_work: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT p.profile_ref,p.subject_ref FROM insights_note_semantic_profile p WHERE p.profile_ref=coalesce(
           (SELECT i.profile_ref FROM insights_research_brief_item i WHERE i.revision_ref=$1),
           (SELECT e.profile_ref FROM insights_research_event e WHERE e.event_kind='revision_accepted'
               AND e.target_ref=$2 AND e.profile_ref IS NOT NULL ORDER BY e.received_at DESC LIMIT 1))",
    ).bind(revision.reference).bind(revision.object).fetch_optional(&mut *conn).await?;
    let mut unavailable_in_scope = unavailable.clone();
    if let Some((_, work)) = profile_and_work {
        let target = scope::source_scope(conn, domain, work).await?;
        for edge in dependencies {
            if let Some(id) = edge.evidence_ref
                && selected.contains(&id)
                && !unavailable_in_scope.contains(&id)
            {
                let still_allowed = match &target {
                    Some(target) => check::verified_edge(conn, domain, target, edge, id)
                        .await?
                        .is_some(),
                    None => false,
                };
                if !still_allowed {
                    unavailable_in_scope.insert(id);
                }
            }
        }
    }
    Ok((
        profile_and_work.map(|(profile, _)| profile),
        unavailable_in_scope,
    ))
}

fn reduce_groups(
    dependencies: &[Dependency],
    unavailable: &BTreeSet<Uuid>,
    replaced: &BTreeMap<Uuid, Option<Uuid>>,
) -> Vec<Dependency> {
    let mut invalid = BTreeSet::new();
    for edge in dependencies {
        if edge
            .evidence_ref
            .is_some_and(|evidence| unavailable.contains(&evidence))
            || edge
                .upstream_revision_ref
                .is_some_and(|upstream| replaced.get(&upstream) == Some(&None))
        {
            invalid.insert((&edge.fragment_key, &edge.group_key));
        }
    }
    let mut remaining: Vec<_> = dependencies
        .iter()
        .filter(|edge| !invalid.contains(&(&edge.fragment_key, &edge.group_key)))
        .cloned()
        .collect();
    for edge in &mut remaining {
        if let Some(upstream) = edge.upstream_revision_ref
            && let Some(Some(next)) = replaced.get(&upstream)
        {
            edge.upstream_revision_ref = Some(*next);
        }
    }
    remaining.sort();
    remaining
}

fn supported_fragments(edges: &[Dependency]) -> BTreeSet<&str> {
    edges
        .iter()
        .filter(|edge| check::positive(edge))
        .map(|edge| edge.fragment_key.as_str())
        .collect()
}

fn next_revision(old: &Revision, kind: &str, keys: &BTreeSet<&str>, complete: bool) -> Revision {
    let mut next = Revision {
        reference: Uuid::new_v4(),
        number: old.number + 1,
        ..old.clone()
    };
    if complete {
        clear_unverified_metadata(&mut next.payload);
        if kind == "block" {
            super::super::supply::remember_work_withdrawals(&old.payload, &mut next.payload);
        }
        next.reason = Some("source_withdrawn".to_owned());
        return next;
    }
    let fragments: Vec<_> = old.payload["fragments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|fragment| {
            fragment["fragment_key"]
                .as_str()
                .is_some_and(|key| keys.contains(key))
        })
        .cloned()
        .collect();
    let has_core = kind == "task" && keys.contains(check::task_key(&old.payload));
    let mut payload = if has_core {
        old.payload.clone()
    } else {
        json!({})
    };
    if let Some(slot) = old.payload.get("slot") {
        payload["slot"] = slot.clone();
    }
    if kind == "judgment" {
        payload["review_state"] = old.payload["review_state"].clone();
    }
    if kind == "material"
        && old.schema == crate::insights::research::reader_assets::MATERIAL_SCHEMA
        && !keys.is_empty()
    {
        retain_reader_material(&mut payload, &old.payload, &fragments, keys);
    }
    if kind == "proposal" {
        payload["task_ref"] = old.payload["task_ref"].clone();
        if old.schema == super::super::composition::PLAN_SCHEMA {
            super::super::composition::retain_plan_shape(&mut payload, &old.payload, keys);
        }
    }
    if kind == "proposal" && !keys.is_empty() {
        payload["fragment_keys"] = json!(
            old.payload["fragment_keys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|key| key.as_str().is_some_and(|key| keys.contains(key)))
                .collect::<Vec<_>>()
        );
        let title_key = old.payload["title_fragment_key"].as_str().or_else(|| {
            old.payload["fragments"]
                .as_array()?
                .iter()
                .find(|fragment| fragment["text"] == old.payload["title"])?["fragment_key"]
                .as_str()
        });
        if let Some(key) = title_key.filter(|key| keys.contains(key)) {
            payload["title_fragment_key"] = json!(key);
        }
    }
    // A withdrawn source cannot survive in derived text, counts, gaps or an old cited ID.
    payload["fragments"] = json!(fragments);
    clear_unverified_metadata(&mut payload);
    if kind == "block" {
        super::super::supply::remember_work_withdrawals(&old.payload, &mut payload);
    }
    next.state = if keys.is_empty() { "stale" } else { "partial" }.to_owned();
    next.reason = Some("source_withdrawn".to_owned());
    next.payload = payload;
    next
}

fn retain_reader_material(
    payload: &mut Value,
    previous: &Value,
    fragments: &[Value],
    keys: &BTreeSet<&str>,
) {
    let segments: Vec<_> = previous["segments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|segment| {
            segment["fragment_key"]
                .as_str()
                .is_some_and(|key| keys.contains(key))
        })
        .enumerate()
        .map(|(index, segment)| {
            let mut segment = segment.clone();
            segment["sequence"] = json!(index + 1);
            segment
        })
        .collect();
    let event = previous["event_fragment_key"]
        .as_str()
        .filter(|key| keys.contains(key));
    let statement = fragments
        .iter()
        .find(|fragment| fragment["fragment_key"] == "statement")
        .or_else(|| {
            event.and_then(|key| {
                fragments
                    .iter()
                    .find(|fragment| fragment["fragment_key"] == key)
            })
        })
        .or_else(|| fragments.first());
    payload["material_kind"] = if segments.is_empty() {
        json!("quote")
    } else {
        previous["material_kind"].clone()
    };
    payload["statement"] = statement
        .map(|fragment| fragment["text"].clone())
        .unwrap_or_default();
    payload["relation_state"] = if event.is_some() {
        payload["speaker_key"] = previous["speaker_key"].clone();
        payload["event_key"] = previous["event_key"].clone();
        payload["event_fragment_key"] = previous["event_fragment_key"].clone();
        previous["relation_state"].clone()
    } else {
        json!("separate")
    };
    payload["target_key"] = previous["target_key"].clone();
    payload["segments"] = json!(segments);
}

fn clear_unverified_metadata(payload: &mut Value) {
    let fields = payload.as_object_mut().expect("object");
    for field in ["evidence_refs", "coverage", "task_coverage", "gaps"] {
        fields.remove(field);
    }
    fields.insert("gap_codes".into(), json!(["source_withdrawn"]));
}
