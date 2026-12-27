//! Assemble full qualified canonical materials and already acquired comment lineage.
use super::windows::{input_identity, is_research_evidence, update_source_coverage};
use super::{INPUT_CONTRACT, PARENT_CONTEXT_FIELD, ResearchError, ResearchInput};
use crate::ai_foundation::content_understanding::{CoreHistory, ScopeCards};
use linggan_evidence::creator_discovery::TopicPageMaterials;
use linggan_evidence::creator_discovery::{self, Fragment};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use tokio::sync::OnceCell;
use uuid::Uuid;

pub(crate) async fn load_inputs_for_works(
    db: &Database,
    domain: Uuid,
    config: Uuid,
    works: &[Uuid],
) -> Result<Vec<ResearchInput>, ResearchError> {
    load_scoped_inputs(db, domain, config, Some(works), None, false).await
}

pub(crate) async fn load_inputs_for_works_at(
    db: &Database,
    domain: Uuid,
    config: Uuid,
    works: &[Uuid],
    as_of: &str,
) -> Result<Vec<ResearchInput>, ResearchError> {
    load_scoped_inputs(db, domain, config, Some(works), Some(as_of), false).await
}

/// Every frozen block must bind the same explicit observation cutoff.
pub(crate) fn manifest_as_of(manifest: &Value) -> Option<&str> {
    let manifest = manifest.get("source").unwrap_or(manifest);
    if manifest["inputContract"] != INPUT_CONTRACT
        && manifest["inputContract"] != super::CORE_INPUT_CONTRACT
    {
        return None;
    }
    let as_of = manifest["coverage"]["asOf"]
        .as_str()
        .filter(|s| !s.is_empty())?;
    let fragments = manifest["fragments"].as_array()?;
    if fragments.is_empty() || fragments.iter().any(|f| f["asOf"].as_str() != Some(as_of)) {
        return None;
    }
    Some(as_of)
}

/// Match the exact reconstruction scope: ordinary windows have one source;
/// comparison windows freeze their participants, including in resolve wrappers.
pub(crate) fn manifest_source_work_refs(work: Uuid, manifest: &Value) -> Vec<Uuid> {
    let manifest = manifest.get("source").unwrap_or(manifest);
    if manifest["coverage"]["kind"] != "comparison" {
        return vec![work];
    }
    let context = manifest["contextWorkRefs"].as_array().and_then(|values| {
        values
            .iter()
            .map(|value| value.as_str()?.parse::<Uuid>().ok())
            .collect::<Option<Vec<_>>>()
    });
    let Some(context) = context else {
        return vec![work];
    };
    let scope: BTreeSet<_> = std::iter::once(work)
        .chain(context.iter().copied())
        .collect();
    if scope.len() > 10 || scope.len() != context.len() + 1 {
        return vec![work];
    }
    scope.into_iter().collect()
}

async fn load_scoped_inputs(
    db: &Database,
    domain: Uuid,
    config: Uuid,
    work_refs: Option<&[Uuid]>,
    as_of: Option<&str>,
    core_mode: bool,
) -> Result<Vec<ResearchInput>, ResearchError> {
    let mut tx = db.pool().begin().await?;
    let result =
        load_scoped_inputs_in(&mut tx, domain, config, work_refs, as_of, core_mode, None).await?;
    tx.commit().await?;
    Ok(result)
}

pub(crate) async fn load_inputs_for_works_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    config: Uuid,
    works: &[Uuid],
) -> Result<Vec<ResearchInput>, ResearchError> {
    load_scoped_inputs_in(tx, domain, config, Some(works), None, false, None).await
}

pub(crate) async fn load_inputs_for_works_at_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    config: Uuid,
    works: &[Uuid],
    as_of: &str,
) -> Result<Vec<ResearchInput>, ResearchError> {
    load_page_inputs_for_works_at_in(tx, domain, config, works, as_of, None, None).await
}

#[path = "source/page.rs"]
mod page;
pub(crate) use page::PageSources;

pub(crate) async fn load_page_inputs_for_works_at_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    config: Uuid,
    works: &[Uuid],
    as_of: &str,
    page: Option<&PageSources>,
    cards: Option<ScopeCards>,
) -> Result<Vec<ResearchInput>, ResearchError> {
    load_scoped_inputs_in(
        tx,
        domain,
        config,
        Some(works),
        Some(as_of),
        false,
        page.map(|p| (p, cards)),
    )
    .await
}

