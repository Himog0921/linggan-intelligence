use super::super::composition::{PLAN_SCHEMA, validate_plan, verify_cross_work};
use super::*;
use crate::insights::research::reader_assets::{MATERIAL_SCHEMA, TASK_SCHEMA};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn shape(command: &RevisionCommand, edges: &[Dependency]) -> Option<&'static str> {
    let p = &command.payload;
    let Some(payload) = p.as_object() else {
        return Some("invalid_payload");
    };
    if !command
        .business_key
        .split_once(':')
        .is_some_and(|(space, id)| !space.trim().is_empty() && !id.trim().is_empty())
        || command.method_version.trim().is_empty()
        || command.schema_version.trim().is_empty()
        || !matches!(
            command.origin.as_str(),
            "imported" | "computed" | "reviewed" | "fixture"
        )
        || !matches!(
            command.state.as_str(),
            "waiting" | "ready" | "partial" | "no_signal" | "failed" | "stale" | "unavailable"
        )
    {
        return Some("invalid_revision");
    }
    let active = matches!(command.state.as_str(), "ready" | "partial");
    if !active
        && command
            .reason_code
            .as_deref()
            .is_none_or(|reason| reason.trim().is_empty())
    {
        return Some("missing_reason");
    }
    if !active
        && !matches!(
            command.kind.as_str(),
            "block" | "task" | "material" | "proposal" | "judgment"
        )
    {
        return Some("invalid_object");
    }
    if let Some(reason) = projection_shape(command) {
        return Some(reason);
    }
    let Some(keys) = fragment_keys(p) else {
        return Some("invalid_fragments");
    };
    let mut keys = keys;
    if command.kind == "task" && active && !keys.insert(task_key(p)) {
        return Some("invalid_fragments");
    }
    let Some(kind_fields) = payload_fields(&command.kind) else {
        return Some("invalid_object");
    };
    if let Some(offline) = payload.get("offline_provenance")
        && (command.origin != "imported"
            || command.method_version != "comment-understanding.v1"
            || offline["origin"] != "codex_offline_research.v1")
    {
        return Some("invalid_offline_provenance");
    }
    if unknown_payload_field(command, payload, kind_fields) {
        return Some("unknown_payload_field");
    }
    if !active {
        if command.kind == "judgment" && p["change_kind"] == "withdraw" {
            return (!(command.state == "stale"
                && keys.is_empty()
                && edges.is_empty()
                && p["review_state"] == "confirmed"
                && judgment_shape(command)))
            .then_some("invalid_judgment_withdrawal");
        }
        let allowed_inactive = ["slot", "fragments", "gap_codes", "gaps", "coverage"];
        return (!keys.is_empty()
            || !edges.is_empty()
            || payload
                .keys()
                .any(|key| !allowed_inactive.contains(&key.as_str())))
        .then_some("inactive_claim");
    }
    if !active_payload_valid(command, &keys)
        || (command.kind == "task" && !editorial_task_shape(command))
        || !reader_shape(command, edges, &keys)
    {
        return Some("invalid_payload");
    }
    if command.schema_version == PLAN_SCHEMA && !validate_plan(command, &keys, edges) {
        return Some("invalid_writing_plan");
    }
    dependency_shape(&keys, edges)
}

fn projection_shape(command: &RevisionCommand) -> Option<&'static str> {
    if let Some(projection) = &command.projection {
        let legal = match command.kind.as_str() {
            "block" => {
                matches!(
                    projection.slot.as_str(),
                    "conclusion" | "construction" | "readers" | "expression"
                ) && command.business_key == format!("{}:{}", command.profile_ref, projection.slot)
                    && command.payload["slot"] == projection.slot
            }
            "task" => projection.slot == "task",
            "judgment" => projection.slot == "judgment",
            _ => false,
        };
        return (!legal || projection.ordinal < 0 || command.schema_version == TASK_SCHEMA)
            .then_some("invalid_projection");
    }
    (command.kind == "block" || command.kind == "task" && command.schema_version != TASK_SCHEMA)
        .then_some("missing_projection")
}

