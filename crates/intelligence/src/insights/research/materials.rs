//! Member-visible reader materials. Never project unverified payloads or source identities.
use super::{
    read::{self, ReadError},
    read_graph, scope,
};
use crate::{insights::discovery::Viewer, research_text::content_hash};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

mod coverage;
mod projection;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    pub profile_ref: Option<Uuid>,
    pub domain_ref: Option<Uuid>,
    pub q: Option<String>,
    pub field: Option<Field>,
    pub bookmarked: bool,
    pub counter: bool,
    pub limit: Option<usize>,
    #[serde(skip_serializing)]
    pub cursor: Option<String>,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Quote,
    Action,
    Scene,
    Topic,
    Work,
}
impl Search {
    pub fn valid(&self) -> bool {
        (1..=60).contains(&self.limit.unwrap_or(20))
            && self
                .q
                .as_ref()
                .is_none_or(|q| q.chars().count() <= 200 && !q.contains('\0'))
            && self.cursor.as_ref().is_none_or(|c| c.len() <= 512)
    }
}
#[derive(Default)]
struct Position {
    time: Option<String>,
    id: Option<Uuid>,
}
struct Access<'a> {
    viewer: &'a Viewer,
    domains: Vec<Uuid>,
}
impl Access<'_> {
    fn cursor(&self, filter: &Search, pos: &Position) -> String {
        let hash = content_hash(
            &json!([
                self.viewer.member,
                self.viewer.members,
                self.domains,
                filter,
                pos.time,
                pos.id
            ])
            .to_string(),
        );
        json!([hash, pos.time, pos.id]).to_string()
    }
    fn start(&self, filter: &Search) -> Result<Position, ReadError> {
        let Some(cursor) = &filter.cursor else {
            return Ok(Position::default());
        };
        let (_, time, id): (String, String, Uuid) =
            serde_json::from_str(cursor).map_err(|_| ReadError::VersionChanged)?;
        let pos = Position {
            time: Some(time),
            id: Some(id),
        };
        if self.cursor(filter, &pos) != *cursor {
            return Err(ReadError::VersionChanged);
        }
        Ok(pos)
    }
    async fn candidates(
        &self,
        conn: &mut PgConnection,
        q: &Search,
        exact: Option<Uuid>,
        evidence: Option<&[Uuid]>,
        measure: bool,
        pos: &Position,
    ) -> sqlx::Result<Vec<PgRow>> {
        sqlx::query(include_str!("materials/candidates.sql"))
            .bind(self.viewer.member)
            .bind(&self.domains)
            .bind(q.profile_ref)
            .bind(exact)
            .bind(q.bookmarked && !measure)
            .bind(&pos.time)
            .bind(pos.id)
            // JSON escapes may split an otherwise continuous literal. Check those
            // queries only in the proof-filtered projection, as with profile counts.
            .bind(q.q.as_deref().filter(|v| {
                !measure && !v.contains(['"', '\\']) && !v.chars().any(char::is_control)
            }))
            .bind(evidence)
            .fetch_all(&mut *conn)
            .await
    }
    async fn page(
        &self,
        conn: &mut PgConnection,
        q: &Search,
        exact: Option<Uuid>,
        evidence: Option<&[Uuid]>,
    ) -> Result<Value, ReadError> {
        let start = self.start(q)?;
        let mut pos = Position::default();
        let mut items = Vec::new();
        let measure = q.profile_ref.is_some() && exact.is_none();
        let mut visible = coverage::Visible::default();
        let mut skip_until = if measure {
            start.id
        } else {
            pos = start;
            None
        };
        let mut next = None;
        let limit = if evidence.is_some() {
            usize::MAX
        } else {
            q.limit.unwrap_or(20)
        };
        'pages: loop {
            let rows = self
                .candidates(conn, q, exact, evidence, measure, &pos)
                .await?;
            if rows.is_empty() {
                break;
            }
            let mut roots = Vec::new();
            for row in &rows {
                roots.push(row.try_get::<Uuid, _>("revision_ref")?);
                roots.extend(row.try_get::<Vec<Uuid>, _>("tasks")?)
            }
            let revisions = read_graph::load(conn, None, &roots).await?;
            let refs = revisions
                .iter()
                .flat_map(|r| r.edges.iter().filter_map(|e| e.evidence_ref))
                .collect::<Vec<_>>();
            let evidence = read::load_evidence(conn, &self.domains, &refs).await?;
            let operating = scope::SourceScope {
                purpose: Some("operating".into()),
                role: "primary".into(),
                read_enabled: true,
            };
            let mut graph = read_graph::Graph {
                domain: Uuid::nil(),
                scope: &operating,
                revisions: revisions.iter().map(|r| (r.reference, r)).collect(),
                evidence: &evidence,
                domains: &self.domains,
            };
            for row in &rows {
                let id = row.try_get::<Uuid, _>("revision_ref")?;
                let r = graph.revisions[&id];
                graph.domain = r.domain;
                if let Some(item) = projection::item(row, r, &graph)? {
                    if measure {
                        visible.add(&item, &graph);
                    }
                    if skip_until.is_none()
                        && next.is_none()
                        && (!q.bookmarked || item["bookmarked"] == true)
                        && projection::matches(q, &item)
                    {
                        if items.len() == limit {
                            next = Some(self.cursor(q, &pos));
                            if !measure {
                                break 'pages;
                            }
                        } else {
                            items.push(item);
                        }
                    }
                }
                if skip_until == Some(id) {
                    skip_until = None;
                }
                pos = Position {
                    time: Some(r.recorded_at.clone()),
                    id: Some(id),
                };
            }
            if rows.len() < 48 {
                break;
            }
        }
        if skip_until.is_some() {
            return Err(ReadError::VersionChanged);
        }
        let counts = if let Some(id) = q.profile_ref {
            coverage::read(conn, id, &visible).await?
        } else {
            Value::Null
        };
        Ok(json!({"items":items,"next_cursor":next,"coverage":counts}))
    }
}

