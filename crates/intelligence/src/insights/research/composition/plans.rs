use crate::insights::{
    discovery::Viewer,
    research::{
        read::{self, ReadError},
        read_graph::{self, Contribution, Evidence, Graph, Revision, core_key, payload_fragments},
        scope::{self, SourceScope},
        topics,
        write::{Dependency, RevisionCommand},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(in crate::insights::research) const PLAN_SCHEMA: &str = "insights-writing-plan.v1";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub slot_key: String,
    pub plan_ref: Uuid,
    pub revision_ref: Uuid,
    pub fragment_key: String,
    #[serde(default)]
    pub note: Option<String>,
}

impl Pin {
    pub(in crate::insights::research) fn valid(&self) -> bool {
        label(&self.slot_key).is_some()
            && !self.fragment_key.trim().is_empty()
            && self.fragment_key.len() <= 512
            && self
                .note
                .as_ref()
                .is_none_or(|note| note.chars().count() <= 2000)
    }

    pub(super) fn same_fragment(&self, other: &Self) -> bool {
        self.slot_key == other.slot_key
            && self.plan_ref == other.plan_ref
            && self.revision_ref == other.revision_ref
            && self.fragment_key == other.fragment_key
    }
}

#[derive(Clone, Serialize)]
pub(super) struct Fragment {
    fragment_key: String,
    slot_key: String,
    label: &'static str,
    text: String,
    evidence: Vec<Value>,
    #[serde(skip)]
    editorial_suggestion: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    cross_work_changes: Vec<CrossWork>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CrossWork {
    profile_ref: Uuid,
    changed: String,
    retained_fragment_keys: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct Plan {
    plan_ref: Uuid,
    revision_ref: Uuid,
    task_ref: Uuid,
    profile_ref: Uuid,
    angle: String,
    state: &'static str,
    fragments: Vec<Fragment>,
}

impl Plan {
    fn fragment(&self, pin: &Pin) -> Option<&Fragment> {
        self.fragments.iter().find(|fragment| {
            fragment.fragment_key == pin.fragment_key && fragment.slot_key == pin.slot_key
        })
    }
}

#[derive(Serialize)]
pub(super) struct Gap {
    pub gap_key: String,
    pub component_key: &'static str,
    pub profile_ref: Uuid,
    pub label: &'static str,
}

pub(super) struct Item<'a> {
    pub pin: &'a Pin,
    pub fragment: Option<&'a Fragment>,
}

impl Item<'_> {
    pub fn public(&self) -> Value {
        let mut value = json!(self.pin);
        value["state"] = json!(if self.fragment.is_some() {
            "available"
        } else {
            "unavailable"
        });
        value["label"] = json!(label(&self.pin.slot_key));
        value["text"] = json!(self.fragment.map(|f| &f.text));
        value["evidence"] = json!(self.fragment.map_or(&[][..], |f| f.evidence.as_slice()));
        value
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    pub archived: bool,
    pub domain: Uuid,
    pub options: Vec<Plan>,
    pub gaps: Vec<Gap>,
    profiles: BTreeSet<Uuid>,
    historical: BTreeMap<(Uuid, Uuid), Plan>,
}

impl Catalog {
    pub(super) fn current(&self, pin: &Pin) -> Option<&Fragment> {
        self.options
            .iter()
            .find(|plan| plan.plan_ref == pin.plan_ref && plan.revision_ref == pin.revision_ref)?
            .fragment(pin)
    }

    pub(super) fn selected(&self, pin: &Pin) -> Option<&Fragment> {
        self.current(pin).or_else(|| {
            self.historical
                .get(&(pin.plan_ref, pin.revision_ref))?
                .fragment(pin)
        })
    }

    pub(super) fn retain_pins(&mut self, pins: &[Pin]) {
        self.historical.retain(|(plan, revision), _| {
            pins.iter()
                .any(|pin| pin.plan_ref == *plan && pin.revision_ref == *revision)
        });
    }

    pub(super) fn has_profile(&self, profile: Uuid) -> bool {
        self.profiles.contains(&profile)
    }
}

pub(in crate::insights::research) struct WritingFragment {
    pub profile: Option<Uuid>,
    pub text: String,
    pub evidence: Vec<Value>,
    pub editorial_use: Option<String>,
    pub reference_only: bool,
    pub expression_only: bool,
    pub limits: Option<String>,
}

impl Catalog {
    pub(super) fn writing_fragment(
        &self,
        pin: &Pin,
        allow_history: bool,
        include_plan_limits: bool,
    ) -> Option<WritingFragment> {
        let matches =
            |plan: &&Plan| plan.plan_ref == pin.plan_ref && plan.revision_ref == pin.revision_ref;
        let (plan, fragment) = self
            .options
            .iter()
            .filter(matches)
            .find_map(|plan| Some((plan, plan.fragment(pin)?)))
            .or_else(|| {
                let plan = self.historical.get(&(pin.plan_ref, pin.revision_ref))?;
                allow_history
                    .then(|| (plan, plan.fragment(pin)))
                    .and_then(|(plan, fragment)| Some((plan, fragment?)))
            })?;
        let reference_only = fragment
            .evidence
            .iter()
            .all(|item| item["role"] != "support");
        let expression_only = fragment
            .evidence
            .iter()
            .all(|item| item["role"] == "expression");
        let profile = fragment
            .evidence
            .iter()
            .find_map(|entry| entry["profile_ref"].as_str()?.parse().ok());
        let guidance = fragment
            .cross_work_changes
            .iter()
            .map(|change| change.changed.as_str());
        let reference_limit =
            (reference_only && fragment.cross_work_changes.is_empty()).then(|| {
                if fragment
                    .evidence
                    .iter()
                    .any(|item| item["role"] == "counter")
                {
                    "只作为独立反例对照。"
                } else {
                    "只参考表达或适用边界。"
                }
            });
        let plan_limits = plan
            .fragments
            .iter()
            .filter(|part| {
                include_plan_limits
                    && part.slot_key == "constraint"
                    && part.fragment_key.starts_with("limit-")
            })
            .map(|part| part.text.as_str());
        let mut seen = BTreeSet::new();
        let lines: Vec<_> = guidance
            .chain(reference_limit)
            .chain(plan_limits)
            .flat_map(str::lines)
            .map(str::trim)
            .filter(|line| !line.is_empty() && seen.insert(*line))
            .collect();
        Some(WritingFragment {
            profile,
            text: fragment.text.clone(),
            evidence: fragment.evidence.clone(),
            editorial_use: (expression_only && fragment.editorial_suggestion)
                .then(|| fragment.text.clone()),
            reference_only,
            expression_only,
            limits: (!lines.is_empty()).then(|| lines.join("\n")),
        })
    }
}

#[derive(Deserialize)]
struct Angle {
    task_ref: Uuid,
    revision_ref: Uuid,
    profile_ref: Uuid,
}

type Block = (Uuid, Uuid, String);
type Roots = (Uuid, Uuid);

struct Inputs {
    roots: Vec<Roots>,
    blocks: Vec<Block>,
}

pub(super) async fn load(
    conn: &mut PgConnection,
    viewer: &Viewer,
    topic: Uuid,
    pins: &[Pin],
) -> Result<Catalog, ReadError> {
    let info = topics::load(conn, viewer, topic).await?;
    let current: Vec<Angle> = from_value(&info["angles"])?;
    let domain: Uuid = from_value(&info["domain_ref"])?;
    let profiles: BTreeSet<_> = current.iter().map(|a| a.profile_ref).collect();
    let profile_refs: Vec<_> = profiles.iter().copied().collect();
    let mut catalog = Catalog {
        archived: info["status"] == "archived",
        domain,
        profiles,
        ..Default::default()
    };

    let current_inputs = current_inputs(conn, domain, &current, &profile_refs).await?;
    let history = historic_inputs(conn, domain, pins).await?;
    let roots: Vec<_> = current
        .iter()
        .map(|a| a.revision_ref)
        .chain(
            current_inputs
                .roots
                .iter()
                .chain(&history.roots)
                .map(|(revision, _)| *revision),
        )
        .chain(
            current_inputs
                .blocks
                .iter()
                .chain(&history.blocks)
                .map(|(_, revision, _)| *revision),
        )
        .collect();
    let rows = read_graph::load(conn, None, &roots).await?;
    let domains = scope::authorized_domains(conn, viewer.member, &viewer.domains).await?;
    let evidence = evidence_for(conn, &domains, &rows).await?;
    // A composition belongs to an operating task; expression candidates carry
    // their own expression-only edges and cannot grant factual permissions.
    let target = SourceScope {
        purpose: Some("operating".into()),
        role: "primary".into(),
        read_enabled: true,
    };
    let graph = Graph {
        domain,
        scope: &target,
        revisions: rows.iter().map(|row| (row.reference, row)).collect(),
        evidence: &evidence,
        domains: &domains,
    };

    catalog.options = compose_plans(&current, &current_inputs.blocks, &graph);
    for plan in &catalog.options {
        if !catalog
            .gaps
            .iter()
            .any(|gap| gap.profile_ref == plan.profile_ref)
            && let Some(gap) =
                construction_gap(conn, viewer, plan.profile_ref, plan.task_ref).await?
        {
            catalog.gaps.push(gap);
        }
    }

    for (revision, profile) in &current_inputs.roots {
        let Some(row) = graph.revisions.get(revision) else {
            continue;
        };
        let Some(task) = id(&row.payload["task_ref"]) else {
            continue;
        };
        if catalog
            .options
            .iter()
            .any(|option| option.task_ref == task && option.profile_ref == *profile)
        {
            catalog
                .options
                .push(reviewed_plan(row, task, *profile, &graph, false));
        }
    }
    project_history(
        conn,
        viewer,
        history,
        &current_inputs.blocks,
        pins,
        &graph,
        &mut catalog,
    )
    .await?;
    // Archiving closes new choices. Existing pins stay readable through
    // the same evidence checks as other historical fragments.
    if catalog.archived {
        catalog.options.clear();
        catalog.gaps.clear();
    }
    Ok(catalog)
}

async fn current_inputs(
    conn: &mut PgConnection,
    domain: Uuid,
    current: &[Angle],
    profile_refs: &[Uuid],
) -> sqlx::Result<Inputs> {
    let tasks: Vec<_> = current.iter().map(|a| a.task_ref.to_string()).collect();
    let proposals: Vec<Roots> = sqlx::query_as(
        "SELECT r.revision_ref,e.profile_ref FROM insights_research_revision r
         JOIN insights_research_object o USING(object_ref)
         JOIN LATERAL (SELECT profile_ref FROM insights_research_event e WHERE e.target_ref=o.object_ref
             AND e.event_kind='revision_accepted' AND e.profile_ref=ANY($3)
             ORDER BY e.received_at DESC LIMIT 1) e ON true
         WHERE o.kind='proposal' AND o.domain_ref=$1 AND r.payload->>'task_ref'=ANY($2)
           AND NOT EXISTS(SELECT FROM insights_research_revision n WHERE n.object_ref=r.object_ref AND n.revision>r.revision)
         ORDER BY r.recorded_at DESC,r.revision_ref",
    ).bind(domain).bind(&tasks).bind(profile_refs).fetch_all(&mut *conn).await?;

    let blocks: Vec<Block> = sqlx::query_as(
        "SELECT p.profile_ref,p.revision_ref,p.slot FROM insights_research_brief_item p
         WHERE p.profile_ref=ANY($1) AND p.slot IN ('construction','expression')
         ORDER BY p.profile_ref,p.slot,p.revision_ref",
    )
    .bind(profile_refs)
    .fetch_all(&mut *conn)
    .await?;

    Ok(Inputs {
        roots: proposals,
        blocks,
    })
}

async fn historic_inputs(
    conn: &mut PgConnection,
    domain: Uuid,
    pins: &[Pin],
) -> sqlx::Result<Inputs> {
    // Historic inputs come only from the member's persisted selection. Live
    // task, profile, domain and source checks still precede their projection.
    let pinned_refs: Vec<_> = pins.iter().map(|pin| pin.revision_ref).collect();
    let historic: Vec<Roots> = sqlx::query_as(
        "SELECT DISTINCT ON (r.revision_ref) r.revision_ref,e.profile_ref
         FROM insights_research_revision r JOIN insights_research_object o USING(object_ref)
         JOIN insights_research_event e ON e.target_ref=o.object_ref AND e.profile_ref IS NOT NULL
            AND e.event_kind IN ('revision_accepted','projection_rechecked')
         WHERE r.revision_ref=ANY($1) AND o.domain_ref=$2 AND o.kind IN ('task','proposal')
         ORDER BY r.revision_ref,(e.after_ref=r.revision_ref) DESC,e.received_at DESC",
    )
    .bind(&pinned_refs)
    .bind(domain)
    .fetch_all(&mut *conn)
    .await?;

    let asset_refs: Vec<_> = pins
        .iter()
        .filter_map(|pin| asset_ref(&pin.fragment_key))
        .collect();
    let historic_assets: Vec<Block> = sqlx::query_as(
        "SELECT DISTINCT ON (r.revision_ref) e.profile_ref,r.revision_ref,
            CASE WHEN o.kind='task' THEN 'paired_task' ELSE r.payload->>'slot' END AS slot
         FROM insights_research_revision r JOIN insights_research_object o USING(object_ref)
         JOIN insights_research_event e ON e.target_ref=o.object_ref AND e.profile_ref IS NOT NULL
            AND e.event_kind IN ('revision_accepted','projection_rechecked')
         WHERE r.revision_ref=ANY($1) AND (o.kind='task' OR
            o.kind='block' AND r.payload->>'slot' IN ('construction','expression'))
         ORDER BY r.revision_ref,(e.after_ref=r.revision_ref) DESC,e.received_at DESC",
    )
    .bind(&asset_refs)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Inputs {
        roots: historic,
        blocks: historic_assets,
    })
}

fn compose_plans(current: &[Angle], blocks: &[Block], graph: &Graph<'_>) -> Vec<Plan> {
    let mut plans = Vec::new();
    for angle in current {
        let Some(task) = graph.revisions.get(&angle.revision_ref) else {
            continue;
        };
        if task.object_ref != angle.task_ref
            || task.payload["lifecycle"] == "archived"
            || task.payload["disposition"] == "hold"
            || task.payload["stance"] == "counter"
            || task.payload["counter"] == true
        {
            continue;
        }
        let mut plan = task_plan(task, angle.profile_ref, graph, false);
        for (profile, revision, slot) in blocks
            .iter()
            .filter(|(profile, _, _)| *profile == angle.profile_ref)
        {
            if let Some(asset) = graph.revisions.get(revision) {
                add_asset(&mut plan, asset, *profile, slot, graph, false);
            }
        }
        // Same-work expression is preferred. In its absence, a peer's approved
        // expression can serve only the concrete title/visual location, with
        // its own source and an explicit statement of what remains if removed.
        for (profile, revision, slot) in blocks
            .iter()
            .filter(|(profile, _, slot)| *profile != angle.profile_ref && slot == "expression")
        {
            if let Some(asset) = graph.revisions.get(revision) {
                add_asset(&mut plan, asset, *profile, slot, graph, false);
            }
            if ["title", "visual"]
                .into_iter()
                .all(|slot| plan.fragments.iter().any(|part| part.slot_key == slot))
            {
                break;
            }
        }
        for peer in current
            .iter()
            .filter(|peer| peer.profile_ref != angle.profile_ref)
        {
            if let Some(peer_task) = graph.revisions.get(&peer.revision_ref) {
                add_peer(&mut plan, peer_task, peer.profile_ref, graph, false);
            }
        }
        plan.state = completeness(&plan.fragments);
        plans.push(plan);
    }
    plans
}

async fn construction_gap(
    conn: &mut PgConnection,
    viewer: &Viewer,
    profile: Uuid,
    task: Uuid,
) -> Result<Option<Gap>, ReadError> {
    let construction = read::member_blocks(conn, profile, viewer.member)
        .await?
        .into_iter()
        .find(|block| block["slot"] == "construction");
    let complete = match construction {
        Some(block) => read::complete_revision(conn, &block, "construction")
            .await?
            .is_some(),
        None => false,
    };
    if !complete {
        let work: Uuid = sqlx::query_scalar(
            "SELECT subject_ref FROM insights_note_semantic_profile WHERE profile_ref=$1",
        )
        .bind(profile)
        .fetch_one(&mut *conn)
        .await?;
        let input = super::super::schedule::materials_for_research(conn, work).await?;
        return Ok(Some(Gap::construction(profile, task, &input)));
    }
    Ok(None)
}

async fn project_history(
    conn: &mut PgConnection,
    viewer: &Viewer,
    history: Inputs,
    blocks: &[Block],
    pins: &[Pin],
    graph: &Graph<'_>,
    catalog: &mut Catalog,
) -> Result<(), ReadError> {
    for (revision, profile) in history.roots {
        let Some(row) = graph.revisions.get(&revision) else {
            continue;
        };
        let Some(task) = (if row.kind == "task" {
            Some(row.object_ref)
        } else {
            id(&row.payload["task_ref"])
        }) else {
            continue;
        };
        // A historical work can stay part of a multi-work topic only while the
        // exact work and its research purpose remain readable by this member.
        if !operating_profile(conn, viewer, profile).await? {
            continue;
        }
        let held: bool = sqlx::query_scalar(
            "SELECT coalesce((SELECT payload->>'disposition'='hold'
                FROM insights_research_revision WHERE object_ref=$1 ORDER BY revision DESC LIMIT 1),false)",
        ).bind(task).fetch_one(&mut *conn).await?;
        if held {
            continue;
        }
        let mut plan = if row.kind == "task" {
            task_plan(row, profile, graph, true)
        } else {
            reviewed_plan(row, task, profile, graph, true)
        };
        if row.kind == "task" {
            for pin in pins.iter().filter(|pin| pin.revision_ref == revision) {
                if let Some(asset) =
                    asset_ref(&pin.fragment_key).and_then(|id| graph.revisions.get(&id))
                {
                    let source = history
                        .blocks
                        .iter()
                        .chain(blocks)
                        .find(|(_, rev, _)| *rev == asset.reference);
                    if let Some((source_profile, _, slot)) = source {
                        let readable = match read::profile(
                            conn,
                            viewer.member,
                            viewer.members.as_deref(),
                            &viewer.domains,
                            *source_profile,
                        )
                        .await
                        {
                            Ok(scope) => {
                                scope.enabled() && (slot == "expression" || !scope.for_expression())
                            }
                            Err(ReadError::Database(error)) => return Err(error.into()),
                            _ => false,
                        };
                        if !readable {
                            continue;
                        }
                        if slot == "paired_task" {
                            add_peer(&mut plan, asset, *source_profile, graph, true);
                        } else {
                            add_asset(&mut plan, asset, *source_profile, slot, graph, true);
                        }
                    }
                }
            }
        }
        catalog
            .historical
            .insert((plan.plan_ref, plan.revision_ref), plan);
    }
    Ok(())
}

