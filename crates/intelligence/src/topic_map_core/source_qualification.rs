//! Machine-induced concept text remains dependent on its qualified source window.
use crate::{
    model_settings::ModelError,
    topic_map::page_snapshot::PageSnapshot,
    topic_map_research::{self, ResearchInput},
};
use linggan_storage_postgres::Database;
use serde_json::Value;
use sqlx::Row;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use uuid::Uuid;

#[path = "source_qualification/intervals.rs"]
mod intervals;

pub(crate) fn core_window(wrapper: &Value) -> bool {
    let value = wrapper.get("source").unwrap_or(wrapper);
    value["inputContract"] == topic_map_research::CORE_INPUT_CONTRACT
        && value["coverage"]["kind"] != "comparison"
}

/// Only machine rules are included. Human definitions have their own explicit authority.
/// A concept may be available before its source window finishes all later units.
pub(crate) async fn unavailable_definitions(
    db: &Database,
    domain: Option<Uuid>,
) -> Result<HashSet<Uuid>, ModelError> {
    qualify_definitions_and_inputs(db, domain, &HashMap::new())
        .await
        .map(|(unavailable, _)| unavailable)
}

pub(crate) type FrozenScope = (Uuid, Uuid, String);
pub(crate) type FrozenScopes = HashMap<FrozenScope, BTreeSet<Uuid>>;

pub(crate) struct QualifiedInputs {
    pub current: HashMap<(Uuid, Uuid), Vec<ResearchInput>>,
    pub frozen: HashMap<FrozenScope, Vec<ResearchInput>>,
}

