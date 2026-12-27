use super::plans::{self, Gap, Item, Pin};
use crate::{
    insights::{
        discovery::Viewer,
        research::read::{self, ReadError},
    },
    research_text::content_hash,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    pub version: i32,
    pub items: Vec<Pin>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: i32,
    pub gap_key: String,
}

type Result<T> = std::result::Result<T, ReadError>;

async fn snapshot(
    conn: &mut PgConnection,
    viewer: &Viewer,
    topic: Uuid,
) -> sqlx::Result<(i32, Vec<Pin>)> {
    let row: Option<(i32, sqlx::types::Json<Vec<Pin>>)> = sqlx::query_as(
        "SELECT s.version,r.items FROM insights_material_selection s
         JOIN insights_material_selection_revision r USING(member_ref,topic_ref,version)
         WHERE s.member_ref=$1 AND s.topic_ref=$2",
    )
    .bind(viewer.member)
    .bind(topic)
    .fetch_optional(conn)
    .await?;
    Ok(row.map_or_else(|| (0, Vec::new()), |(version, items)| (version, items.0)))
}

async fn lock(conn: &mut PgConnection, viewer: &Viewer, topic: Uuid) -> sqlx::Result<i32> {
    sqlx::query(
        "INSERT INTO insights_material_selection(member_ref,topic_ref) VALUES($1,$2)
         ON CONFLICT DO NOTHING",
    )
    .bind(viewer.member)
    .bind(topic)
    .execute(&mut *conn)
    .await?;
    sqlx::query_scalar(
        "SELECT version FROM insights_material_selection
         WHERE member_ref=$1 AND topic_ref=$2 FOR UPDATE",
    )
    .bind(viewer.member)
    .bind(topic)
    .fetch_one(conn)
    .await
}

pub(in crate::insights::research) async fn writing_fragments(
    conn: &mut PgConnection,
    viewer: &Viewer,
    topic: Uuid,
    writing_domain: Uuid,
    pins: &[Pin],
    existing: &[Pin],
) -> Result<(Uuid, Vec<Option<plans::WritingFragment>>)> {
    let (_, saved) = snapshot(conn, viewer, topic).await?;
    let can_use_history = |pin: &Pin| {
        existing
            .iter()
            .chain(&saved)
            .any(|old| old.same_fragment(pin))
    };
    let historical: Vec<_> = pins
        .iter()
        .filter(|pin| can_use_history(pin))
        .cloned()
        .collect();
    let catalog = plans::load(conn, viewer, topic, &historical).await?;
    Ok((
        catalog.domain,
        pins.iter()
            .map(|pin| {
                if catalog.archived && !existing.iter().any(|old| old.same_fragment(pin)) {
                    return None;
                }
                catalog.writing_fragment(
                    pin,
                    can_use_history(pin),
                    catalog.domain == writing_domain,
                )
            })
            .collect(),
    ))
}

pub async fn get(viewer: &Viewer, topic: Uuid) -> Result<Value> {
    let mut tx = viewer.db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let (version, pins) = snapshot(&mut tx, viewer, topic).await?;
    let catalog = plans::load(&mut tx, viewer, topic, &pins).await?;
    let result = response(topic, version, &pins, &catalog);
    tx.commit().await?;
    Ok(result)
}

pub async fn put(viewer: &Viewer, topic: Uuid, save: &Save) -> Result<Value> {
    if save.version < 0
        || save.items.len() > 64
        || save.items.iter().any(|pin| !pin.valid())
        || save.items.iter().enumerate().any(|(index, pin)| {
            save.items[..index]
                .iter()
                .any(|prior| prior.same_fragment(pin))
        })
        || save
            .items
            .first()
            .is_some_and(|first| save.items.iter().any(|pin| first.plan_ref != pin.plan_ref))
    {
        return Err(ReadError::Invalid);
    }
    let mut tx = viewer.db.pool().begin().await?;
    super::super::topics::load(&mut tx, viewer, topic).await?;
    let current = lock(&mut tx, viewer, topic).await?;
    if current != save.version {
        return Err(ReadError::VersionChanged);
    }
    let (_, previous) = snapshot(&mut tx, viewer, topic).await?;
    let mut catalog = plans::load(&mut tx, viewer, topic, &previous).await?;
    for pin in &save.items {
        if !previous.iter().any(|prior| prior.same_fragment(pin)) && catalog.current(pin).is_none()
        {
            return Err(ReadError::VersionChanged);
        }
    }
    let version = if save.items == previous {
        current
    } else {
        let next: i32 = sqlx::query_scalar(
            "UPDATE insights_material_selection SET version=version+1 WHERE member_ref=$1 AND topic_ref=$2
             RETURNING version",
        ).bind(viewer.member).bind(topic).fetch_one(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO insights_material_selection_revision(member_ref,topic_ref,version,items)
             VALUES($1,$2,$3,$4)",
        )
        .bind(viewer.member)
        .bind(topic)
        .bind(next)
        .bind(json!(save.items))
        .execute(&mut *tx)
        .await?;
        next
    };
    // Freshly selected current fragments are already in the catalog.
    catalog.retain_pins(&save.items);
    let result = response(topic, version, &save.items, &catalog);
    tx.commit().await?;
    Ok(result)
}