async fn operating_profile(
    conn: &mut PgConnection,
    viewer: &Viewer,
    profile: Uuid,
) -> Result<bool, ReadError> {
    match read::profile(
        conn,
        viewer.member,
        viewer.members.as_deref(),
        &viewer.domains,
        profile,
    )
    .await
    {
        Ok(scope) => Ok(scope.enabled() && !scope.for_expression()),
        Err(ReadError::Database(error)) => Err(error.into()),
        _ => Ok(false),
    }
}

fn from_value<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, ReadError> {
    serde_json::from_value(value.clone())
        .map_err(|error| ReadError::Database(sqlx::Error::Protocol(error.to_string())))
}

async fn evidence_for(
    conn: &mut PgConnection,
    domains: &[Uuid],
    rows: &[Revision],
) -> sqlx::Result<BTreeMap<Uuid, Evidence>> {
    let refs: Vec<_> = rows
        .iter()
        .flat_map(|row| row.edges.iter().filter_map(|edge| edge.evidence_ref))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    read::load_evidence(conn, domains, &refs).await
}

fn id(value: &Value) -> Option<Uuid> {
    value.as_str()?.parse().ok()
}

fn label(slot: &str) -> Option<&'static str> {
    Some(match slot {
        "positioning" => "定位",
        "tension" => "读者卡点",
        "approach" => "切口",
        "quote" => "原话",
        "scene" => "情境",
        "visual" => "画面与图题方案",
        "title" => "标题",
        "step" => "正文步骤",
        "constraint" => "不可承诺项",
        "alternative" => "可替换项",
        _ => return None,
    })
}

