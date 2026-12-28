mod automation;
pub use automation::read as read_automation;
#[cfg(test)]
mod core_revision;
#[cfg(test)]
pub(crate) use core_revision::{ReviewedCore, publish_reviewed_core};
mod coverage;
#[cfg(test)]
use coverage::scope_coverage;
pub(crate) use coverage::{count_coverage, coverage_from_dossiers};
mod deep;
mod deep_manifest;
mod deep_v2;
#[cfg(test)]
pub(crate) use deep_manifest::build as build_test_deep_manifest;
#[cfg(test)]
pub(crate) use deep_v2::fixture::accept as accept_test_deep;
mod history;
#[cfg(test)]
mod request_prompt;
mod scope_batch;
pub(crate) use scope_batch::{ScopeCards, prefetch_cards};
pub(crate) mod shared_supply;
mod source;
pub(crate) use history::CoreHistory;
pub(crate) type CoreDossiers =
    std::collections::BTreeMap<Uuid, linggan_evidence::research_dossier::ResearchDossier>;
use super::store::FoundationError;
use crate::content_understanding::METHOD;
#[cfg(test)]
use crate::content_understanding as contract;
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
pub(crate) use source::Packet;
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

#[cfg(test)]
async fn configuration(tx: &mut Transaction<'_, Postgres>) -> Result<(Uuid, i64), FoundationError> {
    Ok(sqlx::query_as("SELECT current_config_ref,revision FROM linggan_ai_task_setting WHERE task_key='content_understanding'").fetch_one(&mut **tx).await?)
}
#[cfg(test)]
pub(crate) fn payload(p: &Packet, output_tokens: usize) -> Value {
    let mut payload = json!({
        "draftProtocol": contract::model_draft::PROTOCOL,
        "material": contract::model_draft::material(&p.snapshot),
        "imageInventory": p.inventory,
        "resultSchema": contract::response_schema()
    });
    if let Some(max_chars) =
        contract::image_reading_max_chars(p.snapshot.images.len(), output_tokens)
    {
        payload["imageReadingBudget"] = json!({
            "maxCharsPerImage": max_chars,
            "instruction": format!(
                "{} 每张图的 imageReadings.text 最多 {} 字；无法完整记录整图时用 deferred，且 text 为空，不得截断冒充完整。",
                contract::IMAGE_READING_ORDER, max_chars
            )
        });
    }
    payload
}

/// Send shared rules before any work-specific data so the provider can reuse the prefix.
#[cfg(test)]
pub(crate) fn render_prompt(payload: &Value) -> Result<String, serde_json::Error> {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct OrderedPrompt<'a> {
        draft_protocol: &'a Value,
        instruction: &'a Value,
        result_schema: &'a Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        image_reading_budget: Option<&'a Value>,
        image_inventory: &'a Value,
        material: &'a Value,
    }
    serde_json::to_string(&OrderedPrompt {
        draft_protocol: &payload["draftProtocol"],
        instruction: &payload["instruction"],
        result_schema: &payload["resultSchema"],
        image_reading_budget: payload.get("imageReadingBudget"),
        image_inventory: &payload["imageInventory"],
        material: &payload["material"],
    })
}