pub async fn request(viewer: &Viewer, topic: Uuid, input: &Request) -> Result<Value> {
    if input.version < 0 || input.gap_key.trim().is_empty() || input.gap_key.len() > 128 {
        return Err(ReadError::Invalid);
    }
    let mut tx = viewer.db.pool().begin().await?;
    super::super::topics::load(&mut tx, viewer, topic).await?;
    if lock(&mut tx, viewer, topic).await? != input.version {
        return Err(ReadError::VersionChanged);
    }
    let (_, pins) = snapshot(&mut tx, viewer, topic).await?;
    let catalog = plans::load(&mut tx, viewer, topic, &pins).await?;
    let existing: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT r.request_ref,r.status FROM insights_material_selection_research d
         JOIN insights_research_request r USING(request_ref)
         WHERE d.member_ref=$1 AND d.topic_ref=$2 AND d.gap_key=$3 AND r.status IN ('pending','fulfilled')
         ORDER BY r.created_at DESC LIMIT 1",
    ).bind(viewer.member).bind(topic).bind(&input.gap_key)
     .fetch_optional(&mut *tx).await?;
    let gap = catalog.gaps.iter().find(|gap| gap.gap_key == input.gap_key);
    if let Some((id, status)) = existing.filter(|(_, status)| status == "pending" || gap.is_none())
    {
        // Only return the receipt while its profile is among the currently permitted task angles.
        let profile: Uuid = sqlx::query_scalar(
            "SELECT profile_ref FROM insights_research_request WHERE request_ref=$1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if !catalog.has_profile(profile) {
            return Err(ReadError::NotVisible);
        }
        tx.commit().await?;
        return Ok(json!({"request_ref":id,"status":status,"gap_key":input.gap_key}));
    }
    let gap = gap.ok_or(ReadError::VersionChanged)?;
    let scope = read::profile(
        &mut tx,
        viewer.member,
        viewer.members.as_deref(),
        &viewer.domains,
        gap.profile_ref,
    )
    .await?;
    if !scope.enabled() {
        return Err(ReadError::NotVisible);
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO insights_research_request AS r(member_ref,profile_ref,evaluation_ref,requested_component)
         SELECT $1,profile_ref,evaluation_ref,$3 FROM insights_note_semantic_profile WHERE profile_ref=$2
         ON CONFLICT(profile_ref,member_ref) WHERE status='pending'
         DO UPDATE SET requested_component=CASE WHEN r.requested_component=EXCLUDED.requested_component
             THEN r.requested_component ELSE NULL END
         RETURNING request_ref",
    ).bind(viewer.member).bind(gap.profile_ref).bind(gap.component_key).fetch_one(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO insights_material_selection_research(member_ref,topic_ref,gap_key,request_ref)
         VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )
    .bind(viewer.member)
    .bind(topic)
    .bind(&input.gap_key)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(json!({"request_ref":id,"status":"pending","gap_key":input.gap_key}))
}

impl Gap {
    pub(super) fn construction(profile: Uuid, task: Uuid, input_key: &str) -> Self {
        Self {
            gap_key: content_hash(&json!([profile, task, "construction", input_key]).to_string()),
            component_key: "construction",
            profile_ref: profile,
            label: "补查原作的图题分工和正文结构",
        }
    }
}

fn response(topic: Uuid, version: i32, pins: &[Pin], catalog: &plans::Catalog) -> Value {
    let items: Vec<_> = pins
        .iter()
        .map(|pin| {
            Item {
                pin,
                fragment: catalog.selected(pin),
            }
            .public()
        })
        .collect();
    let changes = plans::changes(pins, catalog);
    let mut actions = vec!["save"];
    if !changes.is_empty() {
        actions.push("compare");
    }
    if !catalog.gaps.is_empty() {
        actions.push("request_research");
    }
    json!({
        "selection_ref":topic,"version":version,"items":items,"options":catalog.options,
        "changes":changes,"gaps":catalog.gaps,"allowed_actions":actions,
    })
}
