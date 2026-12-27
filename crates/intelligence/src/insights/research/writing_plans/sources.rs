use super::{
    Resolved,
    document::{Document, Source},
};
use crate::insights::{
    discovery::Viewer,
    research::{
        composition, materials,
        read::{self, ReadError},
    },
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use uuid::Uuid;

type Result<T> = std::result::Result<T, ReadError>;

fn optional<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error @ ReadError::Database(_)) => Err(error),
        Err(_) => Ok(None),
    }
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

pub(super) async fn resolve(
    conn: &mut PgConnection,
    viewer: &Viewer,
    domain: Uuid,
    doc: &Document,
    previous: Option<&Document>,
) -> Result<Vec<Resolved>> {
    let mut sources: Vec<_> = doc
        .materials
        .iter()
        .map(|item| Resolved::hidden(item.id))
        .collect();
    let mut topics = BTreeMap::<_, Vec<_>>::new();
    for (index, material) in doc.materials.iter().enumerate() {
        let mut resolved = match &material.source {
            Source::Work {
                profile_ref,
                evaluation_ref,
            } => work(conn, viewer, domain, *profile_ref, *evaluation_ref).await?,
            Source::ReaderQuote {
                material_ref,
                revision_ref,
                evidence_ref,
            } => {
                quote(
                    conn,
                    viewer,
                    domain,
                    *material_ref,
                    *revision_ref,
                    *evidence_ref,
                )
                .await?
            }
            Source::SelectionFragment { .. } => {
                if let Some((topic, pin)) = material.source.pin() {
                    topics.entry(topic).or_default().push((index, pin));
                }
                continue;
            }
        };
        if let Some(value) = &mut resolved {
            value.material_id = material.id;
        }
        if let Some(value) = resolved {
            sources[index] = value;
        }
    }

    let mut fragment_profiles = Vec::new();
    for (topic, items) in topics {
        let pins: Vec<_> = items.iter().map(|(_, pin)| pin.clone()).collect();
        let existing: Vec<_> = previous
            .into_iter()
            .flat_map(|doc| &doc.materials)
            .filter_map(|material| material.source.pin())
            .filter_map(|(old_topic, pin)| (old_topic == topic).then_some(pin))
            .collect();
        let Some((source_domain, results)) = optional(
            composition::writing_fragments(conn, viewer, topic, domain, &pins, &existing).await,
        )?
        else {
            continue;
        };
        for ((index, _), result) in items.into_iter().zip(results) {
            let Some(fragment) =
                result.filter(|fragment| source_domain == domain || fragment.expression_only)
            else {
                continue;
            };
            let mut resolved = Resolved::available(doc.materials[index].id, fragment.profile);
            if let Some(profile) = fragment.profile {
                fragment_profiles.push((index, profile));
            }
            resolved.text = Some(fragment.text);
            resolved.evidence = fragment.evidence;
            resolved.editorial_use = fragment.editorial_use;
            resolved.expression_only = fragment.reference_only;
            resolved.limits = fragment.limits;
            sources[index] = resolved;
        }
    }
    if !fragment_profiles.is_empty() {
        let profiles: Vec<_> = fragment_profiles
            .iter()
            .map(|(_, profile)| *profile)
            .collect();
        let titles: BTreeMap<Uuid, String> = sqlx::query_as(
            "SELECT profile_ref,title FROM insights_reading WHERE profile_ref=ANY($1) AND title IS NOT NULL",
        )
        .bind(profiles)
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .collect();
        for (index, profile) in fragment_profiles {
            sources[index].title = titles.get(&profile).cloned();
        }
    }
    Ok(sources)
}

async fn work(
    conn: &mut PgConnection,
    viewer: &Viewer,
    domain: Uuid,
    profile: Uuid,
    evaluation: Uuid,
) -> Result<Option<Resolved>> {
    let now: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(&mut *conn)
        .await?;
    let row = sqlx::query(concat!(
        include_str!("../../scope.sql"),
        "SELECT f.domain_ref,f.source_kind,f.role,policy.purpose,reading.title,left(reading.body,620) AS body
         FROM filtered f
         LEFT JOIN insights_reading reading USING(profile_ref)
         LEFT JOIN LATERAL (SELECT p.purpose FROM insights_research_policy_revision p
             WHERE p.domain_ref=f.domain_ref ORDER BY p.revision DESC LIMIT 1) policy ON true
         WHERE f.evaluation_ref=$7",
    ))
    .bind(viewer.member)
    .bind(viewer.members.as_deref())
    .bind(&viewer.domains)
    .bind(json!({}))
    .bind(now)
    .bind(profile)
    .bind(evaluation)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(work) = row else {
        return Ok(None);
    };
    let source_kind: &str = work.try_get("source_kind")?;
    let mut resolved = Resolved::available(Uuid::nil(), Some(profile));
    resolved.expression_only = work.try_get::<Uuid, _>("domain_ref")? != domain
        || source_kind == "own_publication"
        || work.try_get::<Option<&str>, _>("role")? == Some("reference")
        || work.try_get::<Option<&str>, _>("purpose")? == Some("expression");
    resolved.title = work.try_get("title")?;
    if resolved.expression_only {
        resolved.limits = Some("只借鉴表达，不作为本领域的事实依据。".into());
    } else {
        resolved.text = work.try_get("body")?;
    }
    if source_kind == "external_material" {
        resolved.editorial_use = optional(
            read::writing_hint(conn, viewer, profile, evaluation, resolved.expression_only).await,
        )?
        .flatten();
    }
    Ok(Some(resolved))
}

async fn quote(
    conn: &mut PgConnection,
    viewer: &Viewer,
    domain: Uuid,
    material: Uuid,
    revision: Uuid,
    evidence: Uuid,
) -> Result<Option<Resolved>> {
    let Some(read) = optional(materials::current_in(conn, viewer, material, revision).await)?
        .filter(|item| item["domain_ref"] == json!(domain))
    else {
        return Ok(None);
    };
    let Some(quote) = read["quotes"].as_array().and_then(|quotes| {
        quotes
            .iter()
            .find(|quote| quote["evidence_ref"] == json!(evidence))
    }) else {
        return Ok(None);
    };
    let profile = read["profile_ref"]
        .as_str()
        .and_then(|value| value.parse().ok());
    let mut resolved = Resolved::available(Uuid::nil(), profile);
    resolved.title = text(&read["work_title"]);
    resolved.text = text(&quote["quote"]);
    resolved.context = text(&quote["context"]);
    resolved.evidence.extend(quote.get("evidence").cloned());
    let uses = read["uses"].as_array().into_iter().flatten();
    resolved.editorial_use = uses.clone().find_map(|usage| text(&usage["editorial_use"]));
    resolved.limits = uses.filter_map(|usage| text(&usage["limits"])).next();
    if read["counter"] == true {
        resolved.expression_only = true;
        resolved.limits = Some(resolved.limits.map_or_else(
            || "只作为独立反例对照。".into(),
            |limits| format!("只作为独立反例对照。{limits}"),
        ));
    }
    Ok(Some(resolved))
}