fn unknown_payload_field(
    command: &RevisionCommand,
    payload: &serde_json::Map<String, Value>,
    kind_fields: &[&str],
) -> bool {
    let common_fields = ["fragments", "gap_codes", "gaps", "coverage"];
    let reader_fields: &[&str] = match (command.kind.as_str(), command.schema_version.as_str()) {
        ("material", MATERIAL_SCHEMA) => &[
            "target_key",
            "signal_kind",
            "segments",
            "participants",
            "trigger",
            "turn",
            "occurred_at",
            "observed_at",
            "limits",
            "need_ref",
            "research_unit_ref",
            "offline_provenance",
            "event_fragment_key",
        ],
        ("proposal", PLAN_SCHEMA) => &["positions", "cross_work_changes"],
        ("task", TASK_SCHEMA) => &[
            "target_key",
            "material_ref",
            "comparison",
            "need_ref",
            "research_unit_ref",
        ],
        _ => &[],
    };
    payload.keys().any(|key| {
        ![common_fields.as_slice(), kind_fields, reader_fields]
            .into_iter()
            .any(|fields| fields.contains(&key.as_str()))
    })
}

fn payload_fields(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "block" => &["slot", "task_coverage"],
        "task" => &[
            "task_ref",
            "origin",
            "parent_task_ref",
            "reader",
            "scene",
            "decision",
            "answer_scope",
            "disposition",
            "reason",
            "next_check",
            "fragment_key",
            "evidence_refs",
            "next_action",
            "editorial_use",
            "limits",
            "lifecycle",
            "stance",
            "theme_ref",
        ],
        "material" => &[
            "material_kind",
            "source_refs",
            "statement",
            "speaker_key",
            "event_key",
            "scene",
            "action",
            "condition",
            "outcome",
            "relation_state",
        ],
        "proposal" => &[
            "task_ref",
            "angle",
            "title",
            "title_fragment_key",
            "cover",
            "opening",
            "steps",
            "constraints",
            "fragment_keys",
            "method_version",
        ],
        "judgment" => &[
            "judgment_ref",
            "previous_revision_ref",
            "question",
            "claim",
            "scope",
            "unit",
            "as_of",
            "alternative",
            "discriminator",
            "counter_refs",
            "next_check",
            "change_kind",
            "reason",
            "affected_fragments",
            "review_state",
        ],
        _ => return None,
    })
}

fn active_payload_valid(command: &RevisionCommand, keys: &BTreeSet<&str>) -> bool {
    let p = &command.payload;
    match command.kind.as_str() {
        "block" => p.get("task_coverage").is_none_or(|state| {
            p["slot"] == "readers"
                && matches!(state.as_str(), Some("complete" | "partial" | "unknown"))
        }),
        "task" => {
            (p["task_ref"].is_null() || p["task_ref"] == json!(command.object_ref)) && task_shape(p)
        }
        "material" => {
            matches!(
                p["material_kind"].as_str(),
                Some("quote" | "scene" | "experience" | "need" | "expression")
            ) && matches!(
                p["relation_state"].as_str(),
                Some("verified" | "separate" | "unknown")
            ) && text_field(p, "statement")
        }
        "proposal" => {
            parse_ref(p, "task_ref").is_some()
                && text_field(p, "angle")
                && p["method_version"] == command.method_version
                && p.get("title_fragment_key")
                    .is_none_or(|key| key.as_str().is_some_and(|key| keys.contains(key)))
                && p["fragment_keys"].as_array().is_some_and(|items| {
                    items
                        .iter()
                        .all(|key| key.as_str().is_some_and(|key| keys.contains(key)))
                })
        }
        "judgment" => p["change_kind"] != "withdraw" && judgment_shape(command),
        _ => true,
    }
}

