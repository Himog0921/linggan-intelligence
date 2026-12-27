//! Introduces two member-scoped reads, leaving existing evaluation and registration paths intact.
pub(crate) use super::preview_sources::verified_preview_sources;
use super::{
    read_graph::{self, Evidence, Graph},
    read_progress,
    read_projection::{self, Projection},
    scope::{self, SourceScope},
    source::{self, SourceSpec},
};
use crate::{insights::discovery::Viewer, research_text::content_hash};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("invalid research input")]
    Invalid,
    #[error("research is not visible")]
    NotVisible,
    #[error("research is forbidden")]
    Forbidden,
    #[error("research version changed")]
    VersionChanged,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

pub(super) struct ResearchProfile {
    profile: Uuid,
    pub(super) domain: Uuid,
    evaluation: Uuid,
    scope: SourceScope,
    allowed_domains: Vec<Uuid>,
}

impl ResearchProfile {
    pub(super) fn enabled(&self) -> bool {
        self.scope.read_enabled
            && matches!(
                self.scope.purpose.as_deref(),
                Some("operating" | "expression")
            )
    }

    pub(super) fn for_expression(&self) -> bool {
        self.scope.purpose.as_deref() != Some("operating") || self.scope.role != "primary"
    }
}

pub(super) async fn profile(
    conn: &mut PgConnection,
    member: Uuid,
    members: Option<&[Uuid]>,
    domains: &[Uuid],
    requested: Uuid,
) -> Result<ResearchProfile, ReadError> {
    // Run the same exact-profile scope used by discovery lookup. Keys from the
    // returned row provide the service's scope, never caller-submitted fields.
    let row = sqlx::query(concat!(
        include_str!("../scope.sql"),
        " SELECT profile_ref,domain_ref,evaluation_ref,subject_ref,source_kind FROM filtered"
    ))
    .bind(member)
    .bind(members)
    .bind(domains)
    .bind(json!({}))
    .bind(
        sqlx::query_scalar::<_, String>("SELECT scope_001_now()::text")
            .fetch_one(&mut *conn)
            .await?,
    )
    .bind(requested)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(ReadError::NotVisible)?;
    if row.try_get::<&str, _>("source_kind")? != "external_material" {
        return Err(ReadError::NotVisible);
    }
    let domain = row.try_get("domain_ref")?;
    let allowed_domains = scope::authorized_domains(conn, member, domains).await?;
    if !allowed_domains.contains(&domain) {
        return Err(ReadError::Forbidden);
    }
    let Some(scope) = scope::source_scope(conn, domain, row.try_get("subject_ref")?).await? else {
        return Err(ReadError::NotVisible);
    };
    Ok(ResearchProfile {
        profile: requested,
        domain,
        evaluation: row.try_get("evaluation_ref")?,
        scope,
        allowed_domains,
    })
}