fn proof(
    graph: &Graph<'_>,
    row: &Revision,
    key: &str,
    expression: bool,
    pinned: bool,
) -> BTreeSet<Contribution> {
    if pinned {
        graph.pinned_proof(row, key, expression)
    } else {
        graph.proof(row, key, expression)
    }
}

fn fragment(
    graph: &Graph<'_>,
    support: &BTreeSet<Contribution>,
    key: &str,
    slot: &str,
    text: &str,
) -> Option<Fragment> {
    if support.is_empty() || text.trim().is_empty() {
        return None;
    }
    Some(Fragment {
        fragment_key: key.into(),
        slot_key: slot.into(),
        label: label(slot)?,
        text: text.into(),
        evidence: support
            .iter()
            .filter_map(|entry| {
                let live = graph.evidence.get(&entry.evidence)?;
                Some(read::citation(entry.evidence, &entry.role, live))
            })
            .collect(),
        editorial_suggestion: false,
        cross_work_changes: vec![],
    })
}

fn task_plan(task: &Revision, profile: Uuid, graph: &Graph<'_>, pinned: bool) -> Plan {
    let core = proof(graph, task, core_key(task), false, pinned);
    let p = &task.payload;
    let mut fragments: Vec<_> = [
        ("reader", "positioning"),
        ("decision", "tension"),
        ("editorial_use", "approach"),
        ("scene", "scene"),
        ("next_action", "step"),
        ("answer_scope", "constraint"),
    ]
    .into_iter()
    .filter_map(|(key, slot)| fragment(graph, &core, key, slot, p[key].as_str()?))
    .collect();
    for (index, limit) in p["limits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .enumerate()
    {
        fragments.extend(fragment(
            graph,
            &core,
            &format!("limit-{index}"),
            "constraint",
            limit,
        ));
    }
    fragments.extend(task_quotes(task, graph, pinned, &core));
    let angle = (!core.is_empty())
        .then(|| {
            ["editorial_use", "next_action", "reason", "decision"]
                .into_iter()
                .find_map(|key| p[key].as_str().filter(|text| !text.trim().is_empty()))
        })
        .flatten()
        .unwrap_or("任务讲法")
        .to_owned();
    Plan {
        plan_ref: task.object_ref,
        revision_ref: task.reference,
        task_ref: task.object_ref,
        profile_ref: profile,
        angle,
        state: completeness(&fragments),
        fragments,
    }
}

fn asset_ref(key: &str) -> Option<Uuid> {
    key.strip_prefix("asset:")?.split_once(':')?.0.parse().ok()
}

fn task_quotes(
    task: &Revision,
    graph: &Graph<'_>,
    pinned: bool,
    core: &BTreeSet<Contribution>,
) -> Vec<Fragment> {
    let mut quotes: Vec<_> = payload_fragments(&task.payload)
        .filter(|part| part.claim_kind == "source_claim")
        .filter_map(|part| {
            let support = proof(graph, task, part.key, false, pinned);
            fragment(
                graph,
                &support,
                &format!("quote:{}", part.key),
                "quote",
                part.text,
            )
        })
        .collect();
    // Reviewed tasks can cite a comment directly in their core without shipping
    // a separate quote fragment. Offer the verified raw excerpt and no inference.
    if quotes.is_empty() {
        quotes.extend(
            core.iter()
                .filter(|item| item.role == "support")
                .filter_map(|item| {
                    let source = graph.evidence.get(&item.evidence)?;
                    source.source.comment.as_ref()?;
                    let text = source.source.text.as_ref()?["quote"].as_str()?;
                    let support = BTreeSet::from([item.clone()]);
                    fragment(
                        graph,
                        &support,
                        &format!("quote:{}", item.evidence),
                        "quote",
                        text,
                    )
                }),
        );
    }
    quotes
}

fn add_peer(plan: &mut Plan, peer: &Revision, profile: Uuid, graph: &Graph<'_>, pinned: bool) {
    if profile == plan.profile_ref || peer.payload["disposition"] == "hold" {
        return;
    }
    let core = proof(graph, peer, core_key(peer), false, pinned);
    let is_counter = peer.payload["stance"] == "counter"
        || peer.payload["counter"] == true
        || peer.edges.iter().any(|edge| edge.role == "counter");
    let scene = peer.payload["scene"]
        .as_str()
        .and_then(|text| fragment(graph, &core, "scene", "scene", text));
    let candidates = scene
        .into_iter()
        .chain(task_quotes(peer, graph, pinned, &core));
    let retained: Vec<_> = plan
        .fragments
        .iter()
        .filter(|part| {
            part.cross_work_changes
                .iter()
                .all(|change| change.profile_ref != profile)
        })
        .map(|part| part.fragment_key.clone())
        .collect();
    for mut candidate in candidates {
        let effect = if is_counter {
            candidate.slot_key = "alternative".into();
            candidate.label = "独立反例";
            for citation in &mut candidate.evidence {
                if citation["role"] == "support" {
                    citation["role"] = json!("counter");
                }
            }
            "在可替换项中单列这个反例，用来核对适用条件。"
        } else if candidate.slot_key == "scene" {
            "用另一个读者的情境替换这一处场景。"
        } else {
            "用另一位读者的原话替换这一处引用，分别交代两人的经历。"
        };
        candidate.fragment_key = format!("asset:{}:{}", peer.reference, candidate.fragment_key);
        if plan.fragments.iter().any(|part| {
            part.fragment_key == candidate.fragment_key
                || part.slot_key == candidate.slot_key && part.text == candidate.text
        }) {
            continue;
        }
        candidate.cross_work_changes.push(CrossWork {
            profile_ref: profile,
            changed: effect.into(),
            retained_fragment_keys: retained.clone(),
        });
        plan.fragments.push(candidate);
    }
}

fn add_asset(
    plan: &mut Plan,
    row: &Revision,
    profile: Uuid,
    source_slot: &str,
    graph: &Graph<'_>,
    pinned: bool,
) {
    let expression = source_slot == "expression";
    let foreign = profile != plan.profile_ref;
    if foreign && !expression {
        return;
    }
    for part in payload_fragments(&row.payload) {
        let support = proof(graph, row, part.key, expression, pinned);
        if foreign && support.iter().any(|item| item.role != "expression") {
            continue;
        }
        let supported = || {
            support
                .iter()
                .filter_map(|item| graph.evidence.get(&item.evidence))
        };
        let has_image = supported().any(|source| source.source.image.is_some());
        let has_title = supported().any(|source| source.details["kind"] == "title");
        let Some(slot) = asset_position(source_slot, part.key, has_image, has_title) else {
            continue;
        };
        if foreign
            && (!matches!(slot, "title" | "visual")
                || !pinned
                    && plan
                        .fragments
                        .iter()
                        .any(|part| part.slot_key == slot && part.cross_work_changes.is_empty()))
        {
            continue;
        }
        let key = format!("asset:{}:{}", row.reference, part.key);
        if plan.fragments.iter().any(|existing| {
            existing.fragment_key == key || existing.slot_key == slot && existing.text == part.text
        }) {
            continue;
        }
        let Some(mut fragment) = fragment(graph, &support, &key, slot, part.text) else {
            continue;
        };
        fragment.editorial_suggestion = part.claim_kind == "editorial_suggestion";
        if foreign {
            fragment.cross_work_changes.push(CrossWork {
                profile_ref: profile,
                changed: if slot == "title" {
                    "用另一篇的表达办法改写标题。"
                } else {
                    "用另一篇的表达办法安排画面与图题分工。"
                }
                .into(),
                retained_fragment_keys: plan
                    .fragments
                    .iter()
                    .filter(|part| {
                        part.cross_work_changes
                            .iter()
                            .all(|effect| effect.profile_ref != profile)
                    })
                    .map(|f| f.fragment_key.clone())
                    .collect(),
            });
        }
        plan.fragments.push(fragment);
    }
}

pub(super) fn asset_position(
    source_slot: &str,
    key: &str,
    has_image: bool,
    has_title: bool,
) -> Option<&'static str> {
    if source_slot == "expression" {
        return Some(match (has_image, has_title) {
            (true, _) => "visual",
            (false, true) => "title",
            (false, false) => "alternative",
        });
    }
    if key.starts_with("deep:content_design:cover_title:") {
        return (has_image && has_title).then_some("visual");
    }
    Some("step")
}