fn reader_shape(c: &RevisionCommand, edges: &[Dependency], keys: &BTreeSet<&str>) -> bool {
    let p = &c.payload;
    match c.schema_version.as_str() {
        TASK_SCHEMA => {
            c.kind == "task"
                && c.business_key.starts_with("reader:")
                && text_field(p, "target_key")
                && p["origin"] == "independent"
                && parse_ref(p, "material_ref").is_some()
                && text_field(p, "next_action")
                && text_field(p, "editorial_use")
                && p["limits"].as_array().is_some_and(|limits| {
                    limits
                        .iter()
                        .all(|item| item.as_str().is_some_and(|text| !text.trim().is_empty()))
                })
                && matches!(
                    p["comparison"]["state"].as_str(),
                    Some("existing" | "archived" | "adjacent" | "distinct")
                )
        }
        MATERIAL_SCHEMA => {
            c.kind == "material"
                && c.business_key.starts_with("reader:")
                && text_field(p, "target_key")
                && p["segments"].as_array().is_some_and(|segments| {
                    !segments.is_empty()
                        && segments.iter().enumerate().all(|(index, segment)| {
                            let Some(key) = segment["fragment_key"]
                                .as_str()
                                .filter(|key| keys.contains(key))
                            else {
                                return false;
                            };
                            let Some(id) = parse_ref(segment, "evidence_ref") else {
                                return false;
                            };
                            segment["sequence"].as_u64() == Some(index as u64 + 1)
                                && edges.iter().any(|edge| {
                                    edge.fragment_key == key
                                        && edge.evidence_ref == Some(id)
                                        && positive(edge)
                                })
                                && segment.as_object().is_some_and(|fields| {
                                    fields.iter().all(|(field, value)| {
                                        matches!(
                                            field.as_str(),
                                            "fragment_key" | "evidence_ref" | "sequence"
                                        ) || matches!(
                                            field.as_str(),
                                            "participants"
                                                | "scene"
                                                | "trigger"
                                                | "action"
                                                | "condition"
                                                | "occurred_at"
                                                | "outcome"
                                                | "turn"
                                        ) && (value.is_null()
                                            || value.as_str().is_some_and(|text| {
                                                !text.trim().is_empty() && c.origin == "reviewed"
                                            }))
                                    })
                                })
                        })
                })
                && (p["relation_state"] != "verified"
                    || (c.origin == "reviewed"
                        && p["material_kind"] == "experience"
                        && p["event_fragment_key"]
                            .as_str()
                            .is_some_and(|key| keys.contains(key))
                        && text_field(p, "event_key")
                        && text_field(p, "speaker_key")))
        }
        _ => true,
    }
}

fn dependency_shape(keys: &BTreeSet<&str>, edges: &[Dependency]) -> Option<&'static str> {
    if !keys.iter().all(|key| {
        edges
            .iter()
            .any(|edge| edge.fragment_key == *key && positive(edge))
    }) || keys.is_empty()
        || edges.is_empty()
    {
        return Some("missing_material");
    }
    if edges.windows(2).any(|pair| pair[0] == pair[1])
        || edges.iter().any(|e| {
            !keys.contains(e.fragment_key.as_str())
                || e.group_key.trim().is_empty()
                || e.evidence_ref.is_some() == e.upstream_revision_ref.is_some()
                || !matches!(
                    e.role.as_str(),
                    "support" | "limit" | "counter" | "context" | "expression"
                )
                || !matches!(
                    e.use_kind.as_str(),
                    "quote" | "fact" | "context" | "expression" | "limit"
                )
        })
    {
        return Some("invalid_dependency");
    }
    None
}

pub(super) fn fragment_keys(payload: &Value) -> Option<BTreeSet<&str>> {
    let mut keys = BTreeSet::new();
    for item in payload.get("fragments")?.as_array()? {
        let key = item["fragment_key"]
            .as_str()
            .filter(|value| !value.trim().is_empty())?;
        if !text_field(item, "text")
            || !super::super::expression::valid(item)
            || (item.get("expression_asset").is_some()
                && !matches!(
                    payload["slot"].as_str(),
                    Some("construction" | "expression")
                ))
            || !matches!(
                item["claim_kind"].as_str(),
                Some(
                    "source_claim"
                        | "reader_report"
                        | "observed_fact"
                        | "research_interpretation"
                        | "editorial_suggestion"
                )
            )
            || !item.as_object()?.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "fragment_key" | "text" | "claim_kind" | "gaps" | "expression_asset"
                )
            })
            || !keys.insert(key)
        {
            return None;
        }
    }
    Some(keys)
}

