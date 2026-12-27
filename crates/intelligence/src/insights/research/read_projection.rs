use super::read_graph::{Contribution, Graph, Revision, core_key, payload_fragments};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const SLOTS: [&str; 4] = ["conclusion", "construction", "readers", "expression"];

#[derive(Default)]
pub(super) struct Projection {
    pub blocks: Vec<Value>,
    pub original_task: Option<Value>,
    pub independent_tasks: Option<Vec<Value>>,
    pub task_coverage: &'static str,
    pub coverage: Option<Value>,
    pub changes: Option<Vec<Value>>,
    pub updated_at: Option<String>,
    pub contributions: BTreeMap<Uuid, Vec<Value>>,
}

pub(super) fn project(rows: &[Revision], graph: &Graph<'_>, expression_only: bool) -> Projection {
    let mut view = Projection {
        task_coverage: "unknown",
        ..Projection::default()
    };
    for slot in SLOTS {
        let row = rows
            .iter()
            .find(|r| r.slot.as_deref() == Some(slot) && r.kind == "block");
        let allowed = !expression_only || slot == "expression";
        let mut block = match row.filter(|_| allowed) {
            Some(row) => block(row, graph, slot, &mut view),
            None => empty_block(slot),
        };
        if slot == "conclusion" && allowed {
            add_judgments(graph, &mut view, &mut block);
        }
        view.blocks.push(block);
    }
    if !expression_only {
        for row in rows
            .iter()
            .filter(|r| r.slot.as_deref() == Some("task") && r.kind == "task")
        {
            if let Some(task) = task(row, graph, &mut view) {
                if task["origin"] == "original" {
                    if view.original_task.as_ref().is_none_or(|current| {
                        current["disposition"] == "hold" && task["disposition"] != "hold"
                    }) {
                        view.original_task = Some(task);
                    }
                } else {
                    view.independent_tasks
                        .get_or_insert_with(Vec::new)
                        .push(task);
                }
                if view.task_coverage != "complete" {
                    view.task_coverage = "partial";
                }
            } else if view.task_coverage == "complete" {
                view.task_coverage = "partial";
            }
        }
        if view.task_coverage != "complete"
            && view.independent_tasks.as_ref().is_some_and(Vec::is_empty)
        {
            view.independent_tasks = None;
        }
    }
    view
}

fn empty_block(slot: &str) -> Value {
    json!({
        "slot":slot,"state":"not_run","revision_ref":null,"reason_code":null,
        "updated_at":null,"fragments":[],"gap_codes":[]
    })
}

fn block(row: &Revision, graph: &Graph<'_>, slot: &str, view: &mut Projection) -> Value {
    let public_status = match row.state.as_str() {
        "waiting" | "ready" | "partial" | "no_signal" | "failed" | "stale" | "unavailable" => {
            row.state.as_str()
        }
        _ => "not_run",
    };
    if public_status == "not_run" {
        return empty_block(slot);
    }
    let fragments = fragments(row, graph, slot == "expression", view);
    let declared = payload_fragments(&row.payload).count();
    let proof_lost =
        fragments.len() < declared || (fragments.is_empty() && public_status == "ready");
    let all_edges_allowed = graph.all_sources_visible(row, slot == "expression");
    let state = match (proof_lost, fragments.is_empty()) {
        (true, true) => "stale",
        (true, false) => "partial",
        _ => public_status,
    };
    if !proof_lost && all_edges_allowed && slot == "readers" {
        view.coverage = coverage(&row.payload["coverage"]);
        if row.payload["task_coverage"] == "complete" && view.coverage.is_some() {
            view.task_coverage = "complete";
            view.independent_tasks = Some(Vec::new());
        }
    }
    // Revision identifiers and stored gap metadata from a partially hidden
    // revision could reveal material the reader can no longer access.
    let mut gap_codes = if proof_lost {
        Vec::new()
    } else {
        public_codes(&row.payload["gap_codes"])
    };
    let reason = if proof_lost {
        gap_codes.push("source_unavailable");
        Some("dependency_unverified")
    } else {
        row.reason.as_deref().and_then(public_code)
    };
    let show_revision = !proof_lost || !fragments.is_empty();
    if show_revision {
        update(view, row);
        change(view, row, &fragments);
    }
    json!({
        "slot":slot,"state":state,"revision_ref":show_revision.then_some(row.reference),
        "reason_code":reason,"updated_at":show_revision.then_some(&row.recorded_at),
        "fragments":fragments,"gap_codes":gap_codes,
    })
}

