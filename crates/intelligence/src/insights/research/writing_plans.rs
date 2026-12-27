//! Member-owned working documents with live, separately authorized source projections.
mod document;
mod sources;

use super::read::ReadError;
use crate::{insights::discovery::Viewer, research_text::content_hash};
use document::Document;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Row, postgres::PgRow, types::Json};
use uuid::Uuid;

type Result<T> = std::result::Result<T, ReadError>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    domain_ref: Uuid,
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Create {
    plan_ref: Uuid,
    domain_ref: Uuid,
    title: String,
    document: Document,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    expected_revision: i32,
    title: String,
    document: Document,
}

#[derive(Serialize)]
struct Summary {
    plan_ref: Uuid,
    domain_ref: Uuid,
    revision: i32,
    title: String,
    updated_at: String,
}

#[derive(Serialize)]
pub struct Page {
    items: Vec<Summary>,
    next_cursor: Option<String>,
}

#[derive(Serialize)]
pub struct Detail {
    #[serde(flatten)]
    summary: Summary,
    document: Document,
    sources: Vec<Resolved>,
}

#[derive(Serialize)]
struct Resolved {
    material_id: Uuid,
    state: &'static str,
    title: Option<String>,
    text: Option<String>,
    context: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    evidence: Vec<serde_json::Value>,
    profile_ref: Option<Uuid>,
    editorial_use: Option<String>,
    limits: Option<String>,
    expression_only: bool,
}

impl Resolved {
    fn hidden(material_id: Uuid) -> Self {
        Self {
            material_id,
            state: "unavailable",
            title: None,
            text: None,
            context: None,
            evidence: Vec::new(),
            profile_ref: None,
            editorial_use: None,
            limits: None,
            expression_only: false,
        }
    }

    fn available(material_id: Uuid, profile_ref: Option<Uuid>) -> Self {
        Self {
            state: "available",
            profile_ref,
            ..Self::hidden(material_id)
        }
    }

    fn unavailable(&self) -> bool {
        self.state == "unavailable"
    }

    fn can_link_paragraph(&self) -> bool {
        !self.unavailable()
    }
}

fn permit(viewer: &Viewer, domain: Uuid) -> Result<()> {
    if viewer.domains.contains(&domain) {
        Ok(())
    } else {
        Err(ReadError::Forbidden)
    }
}

fn cursor_key(viewer: &Viewer, domain: Uuid, time: &str, plan: Uuid) -> String {
    content_hash(&serde_json::json!([viewer.member, domain, time, plan]).to_string())
}

const PAGE_SIZE: usize = 20;