pub(super) fn positive(edge: &Dependency) -> bool {
    edge.role == "support" && !matches!(edge.use_kind.as_str(), "context" | "limit")
        || edge.role == "expression" && edge.use_kind == "expression"
}

fn text_field(value: &Value, key: &str) -> bool {
    value[key].as_str().is_some_and(|s| !s.trim().is_empty())
}

fn parse_ref(value: &Value, key: &str) -> Option<Uuid> {
    value[key].as_str()?.parse().ok()
}

pub(super) fn task_key(payload: &Value) -> &str {
    payload["fragment_key"].as_str().unwrap_or("task")
}

fn task_shape(p: &Value) -> bool {
    (p["origin"] == "original" && p["parent_task_ref"].is_null()
        || p["origin"] == "independent"
            && (p["parent_task_ref"].is_null() || parse_ref(p, "parent_task_ref").is_some()))
        && ["reader", "scene", "decision", "answer_scope"]
            .into_iter()
            .all(|key| text_field(p, key))
        && match p["disposition"].as_str() {
            Some("hold") => text_field(p, "reason") && text_field(p, "next_check"),
            Some("attach" | "add_angle" | "propose") => true,
            _ => false,
        }
}

fn editorial_task_shape(command: &RevisionCommand) -> bool {
    let payload = &command.payload;
    let bounded = |value: &Value| {
        value.as_str().is_some_and(|text| {
            !text.trim().is_empty() && text.chars().count() <= 500 && !text.contains(['█', '�'])
        })
    };
    ["next_action", "editorial_use"]
        .iter()
        .all(|key| payload[*key].is_null() || bounded(&payload[*key]))
        && (payload["limits"].is_null()
            || payload["limits"]
                .as_array()
                .is_some_and(|limits| limits.iter().all(bounded)))
        && (payload["lifecycle"].is_null()
            || (command.origin == "reviewed"
                && payload["lifecycle"] == "archived"
                && text_field(payload, "reason")))
        && (payload["stance"].is_null()
            || (command.origin == "reviewed" && payload["stance"] == "counter"))
        && (payload["theme_ref"].is_null()
            || (command.origin == "reviewed" && parse_ref(payload, "theme_ref").is_some()))
}

fn judgment_shape(command: &RevisionCommand) -> bool {
    let p = &command.payload;
    (p["judgment_ref"].is_null() || p["judgment_ref"] == json!(command.object_ref))
        && p["previous_revision_ref"] == json!(command.previous_revision_ref)
        && ["question", "claim", "unit", "as_of", "reason", "next_check"]
            .into_iter()
            .all(|key| text_field(p, key))
        && p["scope"].as_object().is_some_and(|scope| {
            scope.contains_key("conditions") && scope.contains_key("sample_range")
        })
        && (text_field(p, "alternative") || text_field(p, "discriminator"))
        && p["counter_refs"].is_array()
        && p["affected_fragments"].is_array()
        && matches!(
            p["change_kind"].as_str(),
            Some("initial" | "keep" | "narrow" | "amend" | "withdraw" | "pending")
        )
        && matches!(
            p["review_state"].as_str(),
            Some("proposed" | "confirmed" | "rejected")
        )
        && (p["review_state"] != "confirmed" || command.origin == "reviewed")
        && (command.projection.is_none() || p["review_state"] == "confirmed")
}