/// Returns only the current evidence-backed research accepted for the exact profile.
pub async fn brief(
    viewer: &Viewer,
    requested: Uuid,
    evaluation: Option<Uuid>,
) -> Result<Value, ReadError> {
    let mut tx = begin(viewer).await?;
    let profile = profile(
        &mut tx,
        viewer.member,
        viewer.members.as_deref(),
        &viewer.domains,
        requested,
    )
    .await?;
    if evaluation.is_some_and(|wanted| wanted != profile.evaluation) {
        return Err(ReadError::VersionChanged);
    }
    let nomination = sqlx::query_scalar(
        "SELECT request_ref FROM insights_research_request
         WHERE profile_ref=$1 AND member_ref=$2 AND status='pending'",
    )
    .bind(requested)
    .bind(viewer.member)
    .fetch_optional(&mut *tx)
    .await?;
    let result = if profile.enabled() {
        let (projection, evidence) = project(&mut tx, &profile).await?;
        let mut result = response(&profile, Some(&projection), &evidence, nomination);
        if let Some(progress) = read_progress::read(
            &mut tx,
            profile.profile,
            profile.domain,
            viewer.member,
            profile.for_expression(),
            &projection,
        )
        .await?
        {
            result["progress"] = progress;
        }
        result
    } else {
        response(&profile, None, &BTreeMap::new(), nomination)
    };
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn writing_hint(
    conn: &mut PgConnection,
    viewer: &Viewer,
    profile_ref: Uuid,
    evaluation: Uuid,
    reference_only: bool,
) -> Result<Option<String>, ReadError> {
    let profile = profile(
        conn,
        viewer.member,
        viewer.members.as_deref(),
        &viewer.domains,
        profile_ref,
    )
    .await?;
    if profile.evaluation != evaluation || !profile.enabled() {
        return Ok(None);
    }
    let (projection, _) = project(conn, &profile).await?;
    Ok(preferred_writing_hint(&projection.blocks, reference_only).map(str::to_owned))
}

fn preferred_writing_hint(blocks: &[Value], reference_only: bool) -> Option<&str> {
    let preferred_slots: &[&str] = if reference_only {
        &["expression"]
    } else {
        &["construction", "expression"]
    };
    preferred_slots
        .iter()
        .filter_map(|slot| blocks.iter().find(|block| &block["slot"] == slot))
        .filter_map(|block| block["fragments"].as_array())
        .flatten()
        .filter(|part| part["claim_kind"] == "editorial_suggestion")
        .filter_map(|part| Some((part, part["text"].as_str()?)))
        .min_by_key(|(part, _)| part["fragment_key"] != "transfer")
        .map(|(_, text)| text)
}

/// Authorizes the current proof before comparing its version.
pub async fn evidence(
    viewer: &Viewer,
    requested: Uuid,
    evidence_ref: Uuid,
    revision: &str,
) -> Result<Value, ReadError> {
    let mut tx = begin(viewer).await?;
    let profile = profile(
        &mut tx,
        viewer.member,
        viewer.members.as_deref(),
        &viewer.domains,
        requested,
    )
    .await
    .map_err(|error| match error {
        ReadError::Forbidden => ReadError::NotVisible,
        other => other,
    })?;
    if !profile.enabled() {
        return Err(ReadError::NotVisible);
    }
    let (projection, sources) = project(&mut tx, &profile).await?;
    let contribution = projection
        .contributions
        .get(&evidence_ref)
        .ok_or(ReadError::NotVisible)?;
    let source = sources.get(&evidence_ref).ok_or(ReadError::NotVisible)?;
    let current = version(&profile, &projection, &sources).ok_or(ReadError::NotVisible)?;
    if current != revision {
        return Err(ReadError::VersionChanged);
    }
    let mut response = source.details.clone();
    response["profile_ref"] = json!(requested);
    response["brief_revision"] = json!(current);
    response["evidence_ref"] = json!(evidence_ref);
    response["source_profile_ref"] = json!(source.profile);
    response["text_location"] = json!(source.source.text);
    response["image_location"] = json!(source.source.image);
    response["context"] = json!(source.source.context);
    response["contribution"] = json!(contribution);
    tx.commit().await?;
    Ok(response)
}

/// Fulfillment must use the same view the member could currently read.
pub(super) async fn member_blocks(
    conn: &mut PgConnection,
    requested: Uuid,
    member: Uuid,
) -> sqlx::Result<Vec<Value>> {
    let domains: Vec<Uuid> =
        sqlx::query_scalar("SELECT domain_ref FROM observation_domain WHERE status='active'")
            .fetch_all(&mut *conn)
            .await?;
    let profile = match profile(conn, member, None, &domains, requested).await {
        Ok(profile) if profile.enabled() => profile,
        Err(ReadError::Database(error)) => return Err(error),
        _ => return Ok(Vec::new()),
    };
    Ok(project(conn, &profile).await?.0.blocks)
}

pub(super) fn available_revision(block: &Value) -> Option<Uuid> {
    if !matches!(block["state"].as_str(), Some("ready" | "partial"))
        || block["reason_code"] == "dependency_unverified"
        || block["fragments"].as_array().is_none_or(Vec::is_empty)
    {
        return None;
    }
    block["revision_ref"].as_str()?.parse().ok()
}

/// A visible, legally retained fragment is not necessarily the requested
/// research. Use the same attributed question set for preview and completion.
pub(super) async fn complete_revision(
    conn: &mut PgConnection,
    block: &Value,
    slot: &str,
) -> sqlx::Result<Option<Uuid>> {
    let Some(id) = available_revision(block) else {
        return Ok(None);
    };
    // Local, proven expression methods and historical accepted suggestions
    // are reusable even when no model invocation was necessary.
    if slot == "expression"
        && block["fragments"].as_array().is_some_and(|items| {
            items.iter().any(|part| {
                part["claim_kind"] == "editorial_suggestion"
                    && part["evidence_refs"]
                        .as_array()
                        .is_some_and(|refs| !refs.is_empty())
            })
        })
    {
        return Ok(Some(id));
    }
    let keys: Vec<&str> = block["fragments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["fragment_key"].as_str())
        .collect();
    let verified: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT fragment_key FROM insights_research_provenance
           WHERE revision_ref=$1 AND fragment_key=ANY($2)",
    )
    .bind(id)
    .bind(keys)
    .fetch_all(&mut *conn)
    .await?;
    Ok(super::supply::satisfies(verified.iter().map(String::as_str), slot).then_some(id))
}

async fn begin(viewer: &Viewer) -> sqlx::Result<sqlx::Transaction<'_, sqlx::Postgres>> {
    let mut tx = viewer.db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
    Ok(tx)
}

