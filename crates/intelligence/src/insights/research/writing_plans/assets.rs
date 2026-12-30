//! Private notes, versioned pointers and writing structures. Extracts never
//! carry source text. Reading a pointer still requires the original source API.
use super::{ReadError, Result, Viewer, permit};
use crate::creation_assets::StructuralStep;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, types::Json};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    domain_ref: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    domain_ref: Uuid,
    action: Action,
    items: Vec<Item>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Action {
    Put,
    Remove,
    Import,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Item {
    kind: String,
    key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    text: String,
    date: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Method {
    name: String,
    steps: Vec<StructuralStep>,
}

fn uuid(key: &str) -> bool {
    key.len() == 36 && Uuid::parse_str(key).is_ok()
}

fn index(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|c| c.is_ascii_digit())
}

fn pointer(key: &str) -> bool {
    let mut parts = key.split(':');
    let (Some(source), Some(id), Some(version), Some(position), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    let valid_version = match source {
        "plan" | "published" => index(version),
        "draft" | "work" => uuid(version),
        _ => false,
    };
    uuid(id)
        && valid_version
        && (uuid(position)
            || index(position)
            || position
                .split_once('.')
                .is_some_and(|(line, part)| index(line) && index(part)))
}

fn validate(command: &Command) -> Result<Vec<Uuid>> {
    let mut plans = Vec::new();
    let mut seen = HashSet::new();
    for item in &command.items {
        let kind = item.kind.as_str();
        let key = item.key.as_str();
        let valid_key = match kind {
            "note" => key.strip_prefix("note:").is_some_and(uuid),
            "extract" => pointer(key),
            "method" => !key.trim().is_empty(),
            "guide" => uuid(key),
            _ => false,
        };
        if !valid_key || key.chars().count() > 200 || !seen.insert((kind, key)) {
            return Err(ReadError::Invalid);
        }
        if command.action == Action::Remove {
            if item.value.is_some() {
                return Err(ReadError::Invalid);
            }
            continue;
        }
        let value = item.value.as_ref().ok_or(ReadError::Invalid)?;
        let valid = match kind {
            "note" => Note::deserialize(value).is_ok_and(|note| {
                !note.text.trim().is_empty()
                    && note.text.chars().count() <= 20_000
                    && !note.date.trim().is_empty()
                    && note.date.len() <= 64
            }),
            "extract" => value.as_object().is_some_and(|object| object.is_empty()),
            "method" | "guide" => {
                if kind == "guide" {
                    plans.push(Uuid::parse_str(key).map_err(|_| ReadError::Invalid)?);
                }
                Method::deserialize(value).is_ok_and(|method| {
                    !method.name.trim().is_empty()
                        && method.name.chars().count() <= 500
                        && (kind == "guide" || method.name == key)
                        && (1..=1000).contains(&method.steps.len())
                })
            }
            _ => false,
        };
        if !valid {
            return Err(ReadError::Invalid);
        }
    }
    Ok(plans)
}

async fn current(conn: &mut PgConnection, owner: Uuid, domain: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object('kind',kind,'key',asset_key,'value',value)
         FROM insights_writing_asset
         WHERE owner_member_ref=$1 AND domain_ref=$2 AND value IS NOT NULL
         ORDER BY updated_order DESC",
    )
    .bind(owner)
    .bind(domain)
    .fetch_all(conn)
    .await?)
}

pub async fn list(viewer: &Viewer, input: Search) -> Result<Vec<Value>> {
    permit(viewer, input.domain_ref)?;
    let mut conn = viewer.db.pool().acquire().await?;
    current(&mut conn, viewer.member, input.domain_ref).await
}

pub async fn change(viewer: &Viewer, command: Command) -> Result<Vec<Value>> {
    let domain = command.domain_ref;
    permit(viewer, domain)?;
    let plans = validate(&command)?;
    let mut tx = viewer.db.pool().begin().await?;
    if !plans.is_empty() {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM insights_personal_writing_plan
             WHERE owner_member_ref=$1 AND domain_ref=$2 AND plan_ref=ANY($3)",
        )
        .bind(viewer.member)
        .bind(domain)
        .bind(&plans)
        .fetch_one(&mut *tx)
        .await?;
        if count != plans.len() as i64 {
            return Err(ReadError::NotVisible);
        }
    }
    // Lists from older clients are newest first. Insert in reverse so the first
    // item receives the newest sequence number, even within one import batch.
    sqlx::query(
        "INSERT INTO insights_writing_asset(owner_member_ref,domain_ref,kind,asset_key,value)
         SELECT $1,$2,item->>'kind',item->>'key',item->'value'
         FROM jsonb_array_elements($3) WITH ORDINALITY AS items(item,position)
         ORDER BY position DESC
         ON CONFLICT (owner_member_ref, domain_ref, kind, asset_key)
         DO UPDATE SET value=excluded.value, updated_order=excluded.updated_order
         WHERE NOT $4",
    )
    .bind(viewer.member)
    .bind(domain)
    .bind(Json(&command.items))
    .bind(command.action == Action::Import)
    .execute(&mut *tx)
    .await?;
    let items = current(&mut tx, viewer.member, domain).await?;
    tx.commit().await?;
    Ok(items)
}