pub(super) async fn projection_conflict(
    conn: &mut PgConnection,
    c: &RevisionCommand,
) -> Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT FROM insights_research_brief_item WHERE
            (object_ref=$1 AND (profile_ref<>$2 OR slot<>$3 OR $3 IS NULL))
            OR (profile_ref=$2 AND slot=$3 AND object_ref<>$1 AND (
              $3 IN ('conclusion','construction','readers','expression') OR
              ($3='task' AND $4 AND EXISTS(
                  SELECT FROM insights_research_revision r WHERE r.revision_ref=insights_research_brief_item.revision_ref
                  AND r.payload->>'origin'='original' AND r.schema_version<>$5)))))",
    ).bind(c.object_ref).bind(c.profile_ref).bind(c.projection.as_ref().map(|p| &p.slot))
    .bind(c.payload["origin"] == "original" && c.schema_version != super::super::work_lane::METHOD)
    .bind(super::super::work_lane::METHOD)
    .fetch_one(conn).await
}

pub(super) async fn evidence_spec(conn: &mut PgConnection, id: Uuid) -> Result<Option<SourceSpec>> {
    let row = sqlx::query(
        "SELECT source_domain_ref,content_public_ref,kind,stable_key,source_ref,source_version,raw_digest,locator
         FROM insights_research_source_version WHERE evidence_ref=$1",
    ).bind(id).fetch_optional(conn).await?;
    row.map(|r| {
        Ok(SourceSpec {
            source_domain_ref: r.try_get("source_domain_ref")?,
            content_public_ref: r.try_get("content_public_ref")?,
            kind: r.try_get("kind")?,
            stable_key: r.try_get("stable_key")?,
            source_ref: r.try_get("source_ref")?,
            source_version: r.try_get("source_version")?,
            raw_digest: r.try_get("raw_digest")?,
            locator: r.try_get("locator")?,
        })
    })
    .transpose()
}

pub(super) async fn withdrawals(conn: &mut PgConnection, evidence: Uuid) -> Result<Vec<Uuid>> {
    sqlx::query_scalar(
        "SELECT w.event_ref FROM insights_research_event w WHERE w.target_ref=$1 AND w.event_kind='source_withdrawn'
         AND NOT EXISTS(SELECT FROM insights_research_event r WHERE r.event_kind='source_restored' AND r.before_ref=w.event_ref)
         ORDER BY w.event_ref",
    ).bind(evidence).fetch_all(conn).await
}

pub(super) async fn verified_edge(
    conn: &mut PgConnection,
    domain: Uuid,
    target: &scope::SourceScope,
    edge: &Dependency,
    id: Uuid,
) -> Result<Option<source::VerifiedSource>> {
    let Some(spec) = evidence_spec(conn, id).await? else {
        return Ok(None);
    };
    let Some(scope) =
        scope::source_scope(conn, spec.source_domain_ref, spec.content_public_ref).await?
    else {
        return Ok(None);
    };
    if !scope::permits_use(
        domain,
        target,
        spec.source_domain_ref,
        &scope,
        &edge.use_kind,
        &edge.role,
    ) || !withdrawals(conn, id).await?.is_empty()
    {
        return Ok(None);
    }
    source::recheck(conn, &spec).await
}