fn reviewed_plan(
    row: &Revision,
    task: Uuid,
    profile: Uuid,
    graph: &Graph<'_>,
    pinned: bool,
) -> Plan {
    let defined = &row.payload;
    let fragments: Vec<_> = payload_fragments(defined)
        .filter_map(|part| {
            let slot = defined["positions"][part.key].as_str().or_else(|| {
                if defined["title_fragment_key"] == part.key || defined["title"] == part.text {
                    Some("title")
                } else if defined["fragment_keys"]
                    .as_array()?
                    .iter()
                    .any(|key| key == part.key)
                {
                    Some("step")
                } else {
                    None
                }
            })?;
            let expression = matches!(slot, "title" | "visual" | "alternative");
            let support = proof(graph, row, part.key, expression, pinned);
            let mut fragment = fragment(graph, &support, part.key, slot, part.text)?;
            fragment.editorial_suggestion = part.claim_kind == "editorial_suggestion";
            if let Ok(records) = serde_json::from_value::<Vec<CrossWork>>(
                defined["cross_work_changes"][part.key].clone(),
            ) {
                fragment.cross_work_changes = records
                    .into_iter()
                    .filter(|cross| {
                        fragment
                            .evidence
                            .iter()
                            .any(|entry| entry["profile_ref"] == json!(cross.profile_ref))
                    })
                    .collect();
            }
            Some(fragment)
        })
        .collect();
    let retained: BTreeSet<_> = fragments
        .iter()
        .map(|part| part.fragment_key.clone())
        .collect();
    let mut fragments = fragments;
    for part in &mut fragments {
        for change in &mut part.cross_work_changes {
            change
                .retained_fragment_keys
                .retain(|key| retained.contains(key));
        }
    }
    let declared = payload_fragments(defined).count();
    let incomplete_dependencies = unverified_relations(defined)
        || payload_fragments(defined)
            .any(|part| !row.edges.iter().any(|edge| edge.fragment_key == part.key));
    let state = if fragments.is_empty() || incomplete_dependencies {
        "pending_verification"
    } else if fragments.len() < declared || row.state == "partial" {
        "partial"
    } else {
        completeness(&fragments)
    };
    let angle = fragments
        .iter()
        .find(|f| f.slot_key == "approach")
        .map_or("写案", |f| f.text.as_str())
        .to_owned();
    Plan {
        plan_ref: row.object_ref,
        revision_ref: row.reference,
        task_ref: task,
        profile_ref: profile,
        angle,
        state,
        fragments,
    }
}