/// Merge definition creation sources and projected result sources before qualification.
/// Only request-local inputs are reused; every request rechecks current authority.
pub(crate) async fn qualify_definitions_and_inputs(
    db: &Database,
    domain: Option<Uuid>,
    additional_scopes: &FrozenScopes,
) -> Result<(HashSet<Uuid>, QualifiedInputs), ModelError> {
    let mut tx = db.pool().begin().await?;
    let result =
        qualify_definitions_and_inputs_in(&mut tx, domain, additional_scopes, None).await?;
    tx.commit().await?;
    Ok(result)
}
pub(crate) async fn unavailable_definitions_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Option<Uuid>,
) -> Result<HashSet<Uuid>, ModelError> {
    qualify_definitions_and_inputs_in(tx, domain, &HashMap::new(), None)
        .await
        .map(|(u, _)| u)
}
pub(crate) async fn qualify_definitions_and_inputs_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Option<Uuid>,
    additional_scopes: &FrozenScopes,
    page_snapshot: Option<(&PageSnapshot, bool)>,
) -> Result<(HashSet<Uuid>, QualifiedInputs), ModelError> {
    // A curated definition is qualified by its exact destination in a domain publication.
    // Rules without that authority must still qualify through their creation invocation.
    let rows = sqlx::query("SELECT rule.definition_ref,rule.domain_ref,task.work_ref AS work_public_ref,COALESCE(task.input_refs->>'configRef',run.configurations->>0)::uuid AS config_ref,task.input_refs AS request_manifest,jsonb_build_object('core',result.core_json,'dispatch',dispatch.context) AS definition_context FROM linggan_topic_map_concept_rule rule LEFT JOIN linggan_topic_research_result result ON result.invocation_ref=rule.invocation_ref AND NOT EXISTS(SELECT 1 FROM linggan_topic_assignment_unit_window unit WHERE unit.window_ref=result.window_ref) LEFT JOIN linggan_topic_research_dispatch dispatch ON dispatch.invocation_ref=result.invocation_ref LEFT JOIN linggan_topic_research_window task USING(window_ref) LEFT JOIN linggan_topic_research_run run USING(run_ref) WHERE ($1::uuid IS NULL OR rule.domain_ref=$1)
        AND (rule.invocation_ref IS NOT NULL OR NOT EXISTS(
          SELECT FROM linggan_topic_map_structure_receipt receipt
          JOIN linggan_topic_map_structure_destination dest USING(request_ref)
          WHERE receipt.request_ref=rule.catalog_receipt_ref AND receipt.domain_ref=rule.domain_ref
            AND receipt.kind='catalog_publish' AND dest.definition_ref=rule.definition_ref))")
        .bind(domain).fetch_all(&mut **tx).await?;
    let mut scopes = additional_scopes.clone();
    let mut definitions_core_only = true;
    for row in &rows {
        let (Some(config), Some(work), Some(manifest)) = (
            row.get::<Option<Uuid>, _>("config_ref"),
            row.get::<Option<Uuid>, _>("work_public_ref"),
            row.get::<Option<Value>, _>("request_manifest"),
        ) else {
            continue;
        };
        let Some(as_of) = topic_map_research::manifest_as_of(&manifest) else {
            continue;
        };
        definitions_core_only &= core_window(&manifest);
        scopes
            .entry((row.get("domain_ref"), config, as_of.to_owned()))
            .or_default()
            .extend(topic_map_research::manifest_source_work_refs(
                work, &manifest,
            ));
    }
    // Current inventory supplies coverage denominators only. Frozen restoration
    // always uses the exact cutoff on each saved source.
    let mut current_scopes = HashMap::<(Uuid, Uuid), BTreeSet<Uuid>>::new();
    for ((domain, config, _), scope) in additional_scopes {
        current_scopes
            .entry((*domain, *config))
            .or_default()
            .extend(scope);
    }
    let inputs = if let Some((snapshot, windows_core_only)) = page_snapshot {
        // Keep the post-filtering, definition validation and fallback shared.
        // Only plain Core windows have no dependencies on comparison scopes or comments.
        let groups = (windows_core_only && definitions_core_only).then_some(32);
        load_page_inputs(tx, snapshot, scopes, current_scopes, 32, groups).await?
    } else {
        let mut frozen = HashMap::new();
        for (key, works) in scopes {
            let loaded = load_input(tx, &key, works.into_iter().collect()).await?;
            frozen.insert(key, loaded);
        }
        let mut current = HashMap::new();
        for ((domain, config), scope) in current_scopes {
            let works: Vec<_> = scope.into_iter().collect();
            let loaded = topic_map_research::load_inputs_for_works_in(tx, domain, config, &works)
                .await
                .map_err(source_error)?;
            current.insert((domain, config), loaded);
        }
        QualifiedInputs { current, frozen }
    };
    let mut unavailable = legacy_unverifiable_definitions_in(tx, domain).await?;
    let mut dependencies = HashMap::new();
    for row in rows {
        let domain: Uuid = row.get("domain_ref");
        let (Some(config), Some(work), Some(manifest)) = (
            row.get::<Option<Uuid>, _>("config_ref"),
            row.get::<Option<Uuid>, _>("work_public_ref"),
            row.get::<Option<Value>, _>("request_manifest"),
        ) else {
            unavailable.insert(row.get("definition_ref"));
            continue;
        };
        dependencies.insert(
            row.get::<Uuid, _>("definition_ref"),
            definition_dependencies(&row.get::<Value, _>("definition_context")),
        );
        let qualified = topic_map_research::manifest_as_of(&manifest)
            .and_then(|as_of| inputs.frozen.get(&(domain, config, as_of.to_owned())))
            .and_then(|inputs| topic_map_research::restore_scoped_window(inputs, work, &manifest));
        if qualified.is_none() {
            unavailable.insert(row.get("definition_ref"));
        }
    }
    propagate_unavailable(&mut unavailable, &dependencies);
    Ok((unavailable, inputs))
}

enum PageInput {
    Current(FrozenScope),
    Frozen(FrozenScope),
    Group(intervals::Group),
}

impl PageInput {
    fn scope(&self) -> &FrozenScope {
        match self {
            Self::Current(scope) | Self::Frozen(scope) => scope,
            Self::Group(group) => group.scope(),
        }
    }
}

type PageJob = (
    PageInput,
    Vec<Uuid>,
    Option<Arc<topic_map_research::PageSources>>,
);

async fn read_batch(
    snapshot: PageSnapshot,
    batch: Vec<PageJob>,
) -> Result<Vec<(PageInput, Vec<ResearchInput>)>, ModelError> {
    let mut tx = snapshot.begin().await?;
    let mut results = Vec::with_capacity(batch.len());
    let groups: Option<Vec<_>> = batch
        .iter()
        .map(|(input, works, catalog)| {
            let eligible = catalog.as_ref()?.card_scope(works)?;
            Some((input.scope().2.as_str(), eligible))
        })
        .collect();
    let mut cards = if let Some(groups) = groups {
        crate::ai_foundation::content_understanding::prefetch_cards(&mut tx, &groups)
            .await?
            .into_iter()
    } else {
        Vec::new().into_iter()
    };
    for (input, works, catalog) in batch {
        let (domain, config, as_of) = input.scope();
        let loaded = topic_map_research::load_page_inputs_for_works_at_in(
            &mut tx,
            *domain,
            *config,
            &works,
            as_of,
            catalog.as_deref(),
            cards.next(),
        )
        .await
        .map_err(source_error)?;
        results.push((input, loaded));
    }
    tx.commit().await?;
    Ok(results)
}

pub(crate) async fn load_page_inputs(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    snapshot: &PageSnapshot,
    frozen: FrozenScopes,
    current: HashMap<(Uuid, Uuid), BTreeSet<Uuid>>,
    batch_size: usize,
    groups: Option<usize>,
) -> Result<QualifiedInputs, ModelError> {
    const CURRENT_WORK_BATCH: usize = 24;
    let mut jobs = Vec::new();
    if !current.is_empty() {
        let cutoff = linggan_evidence::research_dossier::cutoff_in(tx, None).await?;
        for ((domain, config), scope) in current {
            let works: Vec<_> = scope.into_iter().collect();
            for batch in works.chunks(CURRENT_WORK_BATCH) {
                jobs.push((
                    PageInput::Current((domain, config, cutoff.clone())),
                    batch.to_vec(),
                ));
            }
        }
    }
    let grouped = if let Some(limit) = groups {
        intervals::plan(tx, &frozen, limit).await?
    } else {
        None
    };
    let core_only = grouped.is_some();
    if let Some(grouped) = grouped {
        jobs.extend(grouped.into_iter().map(|group| {
            let works = group.works();
            (PageInput::Group(group), works)
        }));
    } else {
        jobs.extend(
            frozen
                .into_iter()
                .map(|(key, scope)| (PageInput::Frozen(key), scope.into_iter().collect())),
        );
    }
    // One lazy catalog per domain in this exported snapshot only. All time-sensitive
    // inputs keep their original works, configuration and cutoff, even within a batch.
    let mut catalogs = HashMap::<Uuid, Arc<topic_map_research::PageSources>>::new();
    if core_only {
        let mut by_domain = HashMap::<Uuid, BTreeSet<Uuid>>::new();
        for (input, works) in &jobs {
            by_domain.entry(input.scope().0).or_default().extend(works);
        }
        for (domain, works) in by_domain {
            let page =
                topic_map_research::PageSources::preload(tx, domain, works, snapshot).await?;
            catalogs.insert(domain, Arc::new(page));
        }
    }
    let mut jobs = jobs.into_iter().map(move |(input, works)| {
        let catalog = (batch_size > 1 || core_only)
            .then(|| Arc::clone(catalogs.entry(input.scope().0).or_default()));
        (input, works, catalog)
    });
    let batches = std::iter::from_fn(move || {
        let batch: Vec<_> = jobs.by_ref().take(batch_size).collect();
        (!batch.is_empty()).then_some(batch)
    });
    let reads = snapshot.read_ordered(batches, read_batch).await?;
    let mut current = HashMap::<_, Vec<_>>::new();
    let mut frozen = HashMap::new();
    for (input, loaded) in reads.into_iter().flatten() {
        match input {
            PageInput::Current((domain, config, _)) => {
                current.entry((domain, config)).or_default().extend(loaded)
            }
            PageInput::Group(group) => group.restore(loaded, &mut frozen),
            PageInput::Frozen(scope) => {
                frozen.insert(scope, loaded);
            }
        }
    }
    Ok(QualifiedInputs { current, frozen })
}

async fn load_input(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    (domain, config, as_of): &FrozenScope,
    works: Vec<Uuid>,
) -> Result<Vec<ResearchInput>, ModelError> {
    topic_map_research::load_inputs_for_works_at_in(tx, *domain, *config, &works, as_of)
        .await
        .map_err(source_error)
}

fn source_error(error: topic_map_research::ResearchError) -> ModelError {
    match error {
        topic_map_research::ResearchError::Database(error) => ModelError::Database(error),
        _ => ModelError::Source,
    }
}

async fn legacy_unverifiable_definitions_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Option<Uuid>,
) -> Result<HashSet<Uuid>, ModelError> {
    // Before concept rules, machine proposals had no creation-invocation link.
    // A material member cannot establish which input created a definition.
    let rows = sqlx::query_scalar::<_, Uuid>(
        "SELECT definition.definition_ref FROM linggan_topic_definition definition JOIN linggan_topic_classification_run classification USING(definition_ref) LEFT JOIN LATERAL(SELECT domain_ref FROM linggan_topic_map_binding WHERE topic_ref=definition.topic_ref ORDER BY version DESC LIMIT 1)binding ON true WHERE classification.run_kind='machine_proposed' AND ($1::uuid IS NULL OR binding.domain_ref=$1) AND NOT EXISTS(SELECT 1 FROM linggan_topic_map_concept_rule rule WHERE rule.definition_ref=definition.definition_ref)",
    )
    .bind(domain)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Only explicit definition-reference fields carry dependency identity. Text labels
/// and arbitrary UUID-looking prose never become graph edges.
pub(crate) fn definition_dependencies(value: &Value) -> HashSet<Uuid> {
    let mut result = HashSet::new();
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(object) => {
                for (key, value) in object {
                    match key.as_str() {
                        "definitionRef" | "definition_ref" | "parentDefinitionRef" => {
                            if let Some(id) = value.as_str().and_then(|s| s.parse::<Uuid>().ok()) {
                                result.insert(id);
                            }
                        }
                        "comparedDefinitionRefs" | "forcedDefinitionRefs" => {
                            result.extend(
                                value.as_array().into_iter().flatten().filter_map(|v| {
                                    v.as_str().and_then(|s| s.parse::<Uuid>().ok())
                                }),
                            );
                        }
                        _ => pending.push(value),
                    }
                }
            }
            Value::Array(values) => pending.extend(values),
            _ => {}
        }
    }
    result
}
fn propagate_unavailable(
    unavailable: &mut HashSet<Uuid>,
    dependencies: &HashMap<Uuid, HashSet<Uuid>>,
) {
    let mut reverse = HashMap::<Uuid, Vec<Uuid>>::new();
    for (definition, used) in dependencies {
        for dependency in used {
            reverse.entry(*dependency).or_default().push(*definition);
        }
    }
    let mut pending: VecDeque<_> = unavailable.iter().copied().collect();
    while let Some(restricted) = pending.pop_front() {
        for dependent in reverse.get(&restricted).into_iter().flatten() {
            if unavailable.insert(*dependent) {
                pending.push_back(*dependent);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn grouping_requires_plain_core_windows() {
        let mut core =
            json!({"inputContract":topic_map_research::CORE_INPUT_CONTRACT,"coverage":{}});
        assert!(core_window(&core));
        assert!(core_window(&json!({"source":core})));
        core["coverage"]["kind"] = json!("comparison");
        assert!(!core_window(&json!({"source":core})));
        assert!(!core_window(
            &json!({"inputContract":topic_map_research::INPUT_CONTRACT})
        ));
        assert!(!core_window(&Value::Null));
    }

    #[test]
    fn hierarchy_parent_is_an_exact_dependency_without_candidate_comparison() {
        let parent = Uuid::from_u128(120);
        let value = json!({"comparedDefinitionRefs":[],"hierarchy":{"parentTopicRef":Uuid::from_u128(119),"parentDefinitionRef":parent},"label":Uuid::from_u128(118).to_string()});
        assert_eq!(definition_dependencies(&value), HashSet::from([parent]));
    }
    #[test]
    fn withdrawal_propagates_through_definition_creation_context_without_hiding_independent_rules()
    {
        let (a, b, c, independent) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        );
        let edges = HashMap::from([
            (
                b,
                definition_dependencies(
                    &json!({"topics":[{"definitionRef":a}],"label":independent.to_string()}),
                ),
            ),
            (
                c,
                definition_dependencies(
                    &json!({"source":{"coverage":{"selectedDiscussions":[{"comparedDefinitionRefs":[b]}]}}}),
                ),
            ),
            (independent, HashSet::new()),
        ]);
        let mut unavailable = HashSet::from([a]);
        propagate_unavailable(&mut unavailable, &edges);
        assert_eq!(unavailable, HashSet::from([a, b, c]));
    }
}