pub(super) async fn verify(
    conn: &mut PgConnection,
    c: &RevisionCommand,
    domain: Uuid,
    target: &scope::SourceScope,
    edges: &[Dependency],
) -> Result<Option<&'static str>> {
    if c.origin == "fixture"
        && !sqlx::query_scalar::<_, bool>(
            "SELECT current_database() ~ '^linggan_intelligence_proof_[0-9]{14}_[0-9]+_[0-9a-f]{8}$'",
        )
        .fetch_one(&mut *conn)
        .await?
    {
        return Ok(Some("fixture_requires_proof_database"));
    }
    let writing_plan = c.kind == "proposal" && c.schema_version == PLAN_SCHEMA;
    let expression = c
        .projection
        .as_ref()
        .is_some_and(|p| p.slot == "expression")
        || c.payload["material_kind"] == "expression";
    if !matches!(target.purpose.as_deref(), Some("operating" | "expression"))
        || !expression
            && (target.purpose.as_deref() != Some("operating") || target.role != "primary")
    {
        return Ok(Some("usage_not_permitted"));
    }

    if let Some(task) = parse_ref(&c.payload, "task_ref").filter(|_| c.kind == "proposal")
        && !task_available(conn, c.profile_ref, task, true).await?
    {
        return Ok(Some("task_on_hold_or_unavailable"));
    }
    if let Some(parent) = parse_ref(&c.payload, "parent_task_ref")
        && (parent == c.object_ref || !task_available(conn, c.profile_ref, parent, false).await?)
    {
        return Ok(Some("parent_task_unavailable"));
    }

    let mut comments = BTreeMap::new();
    for edge in edges {
        if !expression
            && !writing_plan
            && (edge.role == "expression" || edge.use_kind == "expression")
        {
            return Ok(Some("usage_not_permitted"));
        }
        if let Some(id) = edge.evidence_ref {
            let Some(verified) = verified_edge(conn, domain, target, edge, id).await? else {
                return Ok(Some("dependency_unavailable"));
            };
            if let Some(comment) = verified.comment {
                comments.insert(id, comment);
            }
        } else if let Some(upstream) = edge.upstream_revision_ref
            && !upstream_available(conn, c.object_ref, domain, target, edge, upstream).await?
        {
            return Ok(Some("upstream_unavailable"));
        }
    }

    if writing_plan && !verify_cross_work(conn, c, edges).await? {
        return Ok(Some("cross_work_effect_unverified"));
    }
    if unverified_payload_references(&c.payload, edges) {
        return Ok(Some("payload_reference_without_dependency"));
    }
    Ok(comment_relation_error(c, &comments, edges))
}

fn unverified_payload_references(payload: &Value, edges: &[Dependency]) -> bool {
    ["source_refs", "evidence_refs", "counter_refs"]
        .into_iter()
        .any(|key| {
            payload.get(key).is_some_and(|value| {
                value.as_array().is_none_or(|refs| {
                    refs.iter().any(|reference| {
                        reference
                            .as_str()
                            .and_then(|v| v.parse::<Uuid>().ok())
                            .is_none_or(|id| {
                                !edges.iter().any(|edge| {
                                    edge.evidence_ref == Some(id)
                                        && (key != "counter_refs" || edge.role == "counter")
                                })
                            })
                    })
                })
            })
        })
}

fn comment_relation_error(
    c: &RevisionCommand,
    comments: &BTreeMap<Uuid, source::CommentIdentity>,
    edges: &[Dependency],
) -> Option<&'static str> {
    if c.kind == "material"
        && (c.payload["relation_state"] == "verified" || text_field(&c.payload, "event_key"))
    {
        if c.schema_version == MATERIAL_SCHEMA && c.payload["relation_state"] == "verified" {
            return reviewed_event_error(&c.payload, comments, edges);
        }
        let identities: BTreeMap<_, _> = comments
            .values()
            .map(|id| (id.stable_key.as_str(), id))
            .collect();
        if identities.values().any(|id| {
            c.payload["speaker_key"]
                .as_str()
                .is_some_and(|speaker| id.speaker_key.as_deref() != Some(speaker))
        }) {
            return Some("speaker_unverified");
        }
        if identities.len() > 1 {
            let mut linked = 0;
            for child in identities.values() {
                if let Some(parent) = child
                    .confirmed_target_key
                    .as_deref()
                    .and_then(|id| identities.get(id))
                    && parent.speaker_key.is_some()
                    && parent.speaker_key == child.speaker_key
                    && child.context_version.is_some()
                {
                    linked += 1;
                }
            }
            // A direct reply and same author establish a relation, not what event the two reports describe.
            if linked + 1 != identities.len()
                || c.origin != "reviewed"
                || !text_field(&c.payload, "event_key")
            {
                return Some("relation_unverified");
            }
        }
        if identities.is_empty() {
            return Some("relation_unverified");
        }
    }
    None
}

