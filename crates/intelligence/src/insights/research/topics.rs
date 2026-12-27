//! Shared editorial topics are a current projection of accepted reader tasks.
//! One task frame can have several evidence-backed approaches in a domain.
mod confirm;
pub use confirm::{Confirm, confirm};
mod projection;
mod promotion;
#[cfg(test)]
mod tests;

use super::{
    read::{self, ReadError},
    read_graph, scope,
};
use crate::{insights::discovery::Viewer, research_text::content_hash};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    pub domain_ref: Option<Uuid>,
    pub profile_ref: Option<Uuid>,
    pub bookmarked: bool,
    pub limit: Option<usize>,
    #[serde(skip_serializing)]
    pub cursor: Option<String>,
}

impl Search {
    pub fn valid(&self) -> bool {
        (1..=60).contains(&self.limit.unwrap_or(6))
            && self.cursor.as_ref().is_none_or(|value| value.len() <= 160)
    }
}

struct Task {
    revision: Uuid,
    profile: Uuid,
    domain: Uuid,
    reviewed: bool,
    actor: Option<Uuid>,
}

#[derive(Default)]
struct Group {
    bookmarked: bool,
    tasks: Vec<Task>,
}

struct Access<'a> {
    viewer: &'a Viewer,
    allowed_domains: Vec<Uuid>,
    topic_domains: Vec<Uuid>,
}

impl<'a> Access<'a> {
    async fn new(
        conn: &mut PgConnection,
        viewer: &'a Viewer,
        filter: &Search,
    ) -> Result<Self, ReadError> {
        let mut allowed_domains =
            scope::authorized_domains(conn, viewer.member, &viewer.domains).await?;
        allowed_domains.sort_unstable();
        let mut topic_domains = allowed_domains.clone();
        if let Some(domain) = filter.domain_ref {
            if !allowed_domains.contains(&domain) {
                return Err(ReadError::Forbidden);
            }
            topic_domains.retain(|d| *d == domain);
        }
        if let Some(requested) = filter.profile_ref {
            let profile = read::profile(
                conn,
                viewer.member,
                viewer.members.as_deref(),
                &topic_domains,
                requested,
            )
            .await?;
            if !profile.enabled() || profile.for_expression() {
                return Err(ReadError::NotVisible);
            }
            topic_domains = vec![profile.domain];
        }
        Ok(Self {
            viewer,
            allowed_domains,
            topic_domains,
        })
    }

    fn cursor(&self, filter: &Search, id: Uuid) -> String {
        let fingerprint = content_hash(
            &json!([
                "insights.topics.cursor.v1",
                self.viewer.member,
                self.viewer.members,
                self.allowed_domains,
                filter,
                id
            ])
            .to_string(),
        );
        json!([fingerprint, id]).to_string()
    }

    fn after(&self, filter: &Search) -> Result<Option<Uuid>, ReadError> {
        let Some(cursor) = &filter.cursor else {
            return Ok(None);
        };
        let (_, id): (String, Uuid) =
            serde_json::from_str(cursor).map_err(|_| ReadError::VersionChanged)?;
        (self.cursor(filter, id) == *cursor)
            .then_some(Some(id))
            .ok_or(ReadError::VersionChanged)
    }