async fn project(
    conn: &mut PgConnection,
    profile: &ResearchProfile,
) -> sqlx::Result<(Projection, BTreeMap<Uuid, Evidence>)> {
    let revisions = read_graph::revisions(conn, profile.profile).await?;
    let refs: Vec<_> = revisions
        .iter()
        .flat_map(|row| row.edges.iter().filter_map(|e| e.evidence_ref))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let evidence = load_evidence(conn, &profile.allowed_domains, &refs).await?;
    let graph = Graph {
        domain: profile.domain,
        scope: &profile.scope,
        revisions: revisions.iter().map(|row| (row.reference, row)).collect(),
        evidence: &evidence,
        domains: &profile.allowed_domains,
    };
    let result = read_projection::project(&revisions, &graph, profile.for_expression());
    Ok((result, evidence))
}

pub(super) async fn load_evidence(
    conn: &mut PgConnection,
    allowed_domains: &[Uuid],
    evidence_refs: &[Uuid],
) -> sqlx::Result<BTreeMap<Uuid, Evidence>> {
    if evidence_refs.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = sqlx::query(include_str!("read_evidence.sql"))
        .bind(evidence_refs)
        .bind(allowed_domains)
        .fetch_all(&mut *conn)
        .await?;
    let mut result = BTreeMap::new();
    for row in rows {
        let identity = SourceSpec {
            source_domain_ref: row.try_get("source_domain_ref")?,
            content_public_ref: row.try_get("content_public_ref")?,
            kind: row.try_get("kind")?,
            stable_key: row.try_get("stable_key")?,
            source_ref: row.try_get("source_ref")?,
            source_version: row.try_get("source_version")?,
            raw_digest: row.try_get("raw_digest")?,
            locator: row.try_get("locator")?,
        };
        let source_profile: Option<Uuid> = row.try_get("source_profile_ref")?;
        let Some(scope) = scope::source_scope(
            conn,
            identity.source_domain_ref,
            identity.content_public_ref,
        )
        .await?
        else {
            continue;
        };
        if !scope.read_enabled
            || !matches!(scope.purpose.as_deref(), Some("operating" | "expression"))
            || source_profile.is_none() && identity.kind == "image"
        {
            continue;
        }
        let Some(source) = source::recheck_current(conn, &identity).await? else {
            continue;
        };
        result.insert(
            row.try_get("evidence_ref")?,
            Evidence {
                source,
                scope,
                domain: identity.source_domain_ref,
                profile: source_profile,
                details: json!({
                    "kind":identity.kind,"source_version":identity.source_version,
                    "observed_at":row.try_get::<String,_>("observed_text")?,
                    "occurred_at":row.try_get::<Option<String>,_>("occurred_text")?,
                }),
            },
        );
    }
    Ok(result)
}

pub(super) fn citation(id: Uuid, role: &str, entry: &Evidence) -> Value {
    let mut context = entry.source.context.clone();
    if let Some((context, parent)) = context.as_mut().zip(
        entry
            .source
            .comment
            .as_ref()
            .and_then(|comment| comment.parent_excerpt.as_ref()),
    ) {
        context["parent_quote"] = json!(parent);
    }
    json!({
        "evidence_ref": id,
        "profile_ref": entry.profile,
        "kind": entry.details["kind"],
        "quote": entry.source.text.as_ref().map(|text| &text["quote"]),
        "role": role,
        "source_version": entry.details["source_version"],
        "observed_at": entry.details["observed_at"],
        "occurred_at": entry.details["occurred_at"],
        "text_location": entry.source.text,
        "image_location": entry.source.image,
        "context": context,
    })
}