fn completeness(fragments: &[Fragment]) -> &'static str {
    if fragments.is_empty() {
        return "pending_verification";
    }
    if [
        "positioning",
        "tension",
        "approach",
        "quote",
        "scene",
        "visual",
        "title",
        "step",
        "constraint",
        "alternative",
    ]
    .into_iter()
    .all(|slot| fragments.iter().any(|f| f.slot_key == slot))
    {
        "ready"
    } else {
        "partial"
    }
}

pub(super) fn changes(pins: &[Pin], catalog: &Catalog) -> Vec<Value> {
    let mut unchanged = Vec::new();
    let mut changed: Vec<_> = pins
        .iter()
        .filter_map(|pin| {
            let previous = catalog.selected(pin);
            let current_plan = catalog
                .options
                .iter()
                .find(|plan| plan.plan_ref == pin.plan_ref);
            let now = current_plan.and_then(|plan| {
                plan.fragment(pin).or_else(|| {
                    // A replacement must be offered as a choice, not treated as the
                    // same step merely because its content position is identical.
                    pin.fragment_key
                        .starts_with("asset:")
                        .then(|| {
                            plan.fragments
                                .iter()
                                .find(|fragment| fragment.slot_key == pin.slot_key)
                        })
                        .flatten()
                })
            });
            let kept =
                previous.is_some_and(|before| now.is_some_and(|after| before.text == after.text));
            let task = current_plan.map(|plan| plan.task_ref).or_else(|| {
                catalog
                    .historical
                    .get(&(pin.plan_ref, pin.revision_ref))
                    .map(|plan| plan.task_ref)
            });
            if kept {
                unchanged.push(json!({
                    "task_ref":task,"fragment_key":pin.fragment_key,"slot_key":pin.slot_key,
                    "before":previous.map(|part| &part.text),"after":now.map(|part| &part.text),
                    "reason":"仍有可核对的依据","kept":true,"gap":null,"allowed_actions":["keep"],
                }));
                return None;
            }
            let (reason, gap): (&str, Option<&str>) = if previous.is_none() {
                ("原先依据已不可用或有待核对", Some("需要可核对的依据"))
            } else if now.is_some() {
                ("共享写案更新，仍可保留当前选择", None)
            } else {
                ("共享写案已移除该位置，原选择仍有可核依据", None)
            };
            let mut actions = Vec::new();
            if previous.is_some() {
                actions.push("keep");
            }
            if now.is_some() {
                actions.push("adopt");
            }
            actions.push("replace");
            if gap.is_some() && !catalog.gaps.is_empty() {
                actions.push("request_research");
            }
            Some(json!({
                "task_ref":task,"fragment_key":pin.fragment_key,"slot_key":pin.slot_key,
                "before":previous.map(|part| &part.text),"after":now.map(|part| &part.text),
                "reason":reason,"kept":kept,"gap":gap,"allowed_actions":actions,
            }))
        })
        .collect();
    if !changed.is_empty() {
        changed.extend(unchanged);
    }
    changed
}