#[cfg(test)]
#[test]
fn l1_prompt_keeps_the_shared_prefix_when_material_and_image_budget_change() {
    let first = json!({
        "draftProtocol": "synthetic",
        "instruction": "Use the schema and cite the material.",
        "resultSchema": contract::response_schema(),
        "imageReadingBudget": {"maxCharsPerImage": 1000},
        "imageInventory": ["first image"],
        "material": {"texts": ["first work"]}
    });
    let mut second = first.clone();
    second["imageReadingBudget"] = json!({"maxCharsPerImage": 600});
    second["imageInventory"] = json!(["a different image"]);
    second["material"] = json!({"texts": ["a different work"]});
    let first_wire = render_prompt(&first).unwrap();
    let second_wire = render_prompt(&second).unwrap();
    let (prefix, _) = first_wire.split_once(r#","imageReadingBudget":"#).unwrap();
    assert!(prefix.contains(r#""instruction":"#));
    assert!(prefix.contains(r#""resultSchema":"#));
    assert!(!prefix.contains(r#""imageInventory":"#));
    assert!(!prefix.contains(r#""material":"#));
    assert!(second_wire.starts_with(prefix));
    assert_eq!(serde_json::from_str::<Value>(&first_wire).unwrap(), first);
    assert_eq!(serde_json::from_str::<Value>(&second_wire).unwrap(), second);
}

// A reconciliation supplements the immutable failure. It only applies to
// the exact invocation, domain and frozen snapshot recorded in the receipt.
const DISPATCH_RECONCILIATION_JOIN: &str = "
    LEFT JOIN linggan_ai_command reconciliation
      ON c.failure_code='ai_dispatch_unknown'
     AND reconciliation.command_ref=md5('l1-dispatch-reconciliation:'||r.request_ref::text||':'||c.invocation_ref::text)::uuid
     AND reconciliation.operation='content_understanding_dispatch_reconciliation'
     AND reconciliation.payload=jsonb_build_object('domainRef',r.domain_ref,'workRef',r.work_ref,
       'requestRef',r.request_ref,'invocationRef',c.invocation_ref,
       'materialSnapshotIdentity',r.material_snapshot_identity,'methodVersion',r.method_version)
     AND reconciliation.receipt->>'disposition'='not_dispatched'
";

pub(crate) async fn prior_dispatch_unresolved_in(
    tx: &mut Transaction<'_, Postgres>,
    p: &Packet,
) -> Result<bool, FoundationError> {
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM linggan_content_understanding_request r
        JOIN linggan_ai_research_item_outcome c USING(item_ref)
        {DISPATCH_RECONCILIATION_JOIN}
          AND NOT EXISTS (SELECT 1 FROM linggan_ai_late_usage_receipt usage
                          WHERE usage.invocation_ref=c.invocation_ref)
        WHERE r.work_ref=$1 AND r.material_snapshot_identity=$2 AND r.method_version=$3
          AND c.failure_code='ai_dispatch_unknown' AND reconciliation.command_ref IS NULL)"
    );
    let unresolved = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(p.snapshot.work_ref)
        .bind(&p.snapshot.material_snapshot_identity)
        .bind(METHOD)
        .fetch_one(&mut **tx)
        .await?;
    Ok(unresolved)
}
pub async fn latest(
    db: &Database,
    domain: Uuid,
    work: Uuid,
    as_of: Option<&str>,
) -> Result<Value, FoundationError> {
    read_request(db, domain, work, as_of, None).await
}

/// Read one specific receipt without substituting an earlier saved result.
pub async fn read_request(
    db: &Database,
    domain: Uuid,
    work: Uuid,
    as_of: Option<&str>,
    requested: Option<Uuid>,
) -> Result<Value, FoundationError> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let cutoff = linggan_evidence::research_dossier::cutoff_in(&mut tx, as_of).await?;
    let p = source::load(&mut tx, domain, work, &cutoff).await?;
    let latest_sql = format!("SELECT r.request_ref,r.batch_ref,r.item_ref,r.input_manifest,r.material_snapshot_identity,
        r.created_at::text || r.request_ref::text AS request_order, (r.knowledge_cutoff <= $5::timestamptz) AS input_before_cutoff,
        CASE WHEN result.offline_recovery THEN 'succeeded' ELSE COALESCE(late.local_state,c.state) END AS state,
        CASE WHEN result.offline_recovery THEN NULL
             WHEN late.local_state IS NOT NULL THEN late.local_failure_code
             WHEN reconciliation.created_at<=$5::timestamptz THEN 'ai_adapter_rejected_before_dispatch'
             ELSE c.failure_code END AS failure_code,
        COALESCE(review.result,result.result) AS result, review.revision_ref,
        COALESCE(result.offline_recovery,false) AS offline_recovery,
        deeps.list AS deep_analyses
        FROM linggan_content_understanding_request r JOIN linggan_ai_batch_item_control c USING(item_ref)
        LEFT JOIN linggan_ai_returned_response late ON late.invocation_ref=c.invocation_ref AND late.reconciled_at<=$5::timestamptz
        {DISPATCH_RECONCILIATION_JOIN}
          AND NOT EXISTS (SELECT 1 FROM linggan_ai_late_usage_receipt usage
                          WHERE usage.invocation_ref=c.invocation_ref AND usage.received_at<=$5::timestamptz)
        LEFT JOIN linggan_content_understanding_saved_core result ON result.request_ref=r.request_ref
          AND (NOT result.offline_recovery OR result.created_at<=$5::timestamptz)
        LEFT JOIN LATERAL (
          SELECT revision_ref,result FROM linggan_content_understanding_core_revision
          WHERE base_request_ref=result.request_ref AND created_at<=$5::timestamptz
          ORDER BY created_at DESC,revision_ref DESC LIMIT 1
        ) review ON true
        LEFT JOIN LATERAL (
          SELECT jsonb_agg(jsonb_build_object(
            'analysisRef',d.analysis_ref,'coreRef',d.core_ref,'domainRef',d.domain_ref,
            'researchMode',q.research_mode,'baseMode',q.base_mode,'question',d.question,
            'subQuestions',q.sub_questions,'subQuestionStatus',d.sub_question_status,
            'methodVersion',d.method_version,'skillVersion',ic.executed_skill_version_ref,
            'findings',d.findings,'coreBasis',q.core_basis,'inputManifest',q.input_manifest,
            'createdAt',to_char(d.created_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'))
            ORDER BY d.created_at DESC,d.revision DESC) AS list
          FROM linggan_content_understanding_deep d
          LEFT JOIN linggan_content_understanding_deep_request q ON q.request_ref=d.analysis_ref
          LEFT JOIN linggan_ai_batch_item_control ic ON ic.item_ref=q.item_ref
          WHERE d.core_ref=result.request_ref AND d.domain_ref=$4 AND d.created_at<=$5::timestamptz
        ) deeps ON true
        WHERE r.work_ref=$1 AND r.method_version=$3 AND ($6::uuid IS NULL OR r.request_ref=$6)
        ORDER BY (result.result IS NOT NULL) DESC,(r.material_snapshot_identity=$2) DESC,r.created_at DESC,r.request_ref DESC");
    let row = sqlx::query(sqlx::AssertSqlSafe(latest_sql))
        .bind(work)
        .bind(&p.snapshot.material_snapshot_identity)
        .bind(METHOD)
        .bind(domain)
        .bind(&cutoff)
        .bind(requested)
        .fetch_all(&mut *tx)
        .await?;
    // Track a request whose frozen inputs remain usable even if extra material arrived.
    let current_inputs: Vec<bool> = row
        .iter()
        .map(|r| {
            r.get::<String, _>("material_snapshot_identity")
                == p.snapshot.material_snapshot_identity
                || (r.get::<bool, _>("input_before_cutoff")
                    && serde_json::from_value::<source::Packet>(r.get("input_manifest"))
                        .is_ok_and(|saved| source::saved_sources_available(&saved, &p)))
        })
        .collect();
    let current_request = row.iter().zip(&current_inputs).filter(|(_, usable)| **usable)
        .map(|(r, _)| r).max_by_key(|r| r.get::<String, _>("request_order"))
        .filter(|r| r.get::<Option<Value>, _>("result").is_none())
        .map(|r| json!({"state": r.get::<String, _>("state"), "failureCode": r.get::<Option<String>, _>("failure_code")}));
    let mut selected = None;
    for (r, usable) in row.into_iter().zip(current_inputs) {
        if usable
            || (r.get::<Option<Value>, _>("result").is_some()
                && match serde_json::from_value::<source::Packet>(r.get("input_manifest")) {
                    Ok(saved) => {
                        source::saved_result_available(&mut tx, work, &cutoff, &saved, &p, None)
                            .await?
                    }
                    Err(_) => false,
                })
        {
            selected = Some(r);
            break;
        }
    }
    let row = selected;
    let result = match row {
        Some(r) => {
            let result = r.get::<Option<Value>, _>("result");
            let mut analysis = json!({
                "requestRef":r.get::<Uuid,_>("request_ref"),"batchRef":r.get::<Uuid,_>("batch_ref"),
                "itemRef":r.get::<Uuid,_>("item_ref"),"state":r.get::<String,_>("state"),
                "failureCode":r.get::<Option<String>,_>("failure_code"),"result":result
            });
            analysis["sourceChanged"] = json!(
                r.get::<String, _>("material_snapshot_identity")
                    != p.snapshot.material_snapshot_identity
            );
            if r.get::<bool, _>("offline_recovery") {
                analysis["recoveredFromSavedReply"] = json!(true);
            }
            if let Some(revision_ref) = r.get::<Option<Uuid>, _>("revision_ref") {
                analysis["coreRevisionRef"] = json!(revision_ref);
            }
            // v2 records are all returned; historical v1/manual records project
            // as one entry (the newest) with null mode and no manifest.
            let deeps = r
                .get::<Option<Value>, _>("deep_analyses")
                .unwrap_or_else(|| json!([]));
            let mut analyses = Vec::new();
            let mut historical = false;
            for entry in deeps.as_array().into_iter().flatten() {
                let v2 = entry["methodVersion"]
                    .as_str()
                    .is_some_and(|version| version == "content-understanding.l2.model.v2");
                if !v2 {
                    if historical {
                        continue;
                    }
                    historical = true;
                }
                let mut refs = BTreeSet::new();
                for finding in entry["findings"].as_array().into_iter().flatten() {
                    for support in finding["support"].as_array().into_iter().flatten() {
                        if let Some(reference) = support["materialRef"].as_str() {
                            refs.insert(reference.to_string());
                        }
                    }
                }
                let materials: Vec<Value> = entry["inputManifest"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|material| material["id"].as_str().is_some_and(|id| refs.contains(id)))
                    .cloned()
                    .collect();
                analyses.push(json!({
                    "analysisRef":entry["analysisRef"],"coreRef":entry["coreRef"],
                    "coreBasis":entry["coreBasis"],"domainRef":entry["domainRef"],
                    "researchMode":entry["researchMode"],"baseMode":entry["baseMode"],
                    "question":entry["question"],"subQuestions":entry["subQuestions"],
                    "subQuestionStatus":entry["subQuestionStatus"],
                    "methodVersion":entry["methodVersion"],"skillVersion":entry["skillVersion"],
                    "findings":entry["findings"],"materials":materials,
                    "createdAt":entry["createdAt"]
                }));
            }
            analysis["deepAnalyses"] = json!(analyses);
            analysis
        }
        None => Value::Null,
    };
    tx.commit().await?;
    Ok(
        json!({"contract":"content-understanding.read.v1","workRef":work,"analysis":result,"currentRequest":current_request,"materialReadiness":p.coverage["materialReadiness"]}),
    )
}

/// Qualified saved Core cards, newest first. This does not schedule understanding or L2.
/// A consumer freezes analysisRef and subsequently selects that same saved Core.
#[cfg(test)]
pub(crate) async fn core_cards_at(
    db: &Database,
    domain: Uuid,
    work: Uuid,
    cutoff: &str,
) -> Result<Vec<Value>, FoundationError> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let cards = core_cards_in(&mut tx, domain, work, cutoff).await?;
    tx.commit().await?;
    Ok(cards)
}

/// A scoped author-video packet must consume a Core that includes a transcript.
/// Ordinary historical readback can still show a qualified older analysis.
pub(crate) async fn core_cards_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: Uuid,
    cutoff: &str,
) -> Result<Vec<Value>, FoundationError> {
    Ok(core_cards_for_works_in(tx, domain, &[work], cutoff)
        .await?
        .remove(&work)
        .unwrap_or_default())
}

pub(crate) async fn core_cards_for_works_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    works: &[Uuid],
    cutoff: &str,
) -> Result<std::collections::BTreeMap<Uuid, Vec<Value>>, FoundationError> {
    core_cards_with_dossiers_in(tx, domain, works, cutoff, None, None).await
}

pub(crate) async fn core_cards_with_dossiers_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    works: &[Uuid],
    cutoff: &str,
    page: Option<(
        &CoreHistory,
        linggan_evidence::creator_discovery::TopicPageMaterials<'_>,
    )>,
    batch: Option<ScopeCards>,
) -> Result<std::collections::BTreeMap<Uuid, Vec<Value>>, FoundationError> {
    let (rows, videos) = if let Some(mut batch) = batch {
        // Never use the prefetch itself as a qualification decision.
        batch
            .rows
            .retain(|row| works.contains(&row.get("work_ref")));
        (batch.rows, Some(batch.videos))
    } else {
        let rows = sqlx::query("SELECT core.work_ref,core.request_ref,core.result->'card' AS card,core.material_snapshot_identity,request.input_manifest FROM linggan_content_understanding_saved_core core JOIN linggan_content_understanding_request request USING(request_ref) WHERE core.work_ref=ANY($1) AND core.method_version=$2 AND core.result IS NOT NULL AND core.created_at<=$3::timestamptz ORDER BY core.work_ref,core.created_at DESC,core.request_ref DESC")
        .bind(works).bind(METHOD).bind(cutoff).fetch_all(&mut **tx).await?;
        (rows, None)
    };
    let mut cards = std::collections::BTreeMap::<Uuid, Vec<Value>>::new();
    if rows.is_empty() {
        return Ok(cards);
    }
    let with_saved_cards: Vec<Uuid> = rows.iter().map(|row| row.get("work_ref")).collect();
    let (history, dossiers) = page.unzip();
    let packets =
        source::load_available(tx, domain, &with_saved_cards, cutoff, dossiers, videos).await?;
    for row in rows {
        let work = row.get("work_ref");
        let Some(packet) = packets.get(&work) else {
            continue;
        };
        let ready = packet.coverage["materialReadiness"]["state"] == "ready";
        let same = coverage::qualified(
            &row.get::<String, _>("material_snapshot_identity"),
            &packet.snapshot.material_snapshot_identity,
            ready,
        );
        let usable = if same {
            true
        } else {
            match serde_json::from_value::<source::Packet>(row.get("input_manifest")) {
                Ok(saved) => {
                    source::saved_result_available(
                        tx,
                        work,
                        cutoff,
                        &saved,
                        packet,
                        history.map(|h| (h, row.get("request_ref"))),
                    )
                    .await?
                }
                Err(_) => false,
            }
        };
        if usable {
            cards.entry(work).or_default().push(row.get("card"));
        }
    }
    Ok(cards)
}

#[cfg(test)]
#[path = "content_understanding/topic_tests.rs"]
pub(crate) mod topic_tests;