fn add_judgments(graph: &Graph<'_>, view: &mut Projection, block: &mut Value) {
    let displayed: Vec<_> = graph
        .revisions
        .values()
        .filter(|r| {
            r.slot.as_deref() == Some("judgment")
                && r.kind == "judgment"
                && r.payload["review_state"] == "confirmed"
        })
        .map(|row| (row, fragments(row, graph, false, view)))
        .filter(|(_, projected)| !projected.is_empty())
        .collect();
    for (row, projected) in displayed {
        if block["state"] == "not_run" {
            block["state"] = json!("ready");
            block["revision_ref"] = json!(row.reference);
            block["updated_at"] = json!(row.recorded_at);
        } else if block["state"] != "ready" {
            block["state"] = json!("partial");
        }
        if let Some(current) = block["fragments"].as_array_mut() {
            current.extend(projected.iter().cloned());
        }
        update(view, row);
        change(view, row, &projected);
    }
}

fn fragments(
    row: &Revision,
    graph: &Graph<'_>,
    expression: bool,
    view: &mut Projection,
) -> Vec<Value> {
    payload_fragments(&row.payload)
        .filter_map(|fragment| {
            let proof = graph.proof(row, fragment.key, expression);
            if proof.is_empty() {
                return None;
            }
            add_contributions(view, fragment.key, &proof);
            Some(fragment.project(&proof))
        })
        .collect()
}

fn task(row: &Revision, graph: &Graph<'_>, view: &mut Projection) -> Option<Value> {
    let core = core_key(row);
    let proof = graph.proof(row, core, false);
    if proof.is_empty() {
        return None;
    }
    let data = &row.payload;
    let origin = data["origin"]
        .as_str()
        .filter(|o| matches!(*o, "original" | "independent"))?;
    let disposition = data["disposition"]
        .as_str()
        .filter(|d| matches!(*d, "attach" | "add_angle" | "propose" | "hold"))?;
    let decision = data["decision"].as_str()?;
    let answer_scope = data["answer_scope"].as_str()?;
    let reason = data["reason"].as_str().unwrap_or("已有可核对的依据。");
    let next_check = data["next_check"].as_str();
    if disposition == "hold" && next_check.is_none() {
        return None;
    }
    add_contributions(view, core, &proof);
    let fragments = fragments(row, graph, false, view);
    let mut evidence_refs: BTreeSet<_> = Contribution::evidence_refs(&proof).into_iter().collect();
    evidence_refs.extend(
        fragments
            .iter()
            .filter_map(|f| f["evidence_refs"].as_array())
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|id| Uuid::parse_str(id).ok()),
    );
    let proposal = (disposition != "hold")
        .then(|| proposal(row, graph, view, &mut evidence_refs))
        .flatten();
    update(view, row);
    change(view, row, &fragments);
    Some(json!({
        "task_ref":row.object_ref,"revision_ref":row.reference,"origin":origin,
        "decision":decision,"answer_scope":answer_scope,"disposition":disposition,"reason":reason,
        "next_check":next_check,"evidence_refs":evidence_refs,"proposal":proposal,
    }))
}

fn proposal(
    task: &Revision,
    graph: &Graph<'_>,
    view: &mut Projection,
    evidence_refs: &mut BTreeSet<Uuid>,
) -> Option<Value> {
    let mut candidates: Vec<_> = graph
        .revisions
        .values()
        .filter(|row| {
            row.kind == "proposal"
                && row.domain == task.domain
                && row.payload["task_ref"] == json!(task.object_ref)
        })
        .collect();
    candidates.sort_unstable_by_key(|row| (std::cmp::Reverse(&row.recorded_at), row.reference));
    candidates.into_iter().find_map(|row| {
        let defined = &row.payload;
        let fields: BTreeMap<_, _> = payload_fragments(defined)
            .map(|fragment| (fragment.key, fragment))
            .collect();
        let title_key = defined["title_fragment_key"]
            .as_str()
            .filter(|key| fields.contains_key(key))
            .or_else(|| {
                fields
                    .values()
                    .find(|f| defined["title"] == f.text)
                    .map(|f| f.key)
            });
        let mut proof_for = |key: &str| {
            let part = fields.get(key)?;
            let proof = graph.proof(row, key, false);
            (!proof.is_empty()).then_some((part, proof))
        };
        let title = title_key.and_then(&mut proof_for);
        let points: Vec<_> = defined["fragment_keys"]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .filter(|key| Some(*key) != title_key)
            .filter_map(&mut proof_for)
            .collect();
        if title.is_none() && points.is_empty() {
            return None;
        }
        for (fragment, proof) in points.iter().chain(title.iter()) {
            add_contributions(view, fragment.key, proof);
            evidence_refs.extend(Contribution::evidence_refs(proof));
        }
        update(view, row);
        Some(json!({
            "title":title.as_ref().map(|(f,_)| f.text),
            "points":points.iter().map(|(f,_)|f.text).collect::<Vec<_>>(),
            "fragment_keys":points.iter().chain(title.iter()).map(|(f,_)|f.key).collect::<Vec<_>>(),
        }))
    })
}