async fn access<'a>(
    conn: &mut PgConnection,
    viewer: &'a Viewer,
    q: &Search,
) -> Result<Access<'a>, ReadError> {
    let mut domains = scope::authorized_domains(conn, viewer.member, &viewer.domains).await?;
    domains.sort_unstable();
    if let Some(domain) = q.domain_ref {
        if !domains.contains(&domain) {
            return Err(ReadError::Forbidden);
        }
        domains.retain(|d| *d == domain);
    }
    if let Some(id) = q.profile_ref {
        let p = read::profile(conn, viewer.member, viewer.members.as_deref(), &domains, id).await?;
        if !p.enabled() || p.for_expression() {
            return Err(ReadError::NotVisible);
        }
        domains = vec![p.domain];
    }
    Ok(Access { viewer, domains })
}

async fn begin(viewer: &Viewer) -> sqlx::Result<sqlx::Transaction<'_, sqlx::Postgres>> {
    let mut tx = viewer.db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
    Ok(tx)
}

pub async fn list(viewer: &Viewer, q: &Search) -> Result<Value, ReadError> {
    let mut tx = begin(viewer).await?;
    let scope = access(&mut tx, viewer, q).await?;
    let result = scope.page(&mut tx, q, None, None).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn current_in(
    conn: &mut PgConnection,
    viewer: &Viewer,
    id: Uuid,
    revision: Uuid,
) -> Result<Value, ReadError> {
    let filter = Search::default();
    let scope = access(conn, viewer, &filter).await?;
    let item = scope.page(conn, &filter, Some(id), None).await?["items"]
        .as_array_mut()
        .and_then(Vec::pop)
        .ok_or(ReadError::NotVisible)?;
    if item["revision_ref"] != json!(revision) {
        return Err(ReadError::VersionChanged);
    }
    Ok(item)
}

/// All three actions share current-source checks, including a bookmark removal via an old link.
pub async fn material(
    viewer: &Viewer,
    id: Uuid,
    revision: Uuid,
    save: Option<bool>,
) -> Result<Value, ReadError> {
    let mut tx = begin(viewer).await?;
    let mut item = current_in(&mut tx, viewer, id, revision).await?;
    if let Some(save) = save {
        if save {
            sqlx::query("INSERT INTO insights_reader_bookmark(member_ref,object_ref,revision_ref) VALUES($1,$2,$3)
 ON CONFLICT(member_ref,object_ref) DO UPDATE SET revision_ref=$3,removed_at=NULL,bookmarked_at=scope_001_now()
 WHERE insights_reader_bookmark.removed_at IS NOT NULL OR insights_reader_bookmark.revision_ref<>$3")
 .bind(viewer.member).bind(id).bind(revision).execute(&mut *tx).await?;
        } else {
            sqlx::query("UPDATE insights_reader_bookmark SET removed_at=scope_001_now() WHERE member_ref=$1 AND object_ref=$2 AND removed_at IS NULL")
 .bind(viewer.member).bind(id).execute(&mut *tx).await?;
        }
        item = json!({"material_ref":id,"revision_ref":revision,"bookmarked":save});
    }
    tx.commit().await?;
    Ok(item)
}

// A topic may cite a reader without having a published reader material.
// Reuse the authorized material projection, never manufacture a reader_quote from text.
pub(super) async fn bind_topic_quotes(
    conn: &mut PgConnection,
    viewer: &Viewer,
    domain: Uuid,
    refs: &[Uuid],
    topic: &mut Value,
) -> Result<(), ReadError> {
    if refs.is_empty() {
        return Ok(());
    }
    let filter = Search {
        domain_ref: Some(domain),
        ..Default::default()
    };
    let scope = access(conn, viewer, &filter).await?;
    let page = scope.page(conn, &filter, None, Some(refs)).await?;
    let mut pins = std::collections::BTreeMap::new();
    for m in page["items"].as_array().into_iter().flatten() {
        for q in m["quotes"].as_array().into_iter().flatten() {
            if let Some(key) = q["evidence_ref"].as_str() {
                pins.entry(key).or_insert(m);
            }
        }
    }
    for e in topic["evidence"].as_array_mut().into_iter().flatten() {
        if let Some(m) = e["evidence_ref"].as_str().and_then(|key| pins.get(key))
            && m["profile_ref"] == e["profile_ref"]
            && e["role"] != "expression"
        {
            e["material_ref"] = m["material_ref"].clone();
            e["material_revision_ref"] = m["revision_ref"].clone();
        }
    }
    Ok(())
}