pub async fn list(viewer: &Viewer, input: Search) -> Result<Page> {
    permit(viewer, input.domain_ref)?;
    let (at, id) = match input.cursor {
        None => (None, None),
        Some(token) if token.len() <= 256 => {
            let (key, at, id): (String, String, Uuid) =
                serde_json::from_str(&token).map_err(|_| ReadError::Invalid)?;
            if key != cursor_key(viewer, input.domain_ref, &at, id) {
                return Err(ReadError::Invalid);
            }
            (Some(at), Some(id))
        }
        Some(_) => return Err(ReadError::Invalid),
    };
    let rows = sqlx::query(
        r#"SELECT plan_ref,domain_ref,revision,title,
                  to_char(updated_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS updated_at
           FROM insights_personal_writing_plan
           WHERE owner_member_ref=$1 AND domain_ref=$2
             AND ($3::text IS NULL OR (updated_at,plan_ref)<($3::text::timestamptz,$4::uuid))
           ORDER BY updated_at DESC,plan_ref DESC LIMIT $5"#,
    )
    .bind(viewer.member)
    .bind(input.domain_ref)
    .bind(at)
    .bind(id)
    .bind((PAGE_SIZE + 1) as i64)
    .fetch_all(viewer.db.pool())
    .await?;
    let mut items = rows.iter().map(summary).collect::<sqlx::Result<Vec<_>>>()?;
    let more = items.len() > PAGE_SIZE;
    items.truncate(PAGE_SIZE);
    let next_cursor = items.last().filter(|_| more).map(|row| {
        let key = cursor_key(viewer, row.domain_ref, &row.updated_at, row.plan_ref);
        serde_json::json!([key, row.updated_at, row.plan_ref]).to_string()
    });
    Ok(Page { items, next_cursor })
}

macro_rules! fields {
    () => {
        r#"plan_ref,domain_ref,revision,title,document,
           to_char(updated_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS updated_at"#
    };
}

macro_rules! lookup {
    ($suffix:literal) => {
        concat!(
            "SELECT ",
            fields!(),
            " FROM insights_personal_writing_plan
              WHERE plan_ref=$1 AND owner_member_ref=$2 AND domain_ref=ANY($3)",
            $suffix,
        )
    };
}

struct Stored {
    summary: Summary,
    document: Document,
}

impl Stored {
    fn detail(mut self, sources: Vec<Resolved>) -> Detail {
        self.document.redact(&sources);
        Detail {
            summary: self.summary,
            document: self.document,
            sources,
        }
    }
}

fn summary(row: &PgRow) -> sqlx::Result<Summary> {
    Ok(Summary {
        plan_ref: row.try_get("plan_ref")?,
        domain_ref: row.try_get("domain_ref")?,
        revision: row.try_get("revision")?,
        title: row.try_get("title")?,
        updated_at: row.try_get("updated_at")?,
    })
}

fn stored(row: PgRow) -> sqlx::Result<Stored> {
    let summary = summary(&row)?;
    let Json(document) = row.try_get("document")?;
    Ok(Stored { summary, document })
}

async fn find(
    conn: &mut PgConnection,
    viewer: &Viewer,
    plan: Uuid,
    lock: bool,
) -> Result<Option<Stored>> {
    let query = if lock {
        lookup!(" FOR UPDATE")
    } else {
        lookup!("")
    };
    Ok(sqlx::query(query)
        .bind(plan)
        .bind(viewer.member)
        .bind(&viewer.domains)
        .fetch_optional(conn)
        .await?
        .map(stored)
        .transpose()?)
}

pub async fn get(viewer: &Viewer, plan: Uuid) -> Result<Detail> {
    let mut tx = viewer.db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let prior = find(&mut tx, viewer, plan, false)
        .await?
        .ok_or(ReadError::NotVisible)?;
    let resolved = sources::resolve(
        &mut tx,
        viewer,
        prior.summary.domain_ref,
        &prior.document,
        Some(&prior.document),
    )
    .await?;
    tx.commit().await?;
    Ok(prior.detail(resolved))
}

pub async fn create(viewer: &Viewer, mut input: Create) -> Result<Detail> {
    permit(viewer, input.domain_ref)?;
    if input.plan_ref.is_nil() || !input.document.valid(&input.title) {
        return Err(ReadError::Invalid);
    }
    let mut tx = viewer.db.pool().begin().await?;
    if let Some(prior) = find(&mut tx, viewer, input.plan_ref, false).await? {
        return existing(tx, viewer, prior, input.domain_ref).await;
    }
    let resolved =
        sources::resolve(&mut tx, viewer, input.domain_ref, &input.document, None).await?;
    input.document.check_links(None, &resolved)?;
    let inserted = sqlx::query(concat!(
        "INSERT INTO insights_personal_writing_plan(plan_ref,owner_member_ref,domain_ref,title,document)
         VALUES($1,$2,$3,$4,$5) ON CONFLICT(plan_ref) DO NOTHING RETURNING ",
        fields!(),
    ))
    .bind(input.plan_ref)
    .bind(viewer.member)
    .bind(input.domain_ref)
    .bind(input.title)
    .bind(Json(&input.document))
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = inserted else {
        let prior = find(&mut tx, viewer, input.plan_ref, false)
            .await?
            .ok_or(ReadError::NotVisible)?;
        return existing(tx, viewer, prior, input.domain_ref).await;
    };
    let result = stored(row)?.detail(resolved);
    tx.commit().await?;
    Ok(result)
}

async fn existing(
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    viewer: &Viewer,
    prior: Stored,
    domain: Uuid,
) -> Result<Detail> {
    if prior.summary.domain_ref != domain {
        return Err(ReadError::VersionChanged);
    }
    let resolved = sources::resolve(
        &mut tx,
        viewer,
        domain,
        &prior.document,
        Some(&prior.document),
    )
    .await?;
    tx.commit().await?;
    Ok(prior.detail(resolved))
}

pub async fn put(viewer: &Viewer, plan: Uuid, mut input: Save) -> Result<Detail> {
    if input.expected_revision < 1 || !input.document.valid(&input.title) {
        return Err(ReadError::Invalid);
    }
    let mut tx = viewer.db.pool().begin().await?;
    let prior = find(&mut tx, viewer, plan, true)
        .await?
        .ok_or(ReadError::NotVisible)?;
    if prior.summary.revision != input.expected_revision {
        return Err(ReadError::VersionChanged);
    }
    let domain = prior.summary.domain_ref;
    let previous = sources::resolve(
        &mut tx,
        viewer,
        domain,
        &prior.document,
        Some(&prior.document),
    )
    .await?;
    let resolved = sources::resolve(
        &mut tx,
        viewer,
        domain,
        &input.document,
        Some(&prior.document),
    )
    .await?;
    input
        .document
        .check_links(Some((&prior.document, &previous)), &resolved)?;
    if prior.document == input.document && prior.summary.title == input.title {
        tx.commit().await?;
        return Ok(prior.detail(resolved));
    }
    let row = sqlx::query(concat!(
        "UPDATE insights_personal_writing_plan
         SET revision=revision+1,title=$4,document=$5,updated_at=scope_001_now()
         WHERE plan_ref=$1 AND owner_member_ref=$2 AND revision=$3 RETURNING ",
        fields!(),
    ))
    .bind(plan)
    .bind(viewer.member)
    .bind(input.expected_revision)
    .bind(input.title)
    .bind(Json(&input.document))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ReadError::VersionChanged)?;
    let result = stored(row)?.detail(resolved);
    tx.commit().await?;
    Ok(result)
}
