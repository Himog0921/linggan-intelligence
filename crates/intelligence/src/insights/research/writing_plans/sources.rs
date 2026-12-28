use super::{
    Resolved,
    document::Source,
    pins::{Bindings, ExpressionPin},
};
use crate::insights::{
    discovery::Viewer,
    research::{
        composition, materials,
        read::{self, ReadError},
    },
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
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
    bindings: Bindings<'_>,
    previous: Option<Bindings<'_>>,
) -> Result<Vec<Resolved>> {
    let doc = bindings.document;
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
            } => {
                work(
                    conn,
                    viewer,
                    domain,
                    *profile_ref,
                    *evaluation_ref,
                    bindings.find(material.id),
                )
                .await?
            }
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
            .flat_map(|old| &old.document.materials)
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
    add_fragment_titles(conn, &mut sources, fragment_profiles).await?;
    Ok(sources)
}

async fn add_fragment_titles(
    conn: &mut PgConnection,
    sources: &mut [Resolved],
    fragment_profiles: Vec<(usize, Uuid)>,
) -> Result<()> {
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
    Ok(())
}

async fn work(
    conn: &mut PgConnection,
    viewer: &Viewer,
    domain: Uuid,
    profile: Uuid,
    evaluation: Uuid,
    pin: Option<&ExpressionPin>,
) -> Result<Option<Resolved>> {
    let row = work_row(conn, viewer, profile, evaluation).await?;
    let Some(work) = row else {
        return Ok(None);
    };
    let current_evaluation: Uuid = work.try_get("evaluation_ref")?;
    let current_original = || Resolved {
        profile_ref: Some(profile),
        current_evaluation_ref: Some(current_evaluation),
        ..Resolved::hidden(Uuid::nil())
    };
    if work
        .try_get::<Option<Uuid>, _>("pinned_evaluation_ref")?
        .is_none()
    {
        return Ok(Some(current_original()));
    }
    let source_kind: &str = work.try_get("source_kind")?;
    let mut resolved = Resolved::available(Uuid::nil(), Some(profile));
    resolved.expression_only = work.try_get::<Uuid, _>("domain_ref")? != domain
        || source_kind == "own_publication"
        || work.try_get::<Option<&str>, _>("role")? == Some("reference")
        || work.try_get::<Option<&str>, _>("purpose")? == Some("expression");
    resolved.title = work.try_get("title")?;
    resolved.current_evaluation_ref =
        (current_evaluation != evaluation).then_some(current_evaluation);
    if resolved.expression_only {
        resolved.limits = Some("只借鉴表达，不作为本领域的事实依据。".into());
    }
    if let Some(pin) = pin {
        let Some(fragment) = optional(
            read::writing_expression(
                conn,
                viewer,
                profile,
                pin.revision_ref,
                &pin.fragment_key,
                resolved.expression_only,
            )
            .await,
        )?
        .flatten() else {
            return Ok(Some(current_original()));
        };
        resolved.editorial_use = Some(fragment.editorial_use);
        if let Some(limits) = fragment.limits {
            resolved.limits = Some(
                resolved
                    .limits
                    .map_or_else(|| limits.clone(), |current| format!("{current}{limits}")),
            );
        }
        resolved.expression_asset = fragment.asset;
        resolved.evidence = fragment.evidence;
        if let Some((revision_ref, action)) = fragment.newer {
            resolved.newer_expression_pin = Some(ExpressionPin {
                revision_ref,
                ..pin.clone()
            });
            resolved.newer_editorial_use = Some(action);
        }
    } else {
        if !resolved.expression_only {
            resolved.text = work.try_get("body")?;
        }
        if source_kind == "external_material" {
            resolved.editorial_use = optional(
                read::writing_hint(conn, viewer, profile, evaluation, resolved.expression_only)
                    .await,
            )?
            .flatten();
        }
    }
    Ok(Some(resolved))
}