    async fn page(
        &self,
        conn: &mut PgConnection,
        filter: &Search,
        topic: Option<Uuid>,
        after: Option<Uuid>,
        limit: i64,
    ) -> sqlx::Result<(Option<Uuid>, Vec<Value>)> {
        let rows = sqlx::query(include_str!("topics/tasks.sql"))
            .bind(&self.topic_domains)
            .bind(topic.as_ref().map(std::slice::from_ref))
            .bind(filter.profile_ref)
            .bind(filter.bookmarked)
            .bind(self.viewer.member)
            .bind(after)
            .bind(limit)
            .bind(&[] as &[String])
            .fetch_all(&mut *conn)
            .await?;
        let mut groups = BTreeMap::<Uuid, Group>::new();
        let mut roots = BTreeSet::<Uuid>::new();
        for row in rows {
            let revision = row.try_get("revision_ref")?;
            roots.insert(revision);
            let group = groups.entry(row.try_get("topic_ref")?).or_default();
            group.bookmarked = row.try_get("bookmarked")?;
            group.tasks.push(Task {
                revision,
                profile: row.try_get("profile_ref")?,
                domain: row.try_get("domain_ref")?,
                reviewed: row.try_get::<&str, _>("origin")? == "reviewed",
                actor: row.try_get("actor_ref")?,
            });
        }
        let tail = groups.last_key_value().map(|(id, _)| *id);
        if groups.is_empty() {
            return Ok((tail, Vec::new()));
        }

        let roots = roots.into_iter().collect::<Vec<_>>();
        let revisions = read_graph::load(conn, None, &roots).await?;
        let evidence_refs = revisions
            .iter()
            .flat_map(|row| row.edges.iter().filter_map(|edge| edge.evidence_ref))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let evidence = read::load_evidence(conn, &self.allowed_domains, &evidence_refs).await?;
        let operating = scope::SourceScope {
            purpose: Some("operating".into()),
            role: "primary".into(),
            read_enabled: true,
        };
        let mut graph = read_graph::Graph {
            domain: Uuid::nil(),
            scope: &operating,
            revisions: revisions.iter().map(|row| (row.reference, row)).collect(),
            evidence: &evidence,
            domains: &self.allowed_domains,
        };
        let mut visible = Vec::new();
        for (id, group) in &groups {
            graph.domain = group.tasks[0].domain;
            if let Some(group) = projection::prove(*id, group, &graph, filter.profile_ref) {
                visible.push(group);
            }
        }
        let profiles = visible
            .iter()
            .flat_map(|group| group.work_profiles().iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let works = promotion::works(conn, &profiles).await?;
        let vote_refs = visible
            .iter()
            .flat_map(|group| group.vote_refs().keys().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let utterances = promotion::utterances(conn, &vote_refs).await?;
        let theme_refs = visible
            .iter()
            .flat_map(|group| group.theme_refs().iter().copied())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let themes = if theme_refs.is_empty() {
            BTreeMap::new()
        } else {
            sqlx::query_as::<_, (Uuid, Uuid, String)>(include_str!("topics/themes.sql"))
                .bind(&theme_refs)
                .bind(&self.topic_domains)
                .fetch_all(&mut *conn)
                .await?
                .into_iter()
                .map(|(topic, domain, name)| ((topic, domain), name))
                .collect()
        };
        let items = visible
            .into_iter()
            .map(|group| group.project(&evidence, &works, &utterances, &themes))
            .collect();
        Ok((tail, items))
    }
}

pub async fn list(viewer: &Viewer, filter: &Search) -> Result<Value, ReadError> {
    if !filter.valid() {
        return Err(ReadError::Invalid);
    }
    let mut tx = begin(viewer).await?;
    let access = Access::new(&mut tx, viewer, filter).await?;
    let limit = filter.limit.unwrap_or(6);
    let mut after = access.after(filter)?;
    let mut items = Vec::new();
    let mut next_cursor = None;
    let mut last = None;
    'pages: loop {
        let (tail, page) = access.page(&mut tx, filter, None, after, 12).await?;
        for mut detail in page {
            if items.len() == limit {
                next_cursor = last.map(|id| access.cursor(filter, id));
                break 'pages;
            }
            last = serde_json::from_value(detail["topic_ref"].clone()).ok();
            if let Some(summary) = detail.as_object_mut() {
                for key in ["angles", "evidence", "paths", "changes"] {
                    summary.remove(key);
                }
            }
            items.push(detail);
        }
        let Some(tail) = tail else {
            break;
        };
        after = Some(tail);
    }
    tx.commit().await?;
    Ok(json!({"items":items,"next_cursor":next_cursor}))
}

pub async fn detail(viewer: &Viewer, topic: Uuid) -> Result<Value, ReadError> {
    let mut tx = begin(viewer).await?;
    let result = load(&mut tx, viewer, topic).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn load(
    conn: &mut PgConnection,
    viewer: &Viewer,
    topic: Uuid,
) -> Result<Value, ReadError> {
    let filter = Search::default();
    let access = Access::new(conn, viewer, &filter).await?;
    let (_, mut items) = access.page(conn, &filter, Some(topic), None, 1).await?;
    items.pop().ok_or(ReadError::NotVisible)
}

async fn begin(viewer: &Viewer) -> sqlx::Result<sqlx::Transaction<'_, sqlx::Postgres>> {
    let mut tx = viewer.db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
    Ok(tx)
}
