use super::{page_snapshot::PageSnapshot, *};
use crate::ai_foundation::content_understanding::{count_coverage, coverage_from_dossiers};
use linggan_storage_postgres::Database;
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub async fn read_topic_map(
    database: &Database,
    q: &TopicMapQuery,
) -> Result<TopicMapSnapshot, TopicMapError> {
    let mut tx = database.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let snapshot = read_topic_map_in(&mut tx, q, None).await?;
    tx.commit().await?;
    Ok(snapshot)
}

pub(crate) async fn read_topic_map_in(
    tx: &mut Transaction<'_, Postgres>,
    q: &TopicMapQuery,
    page_database: Option<&Database>,
) -> Result<TopicMapSnapshot, TopicMapError> {
    validate_query(q)?;
    qualify_in(tx, &SourceScope::from_query(q), page_database)
        .await?
        .project(q)
}

pub(super) fn validate_query(q: &TopicMapQuery) -> Result<(), TopicMapError> {
    if q.platform
        .as_deref()
        .is_some_and(|p| !matches!(p, "xhs" | "douyin"))
        || q.window_days.is_some_and(|d| ![7, 30, 90].contains(&d))
        || q.reference_window_days
            .is_some_and(|d| ![0, 7, 30, 90].contains(&d))
        || q.overlay.as_deref().is_some_and(|p| !OVERLAYS.contains(&p))
        || q.path
            .as_deref()
            .is_some_and(|p| !matches!(p, "family" | "adult"))
    {
        return Err(TopicMapError::Invalid("invalid scope"));
    }
    Ok(())
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct SourceScope {
    domain_ref: Option<uuid::Uuid>,
    platform: Option<String>,
    include_reference: bool,
}

impl SourceScope {
    pub(super) fn from_query(q: &TopicMapQuery) -> Self {
        Self {
            domain_ref: q.domain_ref,
            platform: q.platform.clone(),
            include_reference: q.include_reference,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct QualifiedTopicMap {
    as_of: String,
    domains: Vec<Value>,
    topics: Vec<TopicMapTopic>,
    works: Vec<TopicMapWork>,
    core_states: BTreeMap<Uuid, String>,
    material_states: HashMap<Uuid, Option<linggan_evidence::research_dossier::MaterialState>>,
    operation_facts: BTreeMap<Uuid, Vec<Value>>,
    rules: Vec<Value>,
    candidates: Vec<Value>,
    alternatives: Vec<Value>,
    changes: Vec<Value>,
    own_creators: Vec<Value>,
    windows: HashMap<i32, HashSet<Uuid>>,
}

pub(super) async fn qualify_in(
    tx: &mut Transaction<'_, Postgres>,
    scope: &SourceScope,
    page_database: Option<&Database>,
) -> Result<QualifiedTopicMap, TopicMapError> {
    let as_of: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(&mut **tx)
        .await?;
    let domains:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('domainRef',domain_ref,'name',name,'status',status,'description',description,'researchGoal',research_goal) FROM observation_domain ORDER BY name").fetch_all(&mut **tx).await?;
    if scope.domain_ref.is_some_and(|d| {
        !domains
            .iter()
            .any(|v| v["domainRef"].as_str() == Some(&d.to_string()))
    }) {
        return Err(TopicMapError::NotFound);
    }
    let scope_rows=sqlx::query("SELECT u.content_public_ref,u.domain_ref,array_agg(DISTINCT u.role) AS roles FROM insights_research_usage u JOIN linggan_material_content c ON c.public_ref=u.content_public_ref WHERE ($1::uuid IS NULL OR u.domain_ref=$1) AND ($2::text IS NULL OR c.platform=$2) AND ($3::bool OR u.role='primary') AND u.use_kind='domain_research' GROUP BY u.content_public_ref,u.domain_ref ORDER BY u.domain_ref,u.content_public_ref").bind(scope.domain_ref).bind(&scope.platform).bind(scope.include_reference).fetch_all(&mut **tx).await?;
    let mut roles: HashMap<Uuid, BTreeSet<String>> = HashMap::new();
    let mut domain_batches: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for r in &scope_rows {
        let reference = r.get("content_public_ref");
        let domain_ref = r.get("domain_ref");
        domain_batches
            .entry(domain_ref)
            .or_default()
            .push(reference);
        roles
            .entry(reference)
            .or_default()
            .extend(r.get::<Vec<String>, _>("roles"));
    }
    let annotation_rows=sqlx::query("SELECT DISTINCT ON(work_public_ref) work_public_ref,to_jsonb(a)-'receipt_ref' AS value FROM linggan_topic_map_work_annotation a WHERE ($1::uuid IS NULL OR domain_ref=$1) ORDER BY work_public_ref,created_at DESC,annotation_ref DESC").bind(scope.domain_ref).fetch_all(&mut **tx).await?;
    let annotations: HashMap<Uuid, Value> = annotation_rows
        .iter()
        .map(|r| (r.get("work_public_ref"), r.get("value")))
        .collect();
    let own_creators:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('domainRef',domain_ref,'platform',platform,'authorExternalId',author_external_id,'active',active,'membershipRef',membership_ref) FROM (SELECT DISTINCT ON(domain_ref,platform,author_external_id) * FROM linggan_topic_map_own_creator WHERE ($1::uuid IS NULL OR domain_ref=$1) ORDER BY domain_ref,platform,author_external_id,created_at DESC,membership_ref DESC) current").bind(scope.domain_ref).fetch_all(&mut **tx).await?;
    let breakout_rows=sqlx::query("SELECT DISTINCT ON(domain_ref,work_public_ref) domain_ref,work_public_ref,marked FROM linggan_topic_map_breakout WHERE ($1::uuid IS NULL OR domain_ref=$1) ORDER BY domain_ref,work_public_ref,created_at DESC,marking_ref DESC").bind(scope.domain_ref).fetch_all(&mut **tx).await?;
    let breakouts: HashSet<Uuid> = breakout_rows
        .iter()
        .filter(|r| r.get::<bool, _>("marked"))
        .map(|r| r.get("work_public_ref"))
        .collect();
    let refs: Vec<_> = roles.keys().copied().collect();
    let authors=sqlx::query("SELECT c.public_ref,a.author_external_id,p.follower_count FROM linggan_material_content c LEFT JOIN linggan_material_content_author a ON a.content_public_ref=c.public_ref LEFT JOIN LATERAL(SELECT follower_count FROM linggan_material_author_profile p JOIN linggan_runtime_capture_package package USING(package_ref) WHERE p.platform=c.platform AND p.author_external_id=a.author_external_id AND p.follower_count_state='KNOWN' AND package.accepted_at<=$2::timestamptz ORDER BY p.observed_at::timestamptz DESC,p.created_at DESC,p.material_ref DESC LIMIT 1) p ON true WHERE c.public_ref=ANY($1)").bind(&refs).bind(&as_of).fetch_all(&mut **tx).await?;
    let authors: HashMap<Uuid, (Option<String>, Option<i64>)> = authors
        .iter()
        .map(|r| {
            (
                r.get("public_ref"),
                (r.get("author_external_id"), r.get("follower_count")),
            )
        })
        .collect();
    let mut works = Vec::new();
    let mut core_states = BTreeMap::new();
    let mut material_states = HashMap::new();
    let mut seen = HashSet::new();
    // Concurrent reads see the same committed sources and restrictions as the main transaction.
    let page_snapshot = match page_database {
        Some(db) => {
            // Preserve the planner settings that the inline material reader applies.
            sqlx::query("SET LOCAL jit=off").execute(&mut **tx).await?;
            sqlx::query("SET LOCAL plan_cache_mode=force_custom_plan")
                .execute(&mut **tx)
                .await?;
            Some(PageSnapshot::export(tx, db).await?)
        }
        None => None,
    };
    const MATERIAL_BATCH_SIZE: usize = 500;
    // A full media page can visit thousands of historical image versions.
    // Keep at most two such reads in flight. Smaller source qualification
    // batches still use the full, bounded snapshot reader pool.
    const MATERIAL_READERS: usize = 2;
    // Bound completed rich work resources as well as in-flight queries.
    let mut material_groups = Vec::new();
    for (domain, refs) in domain_batches {
        for batch in refs.chunks(MATERIAL_BATCH_SIZE * MATERIAL_READERS) {
            material_groups.push((domain, batch.to_vec()));
        }
    }
    for (domain_ref, references) in material_groups {
        let pages = if let Some(snapshot) = &page_snapshot
            && references.len() > MATERIAL_BATCH_SIZE
        {
            snapshot
                .read_ordered(
                    references.chunks(MATERIAL_BATCH_SIZE).map(<[Uuid]>::to_vec),
                    |snapshot, references| {
                        let cutoff = as_of.clone();
                        async move {
                            let mut tx = snapshot.begin().await?;
                            let page = overview_page(
                                &mut tx,
                                domain_ref,
                                &references,
                                &cutoff,
                                Some(snapshot.history.as_ref()),
                            )
                            .await?;
                            tx.commit().await?;
                            Ok::<_, TopicMapError>(page)
                        }
                    },
                )
                .await?
        } else {
            let mut pages = Vec::new();
            for batch in references.chunks(MATERIAL_BATCH_SIZE) {
                pages.push(
                    overview_page(
                        tx,
                        domain_ref,
                        batch,
                        &as_of,
                        page_snapshot.as_ref().map(|s| s.history.as_ref()),
                    )
                    .await?,
                );
            }
            pages
        };
        for (resources, states) in pages {
            for (work, state) in states {
                core_states.entry(work).or_insert_with(|| state.to_owned());
            }
            for resource in resources {
                if resource.summary.restriction_state == "WITHDRAWN_OR_RESTRICTED" {
                    continue;
                }
                let source_manifest = canonical_source_manifest(&resource);
                let reference = resource.identity.public_ref;
                if !seen.insert(reference) {
                    continue;
                }
                material_states.insert(
                    reference,
                    resource.material_readiness.as_ref().map(|r| r.state),
                );
                let (author, follower) = authors.get(&reference).cloned().unwrap_or_default();
                let own = author.as_ref().is_some_and(|author| {
                    own_creators.iter().any(|v| {
                        v["active"] == true
                            && v["platform"] == resource.identity.platform
                            && v["authorExternalId"] == *author
                    })
                });
                let mut annotation = annotations.get(&reference).cloned();
                let readable =
                    resource.evidence_fragment.is_some() || resource.display.title.is_some();
                if !readable {
                    annotation = None;
                }
                let stage = annotation
                    .as_ref()
                    .and_then(|v| v["main_stage"].as_str())
                    .unwrap_or("pending")
                    .to_owned();
                let strings = |field: &str| {
                    annotation
                        .as_ref()
                        .and_then(|v| v[field].as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let path = annotation
                    .as_ref()
                    .and_then(|v| v["path"].as_str())
                    .unwrap_or("unknown")
                    .to_owned();
                works.push(TopicMapWork {
                    work_ref: reference,
                    platform: resource.identity.platform,
                    content_external_id: resource.identity.content_external_id,
                    title: resource.display.title,
                    title_source: resource.display.title_source,
                    author_external_id: author,
                    creator_display_name: resource.display.creator_display_name,
                    published_at: resource.display.published_at,
                    published_at_source_text: resource.display.published_at_source_text,
                    published_at_precision: resource.display.published_at_precision,
                    likes: resource.display.engagement.like_count,
                    comments: resource.display.engagement.comment_count,
                    collects: resource.display.engagement.collect_count,
                    shares: resource.display.engagement.share_count,
                    follower_count: follower,
                    own,
                    own_breakout: own && breakouts.contains(&reference),
                    readable,
                    usage_roles: roles
                        .get(&reference)
                        .map(|r| r.iter().cloned().collect())
                        .unwrap_or_default(),
                    topic_refs: Vec::new(),
                    main_stage: stage,
                    involved_stages: strings("involved_stages"),
                    overlays: strings("overlays"),
                    path,
                    annotation,
                    research: None,
                    author_research_status: None,
                    media: resource.media,
                    preview: serde_json::to_value(resource.preview)
                        .map_err(|e| TopicMapError::Source(e.to_string()))?,
                    source_manifest,
                    evidence_fragment: resource
                        .evidence_fragment
                        .map(serde_json::to_value)
                        .transpose()
                        .map_err(|e| TopicMapError::Source(e.to_string()))?,
                });
            }
        }
    }
    let operation_refs: Vec<_> = works
        .iter()
        .filter(|w| w.readable)
        .map(|w| w.work_ref)
        .collect();
    let operation_facts = super::operations::read_in(tx, &operation_refs, scope.domain_ref).await?;
    for work in &mut works {
        work.own |= operation_facts.contains_key(&work.work_ref);
        work.own_breakout = work.own && breakouts.contains(&work.work_ref);
    }
    let rules:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('domainRef',domain_ref,'platform',platform,'likeThreshold',like_threshold,'version',version,'ruleRef',rule_ref) FROM (SELECT DISTINCT ON(domain_ref,platform) * FROM linggan_topic_map_performance_rule WHERE ($1::uuid IS NULL OR domain_ref=$1) ORDER BY domain_ref,platform,version DESC) current").bind(scope.domain_ref).fetch_all(&mut **tx).await?;
    let rows=sqlx::query("SELECT t.topic_ref,t.canonical_key,d.definition_ref,d.version,d.display_name,d.definition_text,d.lifecycle_state,b.domain_ref,b.parent_topic_ref,b.version AS binding_version,array(SELECT m.work_public_ref FROM linggan_topic_classification_run r JOIN linggan_topic_material_member m USING(classification_run_ref) WHERE r.definition_ref=d.definition_ref AND r.run_kind='human_adjudicated' ORDER BY m.ordinal) AS members FROM linggan_topic_workspace t JOIN LATERAL(SELECT * FROM linggan_topic_definition d WHERE d.topic_ref=t.topic_ref ORDER BY version DESC LIMIT 1)d ON true LEFT JOIN LATERAL(SELECT * FROM linggan_topic_map_binding b WHERE b.topic_ref=t.topic_ref ORDER BY version DESC LIMIT 1)b ON true WHERE ($1::uuid IS NULL OR b.domain_ref=$1) ORDER BY d.display_name").bind(scope.domain_ref).fetch_all(&mut **tx).await?;
    let mut topics: Vec<TopicMapTopic> = rows
        .iter()
        .map(|r| TopicMapTopic {
            topic_ref: r.get("topic_ref"),
            canonical_key: r.get("canonical_key"),
            domain_ref: r.get("domain_ref"),
            definition_ref: r.get("definition_ref"),
            definition_version: r.get("version"),
            display_name: r.get("display_name"),
            definition_text: r.get("definition_text"),
            lifecycle_state: r.get("lifecycle_state"),
            parent_topic_ref: r.get("parent_topic_ref"),
            binding_version: r.get("binding_version"),
            direct_work_refs: r
                .get::<Vec<Uuid>, _>("members")
                .into_iter()
                .filter(|r| seen.contains(r))
                .collect(),
            work_refs: Vec::new(),
            statistics: Value::Null,
            journey: Value::Null,
            core: json!({}),
        })
        .collect();
    let structure_ready: bool =
        sqlx::query_scalar("SELECT to_regclass('linggan_topic_map_structure_source')IS NOT NULL")
            .fetch_one(&mut **tx)
            .await?;
    if structure_ready {
        let replaced: Vec<Uuid> =
            sqlx::query_scalar("SELECT topic_ref FROM linggan_topic_map_structure_source")
                .fetch_all(&mut **tx)
                .await?;
        for topic in &mut topics {
            if replaced.contains(&topic.topic_ref) {
                topic.lifecycle_state = "superseded".into();
            }
        }
    }
    let candidates = attach_research(
        tx,
        scope.domain_ref,
        &mut works,
        &mut topics,
        page_snapshot.as_ref(),
    )
    .await?;
    // Accepted, evidenced classifications extend membership without replacing a definition.
    for t in &mut topics {
        for w in &works {
            if w.annotation.as_ref().is_some_and(|v| {
                v["topic_ref"].as_str() == Some(&t.topic_ref.to_string())
                    && v["definition_ref"].as_str() == Some(&t.definition_ref.to_string())
            }) && !t.direct_work_refs.contains(&w.work_ref)
            {
                t.direct_work_refs.push(w.work_ref)
            }
        }
    }
    for index in 0..topics.len() {
        let mut descendants = HashSet::from([topics[index].topic_ref]);
        loop {
            let before = descendants.len();
            for t in &topics {
                if t.parent_topic_ref.is_some_and(|p| descendants.contains(&p)) {
                    descendants.insert(t.topic_ref);
                }
            }
            if descendants.len() == before {
                break;
            }
        }
        topics[index].work_refs = topics
            .iter()
            .filter(|t| descendants.contains(&t.topic_ref))
            .flat_map(|t| t.direct_work_refs.iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
    }
    for w in &mut works {
        w.topic_refs = topics
            .iter()
            .filter(|t| t.work_refs.contains(&w.work_ref))
            .map(|t| t.topic_ref)
            .collect();
    }
    let dates: Value = json!(
        works
            .iter()
            .map(|w| json!({"work_ref":w.work_ref,"published_at":w.published_at}))
            .collect::<Vec<_>>()
    );
    let windows = sqlx::query_as::<_, (i32, Uuid)>(
        "SELECT days,work_ref
         FROM jsonb_to_recordset($1) AS input(work_ref uuid,published_at timestamptz)
         CROSS JOIN (VALUES (7),(30),(90)) AS windows(days)
         WHERE published_at >= $2::timestamptz-(days*interval '1 day')
           AND published_at <= $2::timestamptz",
    )
    .bind(dates)
    .bind(&as_of)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .fold(
        HashMap::<_, HashSet<_>>::new(),
        |mut windows, (days, work)| {
            windows.entry(days).or_default().insert(work);
            windows
        },
    );
    let alternatives = read_alternatives(tx, scope.domain_ref).await?;
    let changes = read_changes(tx, scope.domain_ref, &topics, &seen).await?;
    Ok(QualifiedTopicMap {
        as_of,
        domains,
        topics,
        works,
        core_states,
        material_states,
        operation_facts,
        rules,
        candidates,
        alternatives,
        changes,
        own_creators,
        windows,
    })
}

async fn read_changes(
    tx: &mut Transaction<'_, Postgres>,
    domain: Option<Uuid>,
    topics: &[TopicMapTopic],
    seen: &HashSet<Uuid>,
) -> Result<Vec<Value>, TopicMapError> {
    let mut changes:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('topicRef',t.topic_ref,'definitionRef',d.definition_ref,'definitionVersion',d.version,'lastViewedDefinitionRef',v.definition_ref,'lastViewedAt',v.created_at::text,'structureChanged',v.definition_ref IS NOT NULL AND v.definition_ref<>d.definition_ref,'notViewed',v.definition_ref IS NULL,'lastViewedWorkRefs',v.observed_work_refs) FROM linggan_topic_workspace t JOIN LATERAL(SELECT * FROM linggan_topic_definition WHERE topic_ref=t.topic_ref ORDER BY version DESC LIMIT 1)d ON true LEFT JOIN LATERAL(SELECT * FROM linggan_topic_map_viewed WHERE topic_ref=t.topic_ref AND ($1::uuid IS NULL OR domain_ref=$1) ORDER BY created_at DESC LIMIT 1)v ON true WHERE t.topic_ref=ANY($2)").bind(domain).bind(topics.iter().map(|t|t.topic_ref).collect::<Vec<_>>()).fetch_all(&mut **tx).await?;
    // A past view is an audit fact, not a grant to see a withdrawn work.
    for change in &mut changes {
        if let Some(viewed) = change["lastViewedWorkRefs"].as_array_mut() {
            viewed.retain(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<Uuid>().ok())
                    .is_some_and(|id| seen.contains(&id))
            });
        }
    }
    Ok(changes)
}

impl QualifiedTopicMap {
    /// Topic, journey and date filters operate on one qualified source revision.
    pub(super) fn project(&self, q: &TopicMapQuery) -> Result<TopicMapSnapshot, TopicMapError> {
        self.project_with_changes(q, &self.changes)
    }

    pub(super) async fn current_changes(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        domain: Option<Uuid>,
    ) -> Result<Vec<Value>, TopicMapError> {
        let seen = self.works.iter().map(|work| work.work_ref).collect();
        read_changes(tx, domain, &self.topics, &seen).await
    }

    pub(super) fn project_with_changes(
        &self,
        q: &TopicMapQuery,
        changes: &[Value],
    ) -> Result<TopicMapSnapshot, TopicMapError> {
        let works = &self.works;
        let mut topics = self.topics.clone();
        let rules = &self.rules;
        let operation_facts = &self.operation_facts;
        let all_history_own: Vec<_> = works.iter().filter(|w| w.own).collect();
        let history_own_published = all_history_own
            .iter()
            .filter(|w| w.published_at.is_some() || w.published_at_source_text.is_some())
            .count();
        let history_own_unknown = all_history_own.len() - history_own_published;
        let history_own_refs: Vec<_> = all_history_own.iter().map(|w| w.work_ref).collect();
        let empty = HashSet::new();
        let window_refs = q
            .window_days
            .map(|days| self.windows.get(&days).unwrap_or(&empty));
        let reference_days = q.reference_window_days.unwrap_or(30);
        let recent: HashSet<Uuid> = if reference_days == 0 {
            works.iter().map(|work| work.work_ref).collect()
        } else {
            self.windows
                .get(&reference_days)
                .cloned()
                .unwrap_or_default()
        };
        let selected_refs = if let Some(topic) = q.topic_ref {
            Some(
                topics
                    .iter()
                    .find(|t| t.topic_ref == topic)
                    .ok_or(TopicMapError::NotFound)?
                    .work_refs
                    .iter()
                    .copied()
                    .collect::<HashSet<_>>(),
            )
        } else {
            None
        };
        let included = |w: &&TopicMapWork| {
            window_refs.is_none_or(|refs| refs.contains(&w.work_ref))
                && q.overlay.as_ref().is_none_or(|p| w.overlays.contains(p))
                && q.path
                    .as_ref()
                    .is_none_or(|p| &w.path == p || w.path == "both")
        };
        for t in &mut topics {
            let tw: Vec<_> = works
                .iter()
                .filter(|w| t.work_refs.contains(&w.work_ref))
                .filter(included)
                .collect();
            t.statistics = statistics(&tw, rules);
            t.statistics["operations"] = super::operations::summarize(operation_facts, &tw);
            let history: Vec<_> = works
                .iter()
                .filter(|w| t.work_refs.contains(&w.work_ref) && w.own)
                .collect();
            t.statistics["ownHistoryPublishedCount"] = json!(
                history
                    .iter()
                    .filter(|w| w.published_at.is_some() || w.published_at_source_text.is_some())
                    .count()
            );
            t.statistics["ownHistoryPublicationUnknownCount"] = json!(
                history
                    .iter()
                    .filter(|w| w.published_at.is_none() && w.published_at_source_text.is_none())
                    .count()
            );
            t.statistics["ownHistoryBreakoutCount"] =
                json!(history.iter().filter(|w| w.own_breakout).count());
            t.statistics["ownHistoricalWorkRefs"] =
                json!(history.iter().map(|w| w.work_ref).collect::<Vec<_>>());
            t.statistics["recentLowFollowerHighLikeCount"] = json!(
                works
                    .iter()
                    .filter(|w| t.work_refs.contains(&w.work_ref)
                        && recent.contains(&w.work_ref)
                        && !w.own
                        && w.follower_count.is_some_and(|f| f <= 1000)
                        && w.likes.is_some_and(|l| l >= 500))
                    .count()
            );
            t.journey = journey(&tw);
            t.work_refs = tw.iter().map(|w| w.work_ref).collect();
        }
        let selected: Vec<_> = works
            .iter()
            .filter(included)
            .filter(|w| {
                selected_refs
                    .as_ref()
                    .is_none_or(|s| s.contains(&w.work_ref))
            })
            .collect();
        let mut stats = statistics(&selected, rules);
        let operations = super::operations::summarize(operation_facts, &selected);
        stats["operations"] = operations.clone();
        let journeys = journey(&selected);
        let sources = sources(&selected, rules);
        let work_count = selected.len();
        let readable = selected.iter().filter(|w| w.readable).count();
        // Topic membership and the author's journey stage are independent: an
        // automatically assigned work may legitimately have no identified stage.
        let pending = selected.iter().filter(|w| w.topic_refs.is_empty()).count();
        let understanding = count_coverage(
            selected.iter().map(|work| &work.work_ref),
            &self.core_states,
        );
        let mut material = json!({"ready":0,"preparing":0,"blocked":0,"unknown":0});
        for work in &selected {
            use linggan_evidence::research_dossier::MaterialState;
            let state = match self.material_states.get(&work.work_ref).copied().flatten() {
                Some(MaterialState::Ready) => "ready",
                Some(MaterialState::Preparing) => "preparing",
                Some(MaterialState::Blocked) => "blocked",
                None => "unknown",
            };
            material[state] = json!(material[state].as_u64().unwrap_or(0) + 1);
        }
        let progress = json!({"totalWorkCount":work_count,"material":material,
        "understanding":understanding,"graph":{"assigned":work_count-pending,"unassigned":pending}});
        let alternatives = self
            .alternatives
            .iter()
            .filter(|a| {
                q.topic_ref.is_none_or(|topic| {
                    a["topicRef"]
                        .as_str()
                        .and_then(|reference| reference.parse().ok())
                        == Some(topic)
                })
            })
            .cloned()
            .collect();
        let mut changes = changes.to_vec();
        for change in &mut changes {
            let Some(topic) = topics
                .iter()
                .find(|t| change["topicRef"].as_str() == Some(&t.topic_ref.to_string()))
            else {
                continue;
            };
            let viewed: HashSet<Uuid> = change["lastViewedWorkRefs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().and_then(|v| v.parse().ok()))
                .collect();
            let unseen: Vec<_> = topic
                .work_refs
                .iter()
                .copied()
                .filter(|r| !viewed.contains(r))
                .collect();
            change["workSetDifferenceKnown"] = json!(change["lastViewedAt"].is_string());
            change["unviewedWorkRefs"] = json!(unseen);
            change["differenceKind"] = json!("material_or_classification_change_not_market_trend");
        }
        let mut scoped_works: Vec<_> = selected.into_iter().cloned().collect();
        scoped_works.sort_by(|a, b| {
            b.published_at
                .cmp(&a.published_at)
                .then_with(|| a.work_ref.cmp(&b.work_ref))
        });
        super::core_read::summarize_scope(&scoped_works, &mut topics);
        let candidates = super::candidate_groups::summarize(&self.candidates, &scoped_works);
        Ok(TopicMapSnapshot {
            domains: self.domains.clone(),
            material_query_key: String::new(),
            material_version: std::sync::OnceLock::new(),
            scope: json!({"operations":operations,"progress":progress,"domainRef":q.domain_ref,"topicRef":q.topic_ref,"platform":q.platform,"windowDays":q.window_days,"referenceWindowDays":reference_days,"asOf":self.as_of,"totalWorkCount":work_count,"loadedWorkCount":scoped_works.len(),"canonicalWorkCount":works.len(),"readableWorkCount":readable,"unclassifiedWorkCount":pending,"readLimit":null,"ownIdentityState":if !operation_facts.is_empty() || self.own_creators.iter().any(|v|v["active"]==true){"partial_observed"}else{"unknown"},"includeReference":q.include_reference,"ownHistoricalWorkRefs":history_own_refs,"ownHistoryPublishedCount":history_own_published,"ownHistoryPublicationUnknownCount":history_own_unknown,"recentReferenceWorkRefs":recent}),
            topics,
            works: scoped_works,
            statistics: stats,
            journey: journeys,
            sources,
            candidates,
            changes,
            alternatives,
            own_creators: self.own_creators.clone(),
            method_version: METHOD_VERSION,
            source_boundary: "已接纳且当前可读的独立作品样本；领域用途去重，非平台或市场总体。我方覆盖仅限明确身份的已观察发布历史。",
        })
    }
}

pub(crate) fn statistics(works: &[&TopicMapWork], rules: &[Value]) -> Value {
    let mut platforms = Vec::new();
    for platform in ["xhs", "douyin"] {
        let items: Vec<_> = works.iter().filter(|w| w.platform == platform).collect();
        if items.is_empty() {
            continue;
        }
        let mut likes: Vec<_> = items.iter().filter_map(|w| w.likes).collect();
        likes.sort_unstable();
        let threshold = rules
            .iter()
            .find(|r| r["platform"] == platform)
            .and_then(|r| r["likeThreshold"].as_i64());
        let mut authors = HashSet::new();
        for w in &items {
            if let Some(a) = &w.author_external_id {
                authors.insert(a);
            }
        }
        platforms.push(json!({"platform":platform,"workCount":items.len(),"knownLikeCount":likes.len(),"unknownLikeCount":items.len()-likes.len(),"medianLikes":quantile(&likes,0.5),"p90Likes":quantile(&likes,0.9),"highPerformanceCount":threshold.map(|n|items.iter().filter(|w|w.likes.is_some_and(|v|v>=n)).count()),"highPerformanceThreshold":threshold,"highPerformanceRuleVersion":rules.iter().find(|r|r["platform"]==platform).map(|r|r["version"].clone()),"highPerformanceRate":threshold.and_then(|n|(!likes.is_empty()).then(||likes.iter().filter(|v|**v>=n).count() as f64/likes.len() as f64)),"highPerformanceDenominator":likes.len(),"lowFollowerHighLikeCount":items.iter().filter(|w|w.follower_count.is_some_and(|f|f<=1000)&&w.likes.is_some_and(|l|l>=500)).count(),"lowFollowerHighLikeRule":{"maximumFollowers":1000,"minimumLikes":500},"unknownFollowerCount":items.iter().filter(|w|w.follower_count.is_none()).count(),"authorCount":authors.len()}));
    }
    let authors: HashSet<_> = works
        .iter()
        .filter_map(|w| w.author_external_id.as_ref().map(|a| (&w.platform, a)))
        .collect();
    json!({"workCount":works.len(),"platforms":platforms,"authorCount":authors.len(),"unknownAuthorCount":works.iter().filter(|w|w.author_external_id.is_none()).count(),"ownPublishedCount":works.iter().filter(|w|w.own&&(w.published_at.is_some()||w.published_at_source_text.is_some())).count(),"ownPublicationUnknownCount":works.iter().filter(|w|w.own&&w.published_at.is_none()&&w.published_at_source_text.is_none()).count(),"ownBreakoutCount":works.iter().filter(|w|w.own_breakout).count()})
}
fn quantile(values: &[i64], q: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let p = (values.len() - 1) as f64 * q;
    let lower = p.floor() as usize;
    let upper = p.ceil() as usize;
    Some(values[lower] as f64 + (values[upper] - values[lower]) as f64 * (p - lower as f64))
}
pub(crate) fn journey(works: &[&TopicMapWork]) -> Value {
    let readable: Vec<_> = works.iter().filter(|w| w.readable).collect();
    let denominator = readable.len();
    let row = |stage: &str, kind: &str| {
        let refs: Vec<_> = readable
            .iter()
            .filter(|w| match kind {
                "main" => w.main_stage == stage,
                "involved" => w.involved_stages.iter().any(|s| s == stage),
                _ => w.overlays.iter().any(|s| s == stage),
            })
            .map(|w| w.work_ref)
            .collect();
        json!({"stage":stage,"count":refs.len(),"workRefs":refs,"share":if denominator==0{None}else{Some(refs.len() as f64/denominator as f64)}})
    };
    json!({"denominator":denominator,"main":MAIN_STAGES.iter().chain(OTHER_STAGES.iter()).map(|s|row(s,"main")).collect::<Vec<_>>(),"involved":MAIN_STAGES.iter().map(|s|row(s,"involved")).collect::<Vec<_>>(),"overlays":OVERLAYS.iter().map(|s|row(s,"overlay")).collect::<Vec<_>>(),"involvedMayOverlap":true})
}
fn sources(works: &[&TopicMapWork], rules: &[Value]) -> Vec<Value> {
    let mut groups: BTreeMap<(String, Option<String>), Vec<&TopicMapWork>> = BTreeMap::new();
    for w in works {
        groups
            .entry((w.platform.clone(), w.author_external_id.clone()))
            .or_default()
            .push(w);
    }
    groups.into_iter().map(|((p,a),ws)|json!({"platform":p,"authorExternalId":a,"creatorDisplayName":ws.iter().find_map(|w|w.creator_display_name.as_ref()),"workCount":ws.len(),"workRefs":ws.iter().map(|w|w.work_ref).collect::<Vec<_>>(),"topicRefs":ws.iter().flat_map(|w|w.topic_refs.iter().copied()).collect::<BTreeSet<_>>(),"statistics":statistics(&ws,rules)})).collect()
}
async fn read_alternatives(
    tx: &mut Transaction<'_, Postgres>,
    domain: Option<Uuid>,
) -> Result<Vec<Value>, TopicMapError> {
    let rows = sqlx::query("SELECT a.alternative_ref,a.domain_ref,a.created_at::text AS time,
        array(SELECT work_public_ref FROM linggan_topic_map_alternative_evidence WHERE alternative_ref=a.alternative_ref ORDER BY work_public_ref) AS refs
        FROM linggan_topic_map_alternative a WHERE ($1::uuid IS NULL OR a.domain_ref=$1) ORDER BY created_at DESC")
        .bind(domain).fetch_all(&mut **tx).await?;
    let mut results = Vec::new();
    for row in rows {
        let alternative: Uuid = row.get("alternative_ref");
        let saved =
            super::saved::read_saved_alternative_in(tx, row.get("domain_ref"), alternative).await?;
        results.push(json!({"alternativeRef":saved.alternative_ref,"domainRef":saved.domain_ref,"topicRef":saved.topic_ref,"definitionRef":saved.definition_ref,"kind":saved.kind,"title":saved.title,"angle":saved.angle,"rationale":saved.rationale,"methodVersion":saved.method_version,"evidenceWorkRefs":row.get::<Vec<Uuid>,_>("refs"),"createdAt":row.get::<String,_>("time"),"sourceState":saved.source_state,"researchManifest":saved.research_manifest,"sourceManifests":saved.source_manifests,"trackingEnabled":false}));
    }
    Ok(results)
}

async fn attach_research(
    tx: &mut Transaction<'_, Postgres>,
    domain: Option<Uuid>,
    works: &mut [TopicMapWork],
    topics: &mut [TopicMapTopic],
    page_snapshot: Option<&PageSnapshot>,
) -> Result<Vec<Value>, TopicMapError> {
    let installed: bool =
        sqlx::query_scalar("SELECT to_regclass('linggan_topic_research_result')IS NOT NULL")
            .fetch_one(&mut **tx)
            .await?;
    let candidates = Vec::new();
    // All annotations, including human entries, lose applicability when cited fragments change.
    let domains: Vec<Uuid> = sqlx::query_scalar(
        "SELECT domain_ref FROM observation_domain WHERE ($1::uuid IS NULL OR domain_ref=$1)",
    )
    .bind(domain)
    .fetch_all(&mut **tx)
    .await?;
    let memberships=sqlx::query("SELECT topic_ref,definition_ref,work_public_ref,evidence_citations FROM linggan_topic_map_membership WHERE method_version<>'topic-map.research.v2' AND ($1::uuid IS NULL OR domain_ref=$1)").bind(domain).fetch_all(&mut **tx).await?;
    let referenced: Vec<_> = works
        .iter()
        .filter(|w| w.annotation.is_some())
        .map(|w| w.work_ref)
        .chain(
            memberships
                .iter()
                .map(|r| r.get::<Uuid, _>("work_public_ref")),
        )
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut canonical = HashMap::new();
    if !referenced.is_empty() {
        for d in domains {
            let scope = serde_json::from_value(json!({"domain":d}))
                .map_err(|e| TopicMapError::Source(e.to_string()))?;
            let data =
                linggan_evidence::creator_discovery::load_for_works_in(tx, &scope, &referenced)
                    .await
                    .map_err(|e| TopicMapError::Source(e.to_string()))?;
            for w in data.works {
                canonical.insert(w.work_ref, w.fragments);
            }
        }
    }
    for w in works.iter_mut() {
        if let Some(annotation) = w.annotation.as_ref() {
            let valid = canonical.get(&w.work_ref).is_some_and(|fragments| {
                annotation["evidence_citations"]
                    .as_array()
                    .is_some_and(|citations| {
                        !citations.is_empty()
                            && citations.iter().all(|c| {
                                fragments.iter().any(|f| {
                                    c["fragmentId"].as_str() == Some(&f.fragment_id)
                                        && c["sourceRef"].as_str()
                                            == Some(&f.source_ref.to_string())
                                        && c["field"].as_str() == Some(&f.field)
                                })
                            })
                    })
            }) && annotation["definition_ref"]
                .as_str()
                .is_none_or(|def| topics.iter().any(|t| t.definition_ref.to_string() == def));
            if !valid {
                w.annotation = None;
                w.main_stage = "pending".into();
                w.involved_stages.clear();
                w.overlays.clear();
                w.path = "unknown".into();
            }
        }
    }
    for row in memberships {
        let reference: Uuid = row.get("work_public_ref");
        let def: Uuid = row.get("definition_ref");
        let topic: Uuid = row.get("topic_ref");
        let citations: Value = row.get("evidence_citations");
        let valid = canonical.get(&reference).is_some_and(|fragments| {
            citations.as_array().is_some_and(|cs| {
                !cs.is_empty()
                    && cs.iter().all(|c| {
                        fragments.iter().any(|f| {
                            c["fragmentId"].as_str() == Some(&f.fragment_id)
                                && c["sourceRef"].as_str() == Some(&f.source_ref.to_string())
                        })
                    })
            })
        });
        if valid {
            if let Some(t) = topics
                .iter_mut()
                .find(|t| t.topic_ref == topic && t.definition_ref == def)
            {
                if !t.direct_work_refs.contains(&reference)
                    && works.iter().any(|w| w.work_ref == reference && w.readable)
                {
                    t.direct_work_refs.push(reference);
                }
            }
        }
    }
    if !installed {
        return Ok(candidates);
    }
    super::core_read::attach_windows(tx, domain, works, topics, page_snapshot).await
}

type OverviewPage = (
    Vec<linggan_evidence::WorkResource>,
    BTreeMap<Uuid, &'static str>,
);

async fn overview_page(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    references: &[Uuid],
    cutoff: &str,
    history: Option<&crate::ai_foundation::content_understanding::CoreHistory>,
) -> Result<OverviewPage, TopicMapError> {
    if references.is_empty() {
        return Ok((Vec::new(), BTreeMap::new()));
    }
    let page = linggan_evidence::read_work_resource_overviews_in(tx, domain, references, cutoff)
        .await
        .map_err(|e| TopicMapError::Source(e.to_string()))?;
    let allowed: Vec<_> = page
        .items
        .iter()
        .map(|item| item.identity.public_ref)
        .collect();
    let states = coverage_from_dossiers(tx, &allowed, cutoff, page.dossiers, history)
        .await
        .map_err(|e| TopicMapError::Source(e.to_string()))?;
    Ok((page.items, states))
}