fn reviewed_event_error(
    payload: &Value,
    comments: &BTreeMap<Uuid, source::CommentIdentity>,
    edges: &[Dependency],
) -> Option<&'static str> {
    let key = payload["event_fragment_key"].as_str()?;
    let segments = payload["segments"].as_array()?;
    let Some(turns) = segments
        .iter()
        .map(|segment| parse_ref(segment, "evidence_ref").and_then(|id| comments.get(&id)))
        .collect::<Option<Vec<_>>>()
    else {
        return Some("event_evidence_unverified");
    };
    let speaker = payload["speaker_key"].as_str();
    if speaker.is_none()
        || turns
            .iter()
            .any(|turn| turn.speaker_key.as_deref() != speaker)
    {
        return Some("speaker_unverified");
    }
    // Participants are reviewed annotations, independent of who posted each
    // comment. A reporter can describe both their own and another person's acts.
    let participant = segments
        .iter()
        .find_map(|segment| segment["participants"].as_str());
    if participant.is_some()
        && segments
            .iter()
            .any(|segment| segment["participants"].as_str() != participant)
    {
        return Some("event_participants_unverified");
    }

    let mut event_sources = BTreeSet::new();
    let mut groups = BTreeSet::new();
    for edge in edges
        .iter()
        .filter(|edge| edge.fragment_key == key && positive(edge))
    {
        let Some(id) = edge.evidence_ref.and_then(|id| comments.get(&id)) else {
            return Some("event_evidence_unverified");
        };
        event_sources.insert((id.content_public_ref, id.stable_key.as_str()));
        groups.insert(edge.group_key.as_str());
    }
    if event_sources.len() < 2 || groups.len() != 1 {
        return Some("event_evidence_unverified");
    }
    let questions: BTreeMap<_, _> = edges
        .iter()
        .filter(|edge| {
            edge.fragment_key == key
                && edge.role == "context"
                && edge.use_kind == "context"
                && groups.contains(edge.group_key.as_str())
        })
        .filter_map(|edge| edge.evidence_ref.and_then(|id| comments.get(&id)))
        .filter(|id| {
            id.parent_excerpt.is_some()
                && id.speaker_key.is_some()
                && id.speaker_key.as_deref() != speaker
        })
        .map(|id| ((id.content_public_ref, id.stable_key.as_str()), id))
        .collect();

    let mut linked = BTreeSet::new();
    for turn in turns {
        let identity = (turn.content_public_ref, turn.stable_key.as_str());
        if !linked.is_empty() && !linked.contains(&identity) {
            let parent = turn
                .confirmed_target_key
                .as_deref()
                .map(|key| (turn.content_public_ref, key));
            let follows = parent.is_some_and(|parent| {
                (turn.context_version.is_some() && linked.contains(&parent))
                    || (turn.parent_excerpt.is_some()
                        && questions.get(&parent).is_some_and(|question| {
                            question
                                .confirmed_target_key
                                .as_deref()
                                .is_some_and(|prior| {
                                    linked.contains(&(question.content_public_ref, prior))
                                })
                        }))
            });
            if !follows {
                return Some("event_sequence_unverified");
            }
        }
        linked.insert(identity);
    }
    (event_sources != linked).then_some("event_evidence_unverified")
}

async fn task_available(
    conn: &mut PgConnection,
    profile: Uuid,
    task: Uuid,
    writable: bool,
) -> Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_brief_item i JOIN insights_research_revision r USING(revision_ref)
           WHERE i.profile_ref=$1 AND i.object_ref=$2 AND i.slot='task' AND r.state IN ('ready','partial')
           AND (NOT $3 OR r.payload->>'disposition' IN ('attach','add_angle','propose'))
         UNION ALL
         SELECT FROM insights_research_revision r JOIN insights_research_event e ON e.after_ref=r.revision_ref
         JOIN insights_research_object o ON o.object_ref=r.object_ref AND o.kind='task'
         JOIN insights_note_semantic_profile p ON p.profile_ref=e.profile_ref AND p.domain_ref=o.domain_ref
         WHERE $3 AND p.profile_ref=$1 AND o.object_ref=$2 AND r.schema_version='insights-reader-task.v1'
           AND e.event_kind IN ('revision_accepted','projection_rechecked') AND r.state IN ('ready','partial')
           AND r.payload->>'disposition' IN ('attach','add_angle','propose')
           AND NOT EXISTS(SELECT FROM insights_research_revision next WHERE next.object_ref=$2 AND next.revision>r.revision))",
    ).bind(profile).bind(task).bind(writable).fetch_one(conn).await
}