async fn load_domain_definitions_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
) -> Result<Value, ResearchError> {
    let rows=sqlx::query("SELECT t.topic_ref,d.definition_ref,d.version,d.display_name,d.definition_text FROM linggan_topic_workspace t JOIN LATERAL(SELECT * FROM linggan_topic_map_binding WHERE topic_ref=t.topic_ref ORDER BY version DESC LIMIT 1)b ON true JOIN LATERAL(SELECT * FROM linggan_topic_definition WHERE topic_ref=t.topic_ref ORDER BY version DESC LIMIT 1)d ON true WHERE b.domain_ref=$1 ORDER BY t.topic_ref").bind(domain).fetch_all(&mut **tx).await?;
    let topics=Value::Array(rows.iter().map(|r|json!({"topicRef":r.get::<Uuid,_>("topic_ref"),"definitionRef":r.get::<Uuid,_>("definition_ref"),"version":r.get::<i32,_>("version"),"label":r.get::<String,_>("display_name"),"definition":r.get::<String,_>("definition_text")})).collect());
    Ok(topics)
}

async fn load_scoped_inputs_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    config: Uuid,
    work_refs: Option<&[Uuid]>,
    as_of: Option<&str>,
    core_mode: bool,
    page: Option<(&PageSources, Option<ScopeCards>)>,
) -> Result<Vec<ResearchInput>, ResearchError> {
    let (page, cards) = page.map_or((None, None), |(p, cards)| (Some(p), cards));
    let history = page.and_then(|p| p.history.as_deref());
    let mut dossiers = page
        .and_then(|p| p.usage.as_ref())
        .map(|usage| TopicPageMaterials {
            usage,
            dossiers: BTreeMap::new(),
        });
    let data =
        load_material_scope_in(tx, domain, work_refs, as_of, page, dossiers.as_mut()).await?;
    let local;
    let topics = if let Some(catalog) = page.map(|p| &p.catalog) {
        catalog
            .get_or_try_init(|| load_domain_definitions_in(tx, domain))
            .await?
    } else {
        local = load_domain_definitions_in(tx, domain).await?;
        &local
    };
    let own_rows=sqlx::query("SELECT platform,author_external_id FROM(SELECT DISTINCT ON(platform,author_external_id)*FROM linggan_topic_map_own_creator WHERE domain_ref=$1 AND created_at<=$2::timestamptz ORDER BY platform,author_external_id,created_at DESC,membership_ref DESC)current WHERE active").bind(domain).bind(&data.as_of).fetch_all(&mut **tx).await?;
    let own: BTreeSet<(String, String)> = own_rows
        .iter()
        .map(|r| (r.get("platform"), r.get("author_external_id")))
        .collect();
    let membership = page.and_then(|p| p.membership.as_ref());
    let selections: Vec<_> = data
        .works
        .iter()
        .filter_map(|work| {
            use crate::comment_study_source::StudySourceRole;
            if membership.is_none() && work.usage_roles.iter().any(|role| role == "primary") {
                Some((work.work_ref, StudySourceRole::Primary))
            } else {
                None
            }
        })
        .collect();
    let sources = crate::comment_study_source::eligible_sources_for_topic_research_in_transaction(
        tx,
        domain,
        &data.as_of,
        &selections,
    )
    .await
    .map_err(|e| match e {
        crate::comment_study_source::StudySourceError::Database(e) => ResearchError::Database(e),
        _ => ResearchError::Invalid("comment_source_unavailable"),
    })?;
    let (comment_ids, signals) = comment_lineage_in(tx, domain, &sources, &data.as_of).await?;
    let mut comments_by_work =
        BTreeMap::<Uuid, Vec<crate::comment_study_source::StudySource>>::new();
    for source in sources {
        comments_by_work
            .entry(source.content_public_ref)
            .or_default()
            .push(source);
    }
    let breakouts: BTreeMap<Uuid, bool> = sqlx::query("SELECT DISTINCT ON(work_public_ref) work_public_ref,marked FROM linggan_topic_map_breakout WHERE domain_ref=$1 AND created_at<=$2::timestamptz ORDER BY work_public_ref,created_at DESC,marking_ref DESC")
        .bind(domain).bind(&data.as_of).fetch_all(&mut **tx).await?.into_iter()
        .map(|r| (r.get("work_public_ref"), r.get("marked"))).collect();
    // Old requests do not need L1 source reconstruction. Load Core only for works
    // that already have a frozen Core-backed topic window in this bounded scope.
    let refs: Vec<Uuid> = data.works.iter().map(|work| work.work_ref).collect();
    let core_works: Vec<Uuid> = if let Some(membership) = membership {
        refs.iter()
            .copied()
            .filter(|work| membership.core.contains(work))
            .collect()
    } else {
        sqlx::query_scalar("SELECT DISTINCT w.work_ref FROM linggan_topic_research_window w JOIN linggan_topic_research_run r USING(run_ref) WHERE r.domain_ref=$1 AND w.work_ref=ANY($2) AND w.input_refs->>'inputContract'=$3")
        .bind(domain).bind(&refs).bind(super::CORE_INPUT_CONTRACT).fetch_all(&mut **tx).await?
    };
    let mut inputs = Vec::new();
    for mut work in data.works {
        work.usage_roles.sort();
        work.usage_roles.dedup();
        let (comment_fragments, comments) = comment_inputs(
            work.work_ref,
            comments_by_work.remove(&work.work_ref).unwrap_or_default(),
            &comment_ids,
            &signals,
        )?;
        let mut fragments = work.fragments.clone();
        fragments.extend(comment_fragments);
        if !core_mode
            && !core_works.contains(&work.work_ref)
            && !fragments.iter().any(is_research_evidence)
        {
            continue;
        }
        let role_metadata = json!({
            "workRef":work.work_ref,"platform":work.platform,"authorExternalId":work.author_external_id,"usageRoles":work.usage_roles,
            "own":work.author_external_id.as_ref().is_some_and(|id|own.contains(&(work.platform.clone(),id.clone()))),
            "ownScopeConfigured":!own.is_empty(),"manualOwnBreakout":breakouts.get(&work.work_ref).copied().unwrap_or(false),
            "likes":work.likes,"likesObservedAt":work.likes_observed_at,"followerCount":work.profile["followerCount"],
            "lowFollowerHighLikes":"unknown unless configured rule and known followers","publishedAt":work.published_date,
            "authorTextAvailable":!work.fragments.is_empty(),"commentOnly":work.fragments.is_empty(),
        });
        let mut dossier_versions = serde_json::Map::new();
        dossier_versions.insert(
            work.work_ref.to_string(),
            json!({
                "contract":linggan_evidence::research_dossier::VERSION,
                "revision":work.dossier_revision,
                "materialRevision":work.dossier_material_revision,
                "coverage":work.dossier_coverage,
            }),
        );
        let mut input = ResearchInput {
            work,
            fragments,
            topics: topics.clone(),
            domain: data.domain.clone(),
            hash: String::new(),
            context_work_refs: Vec::new(),
            comment_study: json!(comments),
            role_metadata,
            coverage: json!({"inputContract":INPUT_CONTRACT,"configRef":config,"asOf":data.as_of,
                "dossiers":dossier_versions}),
        };
        update_source_coverage(&mut input);
        input.hash = input_identity(&input);
        inputs.push(input);
    }
    attach_cores_in(
        tx,
        domain,
        &mut inputs,
        &core_works,
        &data.as_of,
        history.zip(dossiers),
        cards,
    )
    .await?;
    Ok(inputs)
}