fn version(
    profile: &ResearchProfile,
    projection: &Projection,
    evidence: &BTreeMap<Uuid, Evidence>,
) -> Option<String> {
    projection.updated_at.as_ref()?;
    // Omit evaluation, nomination and wall-clock time. Include only externally
    // usable references and context so a still-valid quote can detect changes.
    let sources: Vec<_> = projection
        .contributions
        .keys()
        .filter_map(|id| {
            evidence.get(id).map(|source| {
                (
                    id,
                    &source.details["source_version"],
                    source.profile,
                    &source.source.context,
                )
            })
        })
        .collect();
    Some(content_hash(
        &json!([
            "insights.research.v1",
            profile.profile,
            profile.scope.purpose,
            profile.scope.role,
            projection.blocks,
            projection.original_task,
            projection.independent_tasks,
            projection.task_coverage,
            projection.coverage,
            projection.changes,
            projection.contributions,
            sources
        ])
        .to_string(),
    ))
}

fn response(
    profile: &ResearchProfile,
    current: Option<&Projection>,
    sources: &BTreeMap<Uuid, Evidence>,
    nomination: Option<Uuid>,
) -> Value {
    let allowed_actions = match current {
        Some(p) if !p.contributions.is_empty() => vec!["view_evidence", "refresh"],
        _ => vec!["refresh"],
    };
    json!({
        "schema_version":"insights.research.v1",
        "profile_ref":profile.profile,"domain_ref":profile.domain,"evaluation_ref":profile.evaluation,
        "brief_revision":current.and_then(|p| version(profile, p, sources)),
        "updated_at":current.and_then(|p| p.updated_at.as_deref()),
        "availability":if current.is_some() { "enabled" } else { "disabled" },
        "purpose":current.and(profile.scope.purpose.as_deref()),
        "nomination":nomination.map(|request_ref| json!({"request_ref":request_ref,"status":"pending"})),
        "blocks":current.map(|p| &p.blocks),
        "original_task":current.and_then(|p| p.original_task.as_ref()),
        "independent_tasks":current.and_then(|p| p.independent_tasks.as_ref()),
        "task_coverage":current.map_or("unknown", |p| p.task_coverage),
        "coverage":current.and_then(|p| p.coverage.as_ref()),
        "changes":current.and_then(|p| p.changes.as_ref()),
        "allowed_actions":allowed_actions
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_hint_prefers_projected_transfer_and_keeps_the_slot_fallback() {
        let blocks = json!([
            {"slot":"construction","fragments":[
                {"fragment_key":"layout","claim_kind":"observed_fact","text":"原篇结构"}
            ]},
            {"slot":"expression","fragments":[
                {"fragment_key":"reveal","claim_kind":"research_interpretation","text":"原篇的提示"},
                {"fragment_key":"show","claim_kind":"observed_fact","text":"原图内容"},
                {"fragment_key":"variant","claim_kind":"editorial_suggestion","text":"另一种写法"},
                {"fragment_key":"transfer","claim_kind":"editorial_suggestion","text":"可迁移图序"},
                {"fragment_key":"limits","claim_kind":"research_interpretation","text":"适用边界"}
            ]}
        ]);
        let mut blocks = blocks.as_array().unwrap().clone();

        assert_eq!(preferred_writing_hint(&blocks, true), Some("可迁移图序"));
        assert_eq!(preferred_writing_hint(&blocks, false), Some("可迁移图序"));

        // The projection omits fragments whose evidence is not currently visible.
        blocks[1]["fragments"].as_array_mut().unwrap().remove(3);
        assert_eq!(preferred_writing_hint(&blocks, true), Some("另一种写法"));
        blocks[1]["fragments"].as_array_mut().unwrap().remove(2);
        assert_eq!(preferred_writing_hint(&blocks, true), None);
        assert_eq!(preferred_writing_hint(&blocks, false), None);

        blocks[0]["fragments"][0]["claim_kind"] = json!("editorial_suggestion");
        assert_eq!(preferred_writing_hint(&blocks, true), None);
        assert_eq!(preferred_writing_hint(&blocks, false), Some("原篇结构"));
    }
}
