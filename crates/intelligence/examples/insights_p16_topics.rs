//! Replay independently researched topics against the five approved P16 profiles.
//! The authorizing administrator is audited by the ledger. The payload is imported
//! research, with exact material links and no model, review, or selection receipts.

use linggan_intelligence::{
    insights::{
        discovery::Viewer,
        research::{
            composition, materials,
            read::{self, ReadError},
            topics,
            write::{
                self, Dependency, EvidenceCommand, Projection, RevisionCommand, SourceSpec,
                WriteOutcome,
            },
        },
    },
    research_text::{content_hash, valid_text},
};
use linggan_storage_postgres::Database;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TAG: &str = "P16-04:offline-topics:v1";
const METHOD: &str = "codex-session-reader-discovery.v1";
const SCHEMA: &str = "insights-reader-task.v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    key: String,
    reader: String,
    scene: String,
    decision: String,
    answer_scope: String,
    reason: String,
    disposition: Disposition,
    original_topic: Option<String>,
    next_check: Option<String>,
    next_action: Option<String>,
    editorial_use: Option<String>,
    #[serde(default)]
    limits: Vec<String>,
    #[serde(default)]
    comments: Vec<Citation>,
    original: Option<Original>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Original {
    sample: String,
    excerpts: Vec<Excerpt>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Excerpt {
    field: String,
    quote: String,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Disposition {
    Propose,
    Hold,
}

impl Disposition {
    fn label(self) -> &'static str {
        match self {
            Self::Propose => "propose",
            Self::Hold => "hold",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Citation {
    sample: String,
    comment_id: String,
    quote: String,
    role: Role,
    #[serde(rename = "alias")]
    _alias: Option<String>,
}

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
enum Role {
    Support,
    Context,
    Counter,
    Limit,
}

impl Role {
    fn edge(self) -> (&'static str, &'static str) {
        match self {
            Self::Support => ("support", "fact"),
            Self::Context => ("context", "context"),
            Self::Counter => ("counter", "limit"),
            Self::Limit => ("limit", "limit"),
        }
    }
}

#[derive(Deserialize)]
struct Sample {
    domain: Uuid,
    profile: Uuid,
    work: Uuid,
}

struct Material<'a> {
    citation: &'a Citation,
    object: Uuid,
    evidence: Uuid,
}

struct Topic {
    key: String,
    reference: Uuid,
    disposition: Disposition,
    angles: Vec<RevisionCommand>,
    evidence: BTreeMap<Uuid, (Role, String)>,
}

fn bounded(text: &str, maximum: usize) -> bool {
    valid_text(text, maximum) && !text.contains(['\0', '█', '�'])
}

impl Case {
    fn check(&self, samples: &BTreeMap<String, Sample>) -> Result<()> {
        let has_shape = self.key.len() <= 80
            && !self.key.is_empty()
            && self
                .key
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            && [
                &self.reader,
                &self.scene,
                &self.decision,
                &self.answer_scope,
            ]
            .into_iter()
            .all(|text| bounded(text, 500))
            && bounded(&self.reason, 1000)
            && self
                .original_topic
                .as_ref()
                .is_none_or(|text| bounded(text, 1000))
            && [&self.next_check, &self.next_action, &self.editorial_use]
                .into_iter()
                .all(|text| text.as_ref().is_none_or(|text| bounded(text, 500)))
            && self.limits.iter().all(|text| bounded(text, 500))
            && (self.disposition != Disposition::Hold || self.next_check.is_some())
            && (self.original.is_some() || !self.comments.is_empty());
        let valid_original = self.original.as_ref().is_none_or(|original| {
            samples.contains_key(&original.sample)
                && matches!(original.sample.as_str(), "P01" | "P02" | "P11" | "P12")
                && original
                    .excerpts
                    .iter()
                    .any(|excerpt| excerpt.field == "title")
                && original.excerpts.iter().all(|excerpt| {
                    matches!(excerpt.field.as_str(), "title" | "body")
                        && bounded(&excerpt.quote, 1000)
                })
        });
        let mut identities = BTreeSet::new();
        let valid_comments = self.comments.iter().all(|cite| {
            matches!(cite.sample.as_str(), "P01" | "P02" | "P11" | "P12")
                && samples.contains_key(&cite.sample)
                && cite.comment_id.starts_with("comment-")
                && bounded(&cite.quote, 1000)
                && identities.insert((&cite.sample, &cite.comment_id, &cite.quote))
        });
        if !has_shape || !valid_comments || !valid_original {
            return Err(format!("invalid topic inputs for {}", self.key).into());
        }
        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [mode, manifest, samples] = args.as_slice() else {
        return Err(
            "expected --preview or --run, discovery manifest, and selected-meta.json".into(),
        );
    };
    if !matches!(mode.as_str(), "--preview" | "--run") {
        return Err("expected --preview or --run".into());
    }
    let input: Input = serde_json::from_slice(&std::fs::read(manifest)?)?;
    let samples: BTreeMap<String, Sample> = serde_json::from_slice(&std::fs::read(samples)?)?;
    let mut keys = BTreeSet::new();
    for case in &input.cases {
        case.check(&samples)?;
        if !keys.insert(&case.key) {
            return Err(format!("duplicate topic key {}", case.key).into());
        }
    }

    let url = std::env::var("LINGGAN_LOCAL_DATABASE_URL")?;
    let local = url::Url::parse(&url).map_err(|_| "invalid local database")?;
    if local.scheme() != "postgresql"
        || local.host_str() != Some("127.0.0.1")
        || !matches!(local.path(), "/proof" | "/linggan_intelligence_dev")
        || local.query().is_some()
        || local.fragment().is_some()
    {
        return Err("expected the designated local database or restored proof".into());
    }
    let actor = std::env::var("P16_AUTHORIZING_ADMIN")?.parse()?;
    let db = Database::connect(&url).await?;
    let authorized: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM linggan_ops_member
         WHERE member_ref=$1 AND role='admin' AND state='active')",
    )
    .bind(actor)
    .fetch_one(db.pool())
    .await?;
    if !authorized {
        return Err("expected the authorizing active administrator".into());
    }
    let viewer = Viewer::new(db, actor, None).await?;
    let mut prepared = Vec::new();
    for case in &input.cases {
        let topic = if let Some(original) = &case.original {
            prepare_original(&viewer, &samples, case, original, mode == "--run").await?
        } else {
            prepare(&viewer, &samples, case).await?
        };
        if let Some(topic) = topic {
            println!(
                "{}",
                json!({
                    "key":topic.key,"topic_ref":topic.reference,"disposition":topic.disposition.label(),
                    "profile_refs":topic.angles.iter().map(|angle| angle.profile_ref).collect::<Vec<_>>(),
                    "evidence_refs":topic.evidence.keys().collect::<Vec<_>>()
                })
            );
            prepared.push(topic);
        }
    }
    if mode == "--run" {
        for topic in prepared {
            write_and_verify(&viewer, topic).await?;
        }
    }
    Ok(())
}

async fn resolve<'a>(
    viewer: &Viewer,
    profile: Uuid,
    citation: &'a Citation,
) -> Result<Option<Material<'a>>> {
    let matches: Vec<(Uuid, Uuid, Uuid)> =
        sqlx::query_as(include_str!("insights_p16_topics/material.sql"))
            .bind(profile)
            .bind(&citation.comment_id)
            .bind(content_hash(&citation.quote))
            .fetch_all(viewer.db.pool())
            .await?;
    for (object, revision, evidence) in matches {
        match materials::material(viewer, object, revision, None).await {
            Ok(material) => {
                if material["quotes"].as_array().is_some_and(|quotes| {
                    quotes.iter().any(|quote| {
                        quote["evidence_ref"] == json!(evidence) && quote["quote"] == citation.quote
                    })
                }) && !(citation.role == Role::Support && material["counter"] == true)
                {
                    return Ok(Some(Material {
                        citation,
                        object,
                        evidence,
                    }));
                }
            }
            Err(ReadError::NotVisible | ReadError::VersionChanged | ReadError::Forbidden) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(None)
}

async fn prepare(
    viewer: &Viewer,
    samples: &BTreeMap<String, Sample>,
    case: &Case,
) -> Result<Option<Topic>> {
    let domain = samples[&case.comments[0].sample].domain;
    if !viewer.domains.contains(&domain)
        || case
            .comments
            .iter()
            .any(|cite| samples[&cite.sample].domain != domain)
    {
        return Err(format!("topic {} spans an unauthorized domain", case.key).into());
    }
    let mut by_work = BTreeMap::<_, Vec<_>>::new();
    let mut notes = Vec::new();
    let mut evidence = BTreeMap::new();
    let mut missing = Vec::new();
    for cite in &case.comments {
        let profile = samples[&cite.sample].profile;
        let Some(material) = resolve(viewer, profile, cite).await? else {
            missing.push(json!({"sample":cite.sample,"comment_id":cite.comment_id,"role":cite.role.edge().0}));
            continue;
        };
        if evidence
            .insert(material.evidence, (cite.role, cite.quote.clone()))
            .is_some()
        {
            return Err(format!("topic {} repeats a material", case.key).into());
        }
        if cite.role == Role::Support {
            by_work.entry(profile).or_default().push(material);
        } else {
            notes.push(material);
        }
    }
    if !missing.is_empty() || by_work.is_empty() {
        println!(
            "{}",
            json!({
                "key":case.key,
                "skipped":if missing.is_empty() {"no_supporting_material"} else {"missing_exact_current_material"},
                "missing":missing
            })
        );
        return Ok(None);
    }

    let (reference, frame) = frame(viewer, case, domain).await?;
    let mut angles = Vec::new();
    // A context-only work supplies a boundary, never another sponsoring angle.
    for (profile, support) in by_work {
        let notes = std::mem::take(&mut notes);
        angles.push(
            command(
                viewer,
                case,
                domain,
                profile,
                frame.clone(),
                &support,
                &notes,
            )
            .await?,
        );
    }
    Ok(Some(Topic {
        key: case.key.clone(),
        reference,
        disposition: case.disposition,
        angles,
        evidence,
    }))
}

async fn frame(viewer: &Viewer, case: &Case, domain: Uuid) -> Result<(Uuid, Value)> {
    let reason = case.original_topic.as_ref().map_or_else(
        || case.reason.clone(),
        |original| format!("{} 与原作的关系：{}", case.reason, original),
    );
    let mut frame = json!({
        "reader":case.reader.trim(),
        "scene":case.scene.trim(),
        "decision":case.decision.trim(),
        "answer_scope":case.answer_scope.trim(),
    });
    let reference =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT insights_reading_task_topic($1,$2)")
            .bind(domain)
            .bind(&frame)
            .fetch_one(viewer.db.pool())
            .await?
            .ok_or("invalid topic frame")?;
    frame["origin"] = json!(if case.original.is_some() {
        "original"
    } else {
        "independent"
    });
    frame["disposition"] = json!(case.disposition.label());
    frame["reason"] = json!(reason);
    frame["next_check"] = json!(case.next_check);
    frame["next_action"] = json!(
        case.next_action
            .as_ref()
            .or(case.next_check.as_ref())
            .unwrap_or(&case.answer_scope)
    );
    frame["editorial_use"] = json!(case.editorial_use.as_ref().unwrap_or(&case.decision));
    frame["limits"] = json!(case.limits);
    frame["fragment_key"] = json!("task");

    Ok((reference, frame))
}

fn edge(fragment: &str, group: &str, evidence: Uuid, role: &str, use_kind: &str) -> Dependency {
    Dependency {
        fragment_key: fragment.into(),
        group_key: group.into(),
        evidence_ref: Some(evidence),
        upstream_revision_ref: None,
        role: role.into(),
        use_kind: use_kind.into(),
    }
}

async fn command(
    viewer: &Viewer,
    case: &Case,
    domain: Uuid,
    profile: Uuid,
    mut payload: Value,
    support: &[Material<'_>],
    notes: &[Material<'_>],
) -> Result<RevisionCommand> {
    payload["comparison"] = json!({"state":"distinct"});
    let anchor = &support[0];
    payload["target_key"] = json!(anchor.citation.comment_id);
    payload["material_ref"] = json!(anchor.object);
    payload["evidence_refs"] = json!(
        support
            .iter()
            .chain(notes)
            .map(|item| item.evidence)
            .collect::<BTreeSet<_>>()
    );
    let mut fragments = Vec::new();
    let mut dependencies = support
        .iter()
        .map(|item| edge("task", "support", item.evidence, "support", "fact"))
        .collect::<Vec<_>>();
    for item in support {
        let key = format!("source-{}", item.evidence);
        fragments.push(
            json!({"fragment_key":key,"text":item.citation.quote,"claim_kind":"source_claim"}),
        );
        dependencies.push(edge(&key, "quote", item.evidence, "support", "quote"));
    }
    for note in notes {
        // Each optional role carries its own proof group. A withdrawn qualifier
        // cannot suppress the independent supporting statements.
        let group = format!("qualifier-{}", note.evidence);
        let (role, use_kind) = note.citation.role.edge();
        dependencies.extend(
            support
                .iter()
                .map(|item| edge("task", &group, item.evidence, "support", "fact")),
        );
        dependencies.push(edge("task", &group, note.evidence, role, use_kind));
    }
    payload["fragments"] = json!(fragments);
    revision(viewer, case, domain, profile, payload, dependencies).await
}

async fn revision(
    viewer: &Viewer,
    case: &Case,
    domain: Uuid,
    profile: Uuid,
    payload: Value,
    mut dependencies: Vec<Dependency>,
) -> Result<RevisionCommand> {
    dependencies.sort();
    let business_key = format!("reader:{TAG}:{}:{profile}", case.key);
    let head: Option<(Uuid, Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT o.object_ref,r.revision_ref,r.previous_revision_ref,ev.event_key
         FROM insights_research_object o JOIN insights_research_revision r USING(object_ref)
         JOIN insights_research_event ev ON ev.after_ref=r.revision_ref
            AND ev.event_kind IN ('revision_accepted','projection_rechecked')
            AND ev.profile_ref=$3
         WHERE o.domain_ref=$1 AND o.kind='task' AND o.business_key=$2
         ORDER BY r.revision DESC, ev.received_at DESC LIMIT 1",
    )
    .bind(domain)
    .bind(&business_key)
    .bind(profile)
    .fetch_optional(viewer.db.pool())
    .await?;
    let event_key = |previous| {
        format!(
            "{TAG}:{}",
            content_hash(
                &json!([
                    &business_key,
                    previous,
                    METHOD,
                    viewer.member,
                    &payload,
                    &dependencies
                ])
                .to_string()
            )
        )
    };
    let (object_ref, previous_revision_ref) = match head {
        Some((object, _, before, key)) if event_key(before) == key => (object, before),
        Some((object, current, _, _)) => (object, Some(current)),
        None => (Uuid::new_v4(), None),
    };
    Ok(RevisionCommand {
        event_key: event_key(previous_revision_ref),
        actor_ref: viewer.member,
        profile_ref: profile,
        object_ref,
        kind: "task".into(),
        business_key,
        previous_revision_ref,
        method_version: METHOD.into(),
        schema_version: if case.original.is_some() {
            "insights-task.v1"
        } else {
            SCHEMA
        }
        .into(),
        state: "ready".into(),
        reason_code: None,
        payload,
        origin: "imported".into(),
        projection: case.original.as_ref().map(|_| Projection {
            slot: "task".into(),
            ordinal: 0,
        }),
        dependencies,
    })
}

async fn prepare_original(
    viewer: &Viewer,
    samples: &BTreeMap<String, Sample>,
    case: &Case,
    original: &Original,
    apply: bool,
) -> Result<Option<Topic>> {
    let sample = &samples[&original.sample];
    if !viewer.domains.contains(&sample.domain) {
        return Err(format!("topic {} is outside the authorized domain", case.key).into());
    }
    let (reference, mut payload) = frame(viewer, case, sample.domain).await?;
    let mut sources = Vec::new();
    for excerpt in &original.excerpts {
        let (source, raw): (Uuid, String) =
            sqlx::query_as(include_str!("insights_p16_topics/original.sql"))
                .bind(sample.profile)
                .bind(sample.work)
                .bind(&excerpt.field)
                .fetch_optional(viewer.db.pool())
                .await?
                .ok_or_else(|| format!("topic {} has no current {}", case.key, excerpt.field))?;
        let mut locations = raw.match_indices(&excerpt.quote);
        let Some((offset, _)) = locations.next().filter(|_| locations.next().is_none()) else {
            return Err(format!(
                "topic {} has an unverified {} excerpt",
                case.key, excerpt.field
            )
            .into());
        };
        let start = raw[..offset].chars().count();
        let end = start + excerpt.quote.chars().count();
        let raw_digest = content_hash(&raw);
        sources.push((excerpt, SourceSpec {
            source_domain_ref: sample.domain,
            content_public_ref: sample.work,
            kind: excerpt.field.clone(),
            stable_key: excerpt.field.clone(),
            source_ref: source,
            source_version: write::observation_version(&excerpt.field, source, &raw_digest),
            raw_digest,
            locator: json!({"start":start,"end":end,"quote_digest":content_hash(&excerpt.quote)}),
        }));
    }

    let mut comments = Vec::new();
    for cite in &case.comments {
        let profile = samples[&cite.sample].profile;
        let Some(material) = resolve(viewer, profile, cite).await? else {
            println!(
                "{}",
                json!({
                    "key":case.key,"skipped":"missing_exact_current_material",
                    "missing":[{"sample":cite.sample,"comment_id":cite.comment_id,"role":cite.role.edge().0}]
                })
            );
            return Ok(None);
        };
        comments.push(material);
    }
    if !apply {
        println!(
            "{}",
            json!({
                "key":case.key,"topic_ref":reference,"disposition":case.disposition.label(),
                "raw_original_excerpts_verified":sources.len(),"comment_excerpts_verified":comments.len()
            })
        );
        return Ok(None);
    }

    let mut evidence = BTreeMap::new();
    let mut dependencies = Vec::new();
    let mut fragments = Vec::new();
    for (excerpt, spec) in sources {
        let digest = content_hash(
            &json!([
                sample.domain,
                sample.work,
                spec.source_version,
                spec.locator
            ])
            .to_string(),
        );
        let outcome = write::register_evidence(
            &viewer.db,
            &EvidenceCommand {
                event_key: format!("{TAG}:source:{digest}"),
                actor_ref: viewer.member,
                source: spec,
                semantic_digest: None,
                occurred_at: None,
            },
        )
        .await?;
        let id = match outcome {
            WriteOutcome::Accepted(id)
            | WriteOutcome::Unchanged(id)
            | WriteOutcome::Duplicate(Some(id)) => id,
            _ => {
                return Err(format!(
                    "topic {} has a refused original excerpt: {outcome:?}",
                    case.key
                )
                .into());
            }
        };
        evidence.insert(id, (Role::Support, excerpt.quote.clone()));
        dependencies.push(edge("task", "original", id, "support", "fact"));
        let key = format!("source-{id}");
        fragments
            .push(json!({"fragment_key":key,"text":excerpt.quote,"claim_kind":"source_claim"}));
        dependencies.push(edge(&key, "quote", id, "support", "quote"));
    }
    for comment in comments {
        let cite = comment.citation;
        let id = comment.evidence;
        let (role, use_kind) = cite.role.edge();
        evidence.insert(id, (cite.role, cite.quote.clone()));
        dependencies.push(edge("task", "original", id, role, use_kind));
        if cite.role == Role::Support {
            let key = format!("source-{id}");
            fragments
                .push(json!({"fragment_key":key,"text":cite.quote,"claim_kind":"source_claim"}));
            dependencies.push(edge(&key, "quote", id, "support", "quote"));
        }
    }
    payload["evidence_refs"] = json!(evidence.keys().collect::<Vec<_>>());
    payload["fragments"] = json!(fragments);
    let angle = revision(
        viewer,
        case,
        sample.domain,
        sample.profile,
        payload,
        dependencies,
    )
    .await?;
    Ok(Some(Topic {
        key: case.key.clone(),
        reference,
        disposition: case.disposition,
        angles: vec![angle],
        evidence,
    }))
}

async fn write_and_verify(viewer: &Viewer, topic: Topic) -> Result<()> {
    for angle in &topic.angles {
        let outcome = write::accept_revision(&viewer.db, angle).await?;
        println!(
            "{}",
            json!({
                "key":topic.key,"task_ref":angle.object_ref,"outcome":format!("{outcome:?}")
            })
        );
        if !matches!(
            outcome,
            WriteOutcome::Accepted(_)
                | WriteOutcome::Unchanged(_)
                | WriteOutcome::Duplicate(Some(_))
        ) {
            return Err(format!("topic {} was refused by the research ledger", topic.key).into());
        }
    }
    if let Some(angle) = topic.angles.iter().find(|angle| angle.projection.is_some()) {
        let brief = read::brief(viewer, angle.profile_ref, None).await?;
        if brief["original_task"]["task_ref"] != json!(angle.object_ref)
            || brief["original_task"]["disposition"] != topic.disposition.label()
        {
            return Err(format!("topic {} has no verified original brief", topic.key).into());
        }
    }
    let detail = topics::detail(viewer, topic.reference).await?;
    let evidence = detail["evidence"]
        .as_array()
        .ok_or("topic has no evidence projection")?;
    for (id, (role, quote)) in &topic.evidence {
        if !evidence.iter().any(|item| {
            item["evidence_ref"] == json!(id)
                && item["quote"] == *quote
                && item["role"] == role.edge().0
        }) {
            return Err(format!("topic {} lost material {id} or its role", topic.key).into());
        }
    }

    let selection = composition::get(viewer, topic.reference).await?;
    let options = selection["options"]
        .as_array()
        .ok_or("topic has no composition response")?;
    let mut slots = BTreeSet::new();
    for angle in &topic.angles {
        let option = options
            .iter()
            .find(|plan| plan["task_ref"] == json!(angle.object_ref));
        if topic.disposition == Disposition::Hold {
            if option.is_some() {
                return Err(format!("held topic {} offered a writing option", topic.key).into());
            }
            continue;
        }
        let parts = option
            .and_then(|plan| plan["fragments"].as_array())
            .ok_or_else(|| format!("topic {} has no live writing fragments", topic.key))?;
        for slot in [
            "positioning",
            "tension",
            "approach",
            "step",
            "constraint",
            "quote",
        ] {
            if !parts.iter().any(|part| {
                part["slot_key"] == slot
                    && part["evidence"]
                        .as_array()
                        .is_some_and(|evidence| !evidence.is_empty())
            }) {
                return Err(format!("topic {} has no evidenced {slot} fragment", topic.key).into());
            }
            slots.insert(slot);
        }
    }
    println!(
        "{}",
        json!({
            "key":topic.key,"topic_ref":topic.reference,"status":detail["status"],"paths":detail["paths"],
            "composition_slots":slots,"references_verified":topic.evidence.len()
        })
    );
    Ok(())
}