async fn attach_cores_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    inputs: &mut [ResearchInput],
    works: &[Uuid],
    cutoff: &str,
    page: Option<(&CoreHistory, TopicPageMaterials<'_>)>,
    cards: Option<ScopeCards>,
) -> Result<(), ResearchError> {
    if works.is_empty() {
        return Ok(());
    }
    let mut cards = crate::ai_foundation::content_understanding::core_cards_with_dossiers_in(
        tx, domain, works, cutoff, page, cards,
    )
    .await
    .map_err(|error| match error {
        crate::ai_foundation::store::FoundationError::Database(error) => {
            ResearchError::Database(error)
        }
        _ => ResearchError::Invalid("core_source_unavailable"),
    })?;
    for input in inputs
        .iter_mut()
        .filter(|input| works.contains(&input.work.work_ref))
    {
        input.coverage["availableCores"] =
            json!(cards.remove(&input.work.work_ref).unwrap_or_default());
    }
    Ok(())
}

pub(crate) async fn load_core_inputs_for_works_at_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    config: Uuid,
    works: &[Uuid],
    cutoff: &str,
    expected_core: Option<Uuid>,
) -> Result<Vec<ResearchInput>, ResearchError> {
    let mut inputs =
        load_scoped_inputs_in(tx, domain, config, Some(works), Some(cutoff), true, None).await?;
    let missing: Vec<_> = inputs
        .iter()
        .filter(|i| i.coverage.get("availableCores").is_none())
        .map(|i| i.work.work_ref)
        .collect();
    attach_cores_in(tx, domain, &mut inputs, &missing, cutoff, None, None).await?;
    Ok(inputs
        .into_iter()
        .filter_map(|input| super::from_core(&input, expected_core))
        .collect())
}