async fn upstream_available(
    conn: &mut PgConnection,
    object: Uuid,
    domain: Uuid,
    target: &scope::SourceScope,
    edge: &Dependency,
    upstream: Uuid,
) -> Result<bool> {
    let nodes: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "WITH RECURSIVE tree(revision_ref) AS (
            SELECT $1::uuid UNION SELECT d.upstream_revision_ref FROM tree
            JOIN insights_research_dependency d USING(revision_ref) WHERE d.upstream_revision_ref IS NOT NULL
         )
         SELECT r.revision_ref,r.object_ref,
            r.state IN ('ready','partial') AND NOT EXISTS(
               SELECT FROM insights_research_revision newer WHERE newer.object_ref=r.object_ref AND newer.revision>r.revision)
            FROM tree JOIN insights_research_revision r USING(revision_ref)",
    ).bind(upstream).fetch_all(&mut *conn).await?;
    if nodes.is_empty()
        || nodes
            .iter()
            .any(|(_, ancestor, live)| *ancestor == object || !live)
    {
        return Ok(false);
    }
    let mut has_evidence = false;
    for (revision, _, _) in nodes {
        for support in edges(conn, revision).await? {
            if let Some(id) = support.evidence_ref {
                if verified_edge(conn, domain, target, &support, id)
                    .await?
                    .is_none()
                    || verified_edge(conn, domain, target, edge, id)
                        .await?
                        .is_none()
                {
                    return Ok(false);
                }
                has_evidence |= positive(&support);
            }
        }
    }
    Ok(has_evidence)
}

pub(super) async fn equivalent(
    conn: &mut PgConnection,
    c: &RevisionCommand,
    previous: &Revision,
    proposed: &[Dependency],
) -> Result<bool> {
    let projected: Option<(String, i32)> = sqlx::query_as(
        "SELECT slot,ordinal FROM insights_research_brief_item WHERE revision_ref=$1 AND profile_ref=$2",
    ).bind(previous.reference).bind(c.profile_ref).fetch_optional(&mut *conn).await?;
    let mut prior_payload = previous.payload.clone();
    if c.kind == "judgment" {
        prior_payload["previous_revision_ref"] = c.payload["previous_revision_ref"].clone();
    }
    Ok(previous.method == c.method_version
        && previous.schema == c.schema_version
        && previous.state == c.state
        && previous.reason == c.reason_code
        && prior_payload == c.payload
        && projected == c.projection.as_ref().map(|p| (p.slot.clone(), p.ordinal))
        && edges(conn, previous.reference).await? == proposed)
}

pub(super) async fn result_available(
    conn: &mut PgConnection,
    c: &FulfillmentCommand,
    domain: Uuid,
    profile: Uuid,
    target: &scope::SourceScope,
) -> Result<bool> {
    let projected: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_brief_item i JOIN insights_research_revision r USING(revision_ref)
           WHERE i.profile_ref=$1 AND i.slot=$2 AND i.revision_ref=$3 AND r.state IN ('ready','partial'))",
    ).bind(profile).bind(&c.component_key).bind(c.revision_ref).fetch_one(&mut *conn).await?;
    if !projected {
        return Ok(false);
    }
    let dependencies = edges(conn, c.revision_ref).await?;
    let mut groups = BTreeMap::<_, (bool, bool)>::new();
    for edge in &dependencies {
        let verified = if let Some(id) = edge.evidence_ref {
            verified_edge(conn, domain, target, edge, id)
                .await?
                .is_some()
        } else if let Some(upstream) = edge.upstream_revision_ref {
            upstream_available(conn, Uuid::nil(), domain, target, edge, upstream).await?
        } else {
            false
        };
        let group = groups
            .entry((&edge.fragment_key, &edge.group_key))
            .or_insert((true, false));
        group.0 &= verified;
        group.1 |= positive(edge);
    }
    Ok(groups.values().any(|(valid, positive)| *valid && *positive))
}