pub(in crate::insights::research) fn validate_plan(
    command: &RevisionCommand,
    keys: &BTreeSet<&str>,
    edges: &[Dependency],
) -> bool {
    let payload = &command.payload;
    let Some(positions) = payload["positions"].as_object() else {
        return false;
    };
    if command.kind != "proposal"
        || positions.len() != keys.len()
        || !positions.iter().all(|(key, position)| {
            keys.contains(key.as_str()) && position.as_str().and_then(label).is_some()
        })
        || !edges.iter().all(|edge| {
            if edge.role != "expression" && edge.use_kind != "expression" {
                return true;
            }
            edge.role == "expression"
                && edge.use_kind == "expression"
                && matches!(
                    positions.get(&edge.fragment_key).and_then(Value::as_str),
                    Some("title" | "visual" | "alternative")
                )
        })
    {
        return false;
    }
    if let Some(changes) = payload.get("cross_work_changes") {
        let Some(by_fragment) = changes.as_object() else {
            return false;
        };
        if !by_fragment.iter().all(|(key, records)| {
            keys.contains(key.as_str())
                && serde_json::from_value::<Vec<CrossWork>>(records.clone()).is_ok_and(|changes| {
                    let mut seen = BTreeSet::new();
                    !changes.is_empty()
                        && changes.into_iter().all(|change| {
                            seen.insert(change.profile_ref)
                                && !change.changed.trim().is_empty()
                                && change
                                    .retained_fragment_keys
                                    .iter()
                                    .all(|key| keys.contains(key.as_str()))
                        })
                })
        }) {
            return false;
        }
    }
    true
}