async fn load_material_scope_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    work_refs: Option<&[Uuid]>,
    as_of: Option<&str>,
    page: Option<&PageSources>,
    dossiers: Option<&mut TopicPageMaterials<'_>>,
) -> Result<creator_discovery::TopicQualification, ResearchError> {
    let works = work_refs.ok_or(ResearchError::Invalid("frozen_scope_required"))?;
    let allowed: Vec<Uuid> = if let Some(membership) = page.and_then(|p| p.membership.as_ref()) {
        works
            .iter()
            .copied()
            .filter(|work| membership.primary.contains(work))
            .collect()
    } else {
        sqlx::query_scalar("SELECT DISTINCT content_public_ref FROM insights_research_usage WHERE domain_ref=$1 AND role='primary' AND content_public_ref=ANY($2)")
        .bind(domain).bind(works).fetch_all(&mut **tx).await?
    };
    if let Some(dossiers) = dossiers {
        creator_discovery::load_topic_qualification_in(tx, domain, &allowed, as_of, dossiers).await
    } else {
        creator_discovery::load_topic_materials_for_works_at_in(tx, domain, &allowed, as_of)
            .await
            .map(Into::into)
    }
    .map_err(|error| match error {
        creator_discovery::DiscoveryError::Database(error) => ResearchError::Database(error),
        _ => ResearchError::Invalid("source_unavailable"),
    })
}

#[derive(Clone)]
struct CommentIdentity {
    work: Uuid,
    external_id: String,
    author: Option<String>,
}
type CommentIds = BTreeMap<Uuid, CommentIdentity>;
type StudySignals = BTreeMap<(Uuid, String), Vec<Value>>;

async fn comment_lineage_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    sources: &[crate::comment_study_source::StudySource],
    as_of: &str,
) -> Result<(CommentIds, StudySignals), ResearchError> {
    let refs: Vec<_> = sources
        .iter()
        .flat_map(|source| [Some(source.source_ref), source.parent_source_ref])
        .flatten()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut ids = BTreeMap::new();
    for refs in refs.chunks(500) {
        let rows = sqlx::query("SELECT material_ref,content_public_ref,comment_external_id,author_external_id FROM linggan_material_comment WHERE material_ref=ANY($1)")
            .bind(refs).fetch_all(&mut **tx).await?;
        for row in rows {
            ids.insert(
                row.get("material_ref"),
                CommentIdentity {
                    work: row.get("content_public_ref"),
                    external_id: row.get("comment_external_id"),
                    author: row.get("author_external_id"),
                },
            );
        }
    }
    let mut signals = StudySignals::new();
    let sources: Vec<_> = sources.iter().map(|source| source.source_ref).collect();
    for sources in sources.chunks(500) {
        let rows = sqlx::query(include_str!("comment_signals.sql"))
            .bind(domain)
            .bind(sources)
            .bind(as_of)
            .fetch_all(&mut **tx)
            .await?;
        for row in rows {
            let request: Uuid = row.get("request_ref");
            match crate::ai_foundation::comment_understanding::qualify_saved_source_in(tx, request)
                .await
            {
                Ok(_) => {}
                Err(crate::ai_foundation::store::FoundationError::AdmissionDenied(_)) => continue,
                Err(crate::ai_foundation::store::FoundationError::Database(e)) => {
                    return Err(ResearchError::Database(e));
                }
                Err(_) => return Err(ResearchError::Invalid("comment_lineage_unavailable")),
            }
            let result: Value = row.get("result");
            for (ordinal, signal) in result["signals"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                signals.entry((row.get("content_public_ref"),row.get("comment_external_id"))).or_default().push(json!({"signalRef":format!("{request}:{ordinal}"),"requestRef":request,"signalOrdinal":ordinal,"kind":signal["kind"],"proposition":signal["proposition"]}));
            }
        }
    }
    Ok((ids, signals))
}