fn add_contributions(view: &mut Projection, fragment: &str, proof: &BTreeSet<Contribution>) {
    for item in proof {
        let uses = view.contributions.entry(item.evidence).or_default();
        let entry = json!({"fragment_key":fragment,"role":item.role,"use_label":item.label});
        if !uses.contains(&entry) {
            uses.push(entry);
        }
    }
}

fn update(view: &mut Projection, row: &Revision) {
    if view
        .updated_at
        .as_ref()
        .is_none_or(|latest| latest < &row.recorded_at)
    {
        view.updated_at = Some(row.recorded_at.clone());
    }
}

fn change(view: &mut Projection, row: &Revision, fragments: &[Value]) {
    let Some((_, data)) = row.previous.zip(row.previous_payload.as_ref()) else {
        return;
    };
    let changes = view.changes.get_or_insert_with(Vec::new);
    let previous_fragments: BTreeMap<_, _> =
        payload_fragments(data).map(|f| (f.key, f.text)).collect();
    let mut affected = Vec::new();
    let mut after = Vec::new();
    let mut kept = Vec::new();
    for fragment in fragments {
        let Some((key, text)) = fragment["fragment_key"]
            .as_str()
            .zip(fragment["text"].as_str())
        else {
            continue;
        };
        if previous_fragments.get(key) == Some(&text) {
            kept.push(text);
        } else {
            affected.push(key);
            after.push(text);
        }
    }
    let task_change = row.kind == "task"
        && [
            "decision",
            "answer_scope",
            "disposition",
            "reason",
            "next_check",
        ]
        .iter()
        .any(|key| data[key] != row.payload[key]);
    let proof_change = fragments
        .iter()
        .filter_map(|f| f["evidence_refs"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|id| Uuid::parse_str(id).ok())
        .any(|id| !row.previous_evidence.contains(&id));
    let source_withdrawn = row.reason.as_deref() == Some("source_withdrawn");
    if affected.is_empty() && !task_change && !proof_change && !source_withdrawn {
        return;
    }
    let why = if task_change {
        let core = core_key(row);
        if !affected.contains(&core) {
            affected.push(core);
        }
        if let Some(decision) = row.payload["decision"].as_str() {
            after.insert(0, decision);
        }
        row.payload["reason"]
            .as_str()
            .unwrap_or("已更新任务的研究范围。")
    } else if source_withdrawn {
        "有依据已撤回，已重新核对其余材料。"
    } else if proof_change && after.is_empty() {
        "已更新可核对的依据，当前表述仍有来源支持。"
    } else {
        "已更新可由当前材料核对的表述。"
    };
    changes.push(json!({
        "change_ref":row.reference,
        "task_ref":(row.kind=="task").then_some(row.object_ref),"affected_fragment_keys":affected,
        "kind":if source_withdrawn { "withdraw" } else { "amend" },
        "before":null,"after":(!after.is_empty()).then(|| after.join("；")),"why":why,
        "kept":kept,"gaps":public_codes(&row.payload["gap_codes"]),"allowed_actions":["refresh"],
    }));
}

fn coverage(value: &Value) -> Option<Value> {
    let scope = value["scope"]
        .as_str()
        .filter(|v| matches!(*v, "work" | "sample" | "reviewed_sample"))?;
    let count = |key: &str| {
        value[key]
            .as_str()
            .filter(|text| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
    };
    let as_of = value["as_of"].as_str().filter(|s| {
        s.len() <= 40
            && s.bytes()
                .all(|b| b.is_ascii_digit() || b"TtzZ:+.- ".contains(&b))
    });
    Some(json!({
        "platform_total":count("platform_total"),"collected":count("collected"),"admitted":count("admitted"),
        "reviewed":count("reviewed"),"effective":count("effective"),"distinct_readers":count("distinct_readers"),
        "as_of":as_of,"scope":scope,"gap_codes":public_codes(&value["gap_codes"]),
    }))
}

fn public_codes(value: &Value) -> Vec<&'static str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(public_code)
        .collect()
}

fn public_code(code: &str) -> Option<&'static str> {
    Some(match code {
        "missing_image" => "missing_image",
        "missing_context" => "missing_context",
        "missing_material" => "missing_material",
        "source_unavailable" => "source_unavailable",
        "dependency_unverified" => "dependency_unverified",
        "source_withdrawn" => "source_withdrawn",
        "relation_unverified" => "relation_unverified",
        "insufficient_evidence" => "insufficient_evidence",
        "unknown_coverage" => "unknown_coverage",
        _ => return None,
    })
}