pub(in crate::insights::research) async fn verify_cross_work(
    conn: &mut PgConnection,
    command: &RevisionCommand,
    edges: &[Dependency],
) -> sqlx::Result<bool> {
    let work: Uuid = sqlx::query_scalar(
        "SELECT subject_ref FROM insights_note_semantic_profile WHERE profile_ref=$1",
    )
    .bind(command.profile_ref)
    .fetch_one(&mut *conn)
    .await?;
    let mut inputs = BTreeMap::<&str, BTreeMap<&str, BTreeSet<Uuid>>>::new();
    for edge in edges {
        let domains: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "WITH RECURSIVE upstream(revision_ref) AS (
                 SELECT $2::uuid WHERE $2 IS NOT NULL
                 UNION SELECT d.upstream_revision_ref FROM upstream u JOIN insights_research_dependency d USING(revision_ref)
                 WHERE d.upstream_revision_ref IS NOT NULL
             ), refs(evidence_ref) AS (
                 SELECT $1::uuid WHERE $1 IS NOT NULL
                 UNION SELECT d.evidence_ref FROM upstream u JOIN insights_research_dependency d USING(revision_ref)
                 WHERE d.evidence_ref IS NOT NULL
             )
             SELECT DISTINCT source.content_public_ref,p.profile_ref FROM refs
             JOIN insights_research_source_version source USING(evidence_ref)
             LEFT JOIN insights_note_semantic_profile p ON p.subject_ref=source.content_public_ref
                 AND p.domain_ref=source.source_domain_ref AND p.visible AND p.source_kind='external_material'",
        ).bind(edge.evidence_ref).bind(edge.upstream_revision_ref).fetch_all(&mut *conn).await?;
        let group = inputs
            .entry(&edge.fragment_key)
            .or_default()
            .entry(&edge.group_key)
            .or_default();
        for (source, profile) in domains {
            if source != work {
                let Some(profile) = profile else {
                    return Ok(false);
                };
                group.insert(profile);
            }
        }
    }
    for (fragment, groups) in &inputs {
        let cross: BTreeSet<_> = groups.values().flatten().copied().collect();
        let records: Vec<CrossWork> = command.payload["cross_work_changes"][fragment]
            .as_array()
            .map(|records| serde_json::from_value(json!(records)).unwrap_or_default())
            .unwrap_or_default();
        if records
            .iter()
            .map(|record| record.profile_ref)
            .collect::<BTreeSet<_>>()
            != cross
        {
            return Ok(false);
        }
        for record in records {
            let retained: BTreeSet<_> = inputs
                .iter()
                .filter(|(_, groups)| {
                    groups
                        .values()
                        .any(|sources| !sources.contains(&record.profile_ref))
                })
                .map(|(key, _)| *key)
                .collect();
            if record
                .retained_fragment_keys
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<_>>()
                != retained
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn unverified_relations(payload: &Value) -> bool {
    payload["gap_codes"]
        .as_array()
        .is_some_and(|codes| codes.iter().any(|code| code == "dependency_unverified"))
}

pub(in crate::insights::research) fn preserve_unverified_relations(
    current: &mut Value,
    previous: &Value,
    verified: &BTreeSet<&str>,
) {
    if unverified_relations(previous)
        || payload_fragments(previous).any(|part| !verified.contains(part.key))
    {
        current["gap_codes"] = json!(["source_withdrawn", "dependency_unverified"]);
    }
}

pub(in crate::insights::research) fn retain_plan_shape(
    current: &mut Value,
    previous: &Value,
    keys: &BTreeSet<&str>,
) {
    if let Some(positions) = previous["positions"].as_object() {
        current["positions"] = json!(
            positions
                .iter()
                .filter(|(key, _)| keys.contains(key.as_str()))
                .collect::<BTreeMap<_, _>>()
        );
    }
    if let Some(changes) = previous["cross_work_changes"].as_object() {
        current["cross_work_changes"] = json!(
            changes
                .iter()
                .filter(|(key, _)| keys.contains(key.as_str()))
                .collect::<BTreeMap<_, _>>()
        );
    }
}