fn comment_inputs(
    work: Uuid,
    mut sources: Vec<crate::comment_study_source::StudySource>,
    ids: &CommentIds,
    signals: &StudySignals,
) -> Result<(Vec<Fragment>, Vec<Value>), ResearchError> {
    sources.sort_by(|a, b| {
        ids.get(&a.source_ref)
            .map(|c| &c.external_id)
            .cmp(&ids.get(&b.source_ref).map(|c| &c.external_id))
    });
    let mut fragments = Vec::new();
    let mut comments = Vec::new();
    let mut parents = BTreeMap::new();
    for source in sources {
        let identity = ids
            .get(&source.source_ref)
            .filter(|id| id.work == work)
            .ok_or(ResearchError::Invalid("comment_identity_unavailable"))?;
        let signals = signals
            .get(&(work, identity.external_id.clone()))
            .cloned()
            .unwrap_or_default();
        let fragment_id = format!(
            "{work}.comment.{}",
            creator_discovery::hash(&identity.external_id)
        );
        let fragment = Fragment {
            structure: json!({"ref":fragment_id,"kind":"paragraph","text":source.research_text,"speaker":"other"}),
            fragment_id,
            source_ref: source.source_ref,
            field: if signals.is_empty() {
                "unresearched_comment"
            } else {
                "studied_comment"
            }
            .into(),
            source_version: creator_discovery::hash(&source.research_text),
            start: 0,
            end: source.research_text.chars().count(),
            text: source.research_text,
            speaker: "other".into(),
            ..Fragment::default()
        };
        let mut parent_id = None;
        let mut parent_author = None;
        if let (Some(reference), Some(text)) =
            (source.parent_source_ref, source.parent_research_text)
            && !text.is_empty()
        {
            let identity =
                ids.get(&reference)
                    .filter(|id| id.work == work)
                    .ok_or(ResearchError::Invalid(
                        "parent_comment_identity_unavailable",
                    ))?;
            let id = format!(
                "{work}.comment-context.{}",
                creator_discovery::hash(&identity.external_id)
            );
            parent_author = identity.author.clone();
            parents.entry(id.clone()).or_insert(Fragment {
                structure: json!({"ref":id,"kind":"paragraph","text":text,"speaker":"other"}),
                fragment_id: id.clone(),
                source_ref: reference,
                field: PARENT_CONTEXT_FIELD.into(),
                source_version: creator_discovery::hash(&text),
                start: 0,
                end: text.chars().count(),
                text,
                speaker: "other".into(),
                ..Fragment::default()
            });
            parent_id = Some(id);
        }
        comments.push(json!({"workRef":work,"sourceRef":source.source_ref,"fragmentId":fragment.fragment_id,
            "sourceFragmentId":fragment.fragment_id,"commentExternalId":identity.external_id,
            "authorExternalId":identity.author,"role":"eligible_user_comment","contextOnly":false,
            "researchState":if signals.is_empty(){"unresearched"}else{"accepted"},
            "observationRole":source.observation_role.as_str(),"parentSourceRef":source.parent_source_ref,
            "parentFragmentId":parent_id,"parentAuthorExternalId":parent_author,"parentContextOnly":true,"signals":signals}));
        fragments.push(fragment);
    }
    fragments.extend(parents.into_values());
    Ok((fragments, comments))
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn extraction_does_not_read_future_comparison_requests() {
        let work = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        let manifest = json!({"coverage":{"kind":"source_window"},"contextWorkRefs":[other]});
        assert_eq!(manifest_source_work_refs(work, &manifest), vec![work]);
        assert_eq!(
            manifest_source_work_refs(work, &json!({"source":manifest})),
            vec![work]
        );
    }

    #[test]
    fn comparison_reads_all_frozen_participants_through_resolve_wrapper() {
        let work = Uuid::from_u128(2);
        let other = Uuid::from_u128(1);
        let manifest = json!({"coverage":{"kind":"comparison"},"contextWorkRefs":[other]});
        assert_eq!(
            manifest_source_work_refs(work, &manifest),
            vec![other, work]
        );
        assert_eq!(
            manifest_source_work_refs(work, &json!({"source":manifest})),
            vec![other, work]
        );
    }

    #[test]
    fn invalid_comparison_scope_never_expands_or_falls_back_to_domain_read() {
        let work = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        for context in [
            json!([work]),
            json!([other, other]),
            json!(["invalid"]),
            json!((2..=11).map(Uuid::from_u128).collect::<Vec<_>>()),
            json!(null),
        ] {
            let manifest = json!({"coverage":{"kind":"comparison"},"contextWorkRefs":context});
            assert_eq!(manifest_source_work_refs(work, &manifest), vec![work]);
        }
    }
}