async fn work_row(
    conn: &mut PgConnection,
    viewer: &Viewer,
    profile: Uuid,
    evaluation: Uuid,
) -> sqlx::Result<Option<PgRow>> {
    let now: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(&mut *conn)
        .await?;
    sqlx::query(concat!(
        include_str!("../../scope.sql"),
        "SELECT f.domain_ref,f.source_kind,f.role,f.evaluation_ref,policy.purpose,
                pinned.evaluation_ref AS pinned_evaluation_ref,reading.title,
                CASE WHEN pinned.evaluation_ref=f.evaluation_ref OR original.body_text=reading.body
                     THEN left(reading.body,620) END AS body
         FROM filtered f
         LEFT JOIN insights_semantic_evaluation pinned ON pinned.evaluation_ref=$7
               AND pinned.profile_ref=f.profile_ref AND pinned.computed_at<=$5::timestamptz
         LEFT JOIN insights_reading reading ON reading.profile_ref=f.profile_ref
         LEFT JOIN linggan_material_content_detail original
               ON f.source_kind='external_material' AND original.content_public_ref=f.subject_ref
              AND original.material_ref=(pinned.facts->>'detail_ref')::uuid
         LEFT JOIN LATERAL (SELECT p.purpose FROM insights_research_policy_revision p
             WHERE p.domain_ref=f.domain_ref ORDER BY p.revision DESC LIMIT 1) policy ON true",
    ))
    .bind(viewer.member)
    .bind(viewer.members.as_deref())
    .bind(&viewer.domains)
    .bind(json!({}))
    .bind(now)
    .bind(profile)
    .bind(evaluation)
    .fetch_optional(&mut *conn)
    .await
}

fn reader_use(uses: &Value, evidence: Uuid) -> (Option<String>, Option<String>) {
    let evidence = json!(evidence);
    let entries = uses.as_array().into_iter().flatten().filter(|entry| {
        let mut links = entry["evidence"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|link| link["evidence_ref"] == evidence);
        entry["on_hold"] == false
            && links.next().is_some_and(|link| link["role"] == "support")
            && links.all(|link| link["role"] == "support")
    });
    for entry in entries.clone() {
        if let Some(action) = text(&entry["editorial_use"]) {
            return (Some(action), text(&entry["limits"]));
        }
    }
    (
        None,
        entries.filter_map(|entry| text(&entry["limits"])).next(),
    )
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
    (resolved.editorial_use, resolved.limits) = reader_use(&read["uses"], evidence);
    if read["counter"] == true {
        resolved.expression_only = true;
        resolved.limits = Some(resolved.limits.map_or_else(
            || "只作为独立反例对照。".into(),
            |limits| format!("只作为独立反例对照。{limits}"),
        ));
    }
    Ok(Some(resolved))
}

#[test]
fn reader_use_requires_support_for_the_selected_quote_and_keeps_its_limits() {
    let quote = Uuid::new_v4();
    let other = Uuid::new_v4();
    let uses = json!([
        {"editorial_use":"核查通知交接","limits":"只说明另一户的通知","on_hold":false,
         "evidence":[{"evidence_ref":quote,"role":"context"},{"evidence_ref":other,"role":"support"}]},
        {"editorial_use":"排列作业先后","on_hold":true,
         "evidence":[{"evidence_ref":quote,"role":"support"}]},
        {"limits":"后一条建议不应继承这项限制","on_hold":false,
         "evidence":[{"evidence_ref":quote,"role":"support"}]},
        {"editorial_use":"核对开始和漏项时间","limits":"只说明这一户何时发现漏项","on_hold":false,
         "evidence":[{"evidence_ref":quote,"role":"support"}]},
    ]);
    assert_eq!(
        reader_use(&uses, quote),
        (
            Some("核对开始和漏项时间".into()),
            Some("只说明这一户何时发现漏项".into()),
        )
    );
    assert_eq!(
        reader_use(&uses, other),
        (
            Some("核查通知交接".into()),
            Some("只说明另一户的通知".into()),
        )
    );
    assert_eq!(reader_use(&uses, Uuid::nil()), (None, None));
}
