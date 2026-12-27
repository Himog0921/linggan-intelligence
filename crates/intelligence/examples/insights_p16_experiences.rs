//! Append extractive fields to the P16 Codex session experience materials.
use linggan_intelligence::{
    insights::{
        discovery::Viewer,
        research::{
            materials,
            write::{self, RevisionCommand, WriteOutcome},
        },
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use uuid::{Uuid, uuid};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DOMAIN: Uuid = uuid!("00000000-0000-4000-8000-000000000001");
const PROFILES: [Uuid; 4] = [
    uuid!("21f0aebd-fc35-4e41-a1d4-84fc49bca0f7"),
    uuid!("0b450261-8287-444b-8709-6ca20afa80af"),
    uuid!("38144595-587a-4ec8-9940-b17d7dd7ddd4"),
    uuid!("f37e5153-8e5a-4fa1-b4d9-0b272d7d6162"),
];
const METHOD: &str = "codex-session-experience.v1";
const SCHEMA: &str = "insights-reader-material.v1";
const FIELDS: &[&str] = &["scene", "trigger", "action", "condition", "turn", "outcome"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Experience {
    profile: Uuid,
    source: Uuid,
    quote_digest: String,
    fields: BTreeMap<String, String>,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, path] = args.as_slice() else {
        return Err(
            "expected --check-clone, --apply-clone, --check-local, or --apply-local and input path"
                .into(),
        );
    };
    let (database, apply) = match mode.as_str() {
        "--check-clone" => ("/proof", false),
        "--apply-clone" => ("/proof", true),
        "--check-local" => ("/linggan_intelligence_dev", false),
        "--apply-local" => ("/linggan_intelligence_dev", true),
        _ => return Err("invalid experience enrichment mode".into()),
    };
    let url = std::env::var("LINGGAN_LOCAL_DATABASE_URL")?;
    let local = url::Url::parse(&url).map_err(|_| "invalid local database")?;
    if local.scheme() != "postgresql"
        || local.host_str() != Some("127.0.0.1")
        || local.path() != database
        || local.query().is_some()
        || local.fragment().is_some()
    {
        return Err("database is outside the chosen local scope".into());
    }
    let actor = Uuid::parse_str(&std::env::var("P16_AUTHORIZING_ADMIN")?)?;
    let db = Database::connect(&url).await?;
    let ready: bool = sqlx::query_scalar(
        "SELECT coalesce((SELECT purpose='operating' AND read_enabled AND NOT dispatch_enabled
         FROM insights_research_policy_revision WHERE domain_ref=$1 ORDER BY revision DESC LIMIT 1),false)",
    )
    .bind(DOMAIN)
    .fetch_one(db.pool())
    .await?;
    if !ready {
        return Err("the operating policy must allow reads with dispatch disabled".into());
    }
    let viewer = Viewer {
        db: db.clone(),
        member: actor,
        members: None,
        domains: vec![DOMAIN],
        options: vec![],
    };
    let raw = std::fs::read_to_string(path)?;
    let batch = content_hash(&raw);
    let experiences: Vec<Experience> = serde_json::from_str(&raw)?;
    if experiences.len() != 29 {
        return Err("expected the 29 P16 experience materials".into());
    }

    let mut pending = Vec::new();
    let mut seen = BTreeSet::new();
    let mut field_counts = BTreeMap::new();
    for experience in &experiences {
        let edition = plan(&viewer, experience, &batch).await?;
        if !seen.insert(edition.object_ref) {
            return Err("repeated experience material".into());
        }
        for field in experience.fields.keys() {
            *field_counts.entry(field).or_insert(0) += 1;
        }
        if let Some(command) = edition.command {
            pending.push(command);
        }
    }

    let mut updated = 0;
    if apply {
        for command in &pending {
            match write::accept_revision(&db, command).await? {
                WriteOutcome::Accepted(_) => updated += 1,
                outcome => {
                    return Err(
                        format!("experience {} returned {outcome:?}", command.object_ref).into(),
                    );
                }
            }
        }
    }
    println!(
        "{}",
        json!({
            "materials":seen.len(),
            "ready_to_update":pending.len(),
            "updated":updated,
            "unchanged":seen.len()-pending.len(),
            "fields":field_counts,
            "batch_digest":batch,
        })
    );
    Ok(())
}

struct Edition {
    object_ref: Uuid,
    command: Option<RevisionCommand>,
}

async fn plan(viewer: &Viewer, experience: &Experience, batch: &str) -> Result<Edition> {
    if !PROFILES.contains(&experience.profile) || experience.fields.is_empty() {
        return Err("experience outside P16 or missing its fields".into());
    }
    let records = sqlx::query(include_str!("insights_p16_experiences/material.sql"))
        .bind(experience.profile)
        .bind(experience.source)
        .bind(&experience.quote_digest)
        .bind(DOMAIN)
        .fetch_all(viewer.db.pool())
        .await?;
    let [row] = &records[..] else {
        return Err(format!(
            "expected one current material for source {}",
            experience.source
        )
        .into());
    };
    let object_ref = row.try_get("object_ref")?;
    let previous_revision_ref = row.try_get("revision_ref")?;
    let evidence_ref: Uuid = row.try_get("evidence_ref")?;
    let item = materials::material(viewer, object_ref, previous_revision_ref, None).await?;
    let Some(quotes) = item["quotes"].as_array() else {
        return Err("missing material quotes".into());
    };
    let [source] = &quotes[..] else {
        return Err("expected one visible quote for this experience".into());
    };
    let quote = source["quote"].as_str().ok_or("missing source text")?;
    if item["material_kind"] != "experience"
        || source["evidence_ref"] != json!(evidence_ref)
        || content_hash(quote) != experience.quote_digest
    {
        return Err("experience source is incomplete or changed".into());
    }
    let mut payload: Value = row.try_get("payload")?;
    let original = payload.clone();
    for (field, slice) in &experience.fields {
        if !FIELDS.contains(&field.as_str())
            || slice.trim().is_empty()
            || quote.match_indices(slice).count() != 1
        {
            return Err(format!("invalid {field} in material {object_ref}").into());
        }
        if !payload[field].is_null() && payload[field] != slice.as_str() {
            return Err(format!("conflicting {field} in material {object_ref}").into());
        }
        payload[field] = json!(slice);
    }
    let command = if payload == original {
        None
    } else {
        let event_key =
            content_hash(&json!([METHOD, object_ref, previous_revision_ref, batch]).to_string());
        Some(RevisionCommand {
            event_key,
            actor_ref: viewer.member,
            profile_ref: experience.profile,
            object_ref,
            kind: "material".into(),
            business_key: row.try_get("business_key")?,
            previous_revision_ref: Some(previous_revision_ref),
            method_version: METHOD.into(),
            schema_version: SCHEMA.into(),
            state: "ready".into(),
            reason_code: None,
            origin: "computed".into(),
            projection: None,
            payload,
            dependencies: serde_json::from_value(row.try_get("dependencies")?)?,
        })
    };
    Ok(Edition {
        object_ref,
        command,
    })
}
