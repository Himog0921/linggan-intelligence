use super::*;
use crate::research_text::content_hash;
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};

pub async fn coverage(v: &Viewer, q: Uuid) -> Result<Value> {
    let mut tx = begin(v).await?;
    let result = load(&mut tx, v, q, false).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn load(
    conn: &mut PgConnection,
    v: &Viewer,
    q: Uuid,
    lock: bool,
) -> Result<Value> {
    let sql = "SELECT topic_ref,domain_ref,evidence_ref,proposal,as_of::text FROM insights_review_question WHERE question_ref=$1";
    let row = sqlx::query(if lock {"SELECT topic_ref,domain_ref,evidence_ref,proposal,as_of::text FROM insights_review_question WHERE question_ref=$1 FOR UPDATE"} else {sql})
        .bind(q)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(ReadError::NotVisible)?;
    let root: Uuid = row.try_get("topic_ref")?;
    let anchor: Uuid = row.try_get("evidence_ref")?;
    let domain: Uuid = row.try_get("domain_ref")?;
    let mut view: Value = row.try_get("proposal")?;
    view["original_claim"] = view["claim"].clone();
    view["question_ref"] = json!(q);
    view["domain_ref"] = json!(domain);
    view["as_of"] = json!(row.try_get::<String, _>("as_of")?);
    view["can_decide"] = json!(v.members.is_none());
    let mut linked = BTreeMap::new();
    let mut live = BTreeMap::new();
    let mut candidates = BTreeMap::new();
    let rows:Vec<(Uuid,Uuid,String)>=sqlx::query_as(
        "SELECT topic_ref,evidence_ref,role FROM insights_review_observation WHERE question_ref=$1 ORDER BY topic_ref,evidence_ref")
        .bind(q).fetch_all(&mut *conn).await?;
    let known = rows.iter().map(|r| r.1).collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    for (topic, _, _) in &rows {
        if !seen.insert(*topic) {
            continue;
        }
        let current = match topics::load(conn, v, *topic).await {
            Ok(t) if t["domain_ref"] == json!(domain) => t,
            Ok(_) | Err(ReadError::NotVisible | ReadError::Forbidden) => continue,
            Err(e) => return Err(e),
        };
        for ev in evidence(&current) {
            let key = id(ev, "evidence_ref")?;
            let mut item = json!({"evidence_ref":key,"profile_ref":ev["profile_ref"],"quote":ev["quote"],"topic_ref":topic,"role":ev["role"]});
            if let Some((_, _, role)) = rows.iter().find(|r| r.0 == *topic && r.1 == key) {
                if role == "support" && ev["role"] != "support" {
                    continue;
                }
                item["role"] = json!(role);
                live.insert(key, item);
                linked.insert(
                    *topic,
                    json!({"topic_ref":topic,"decision":current["decision"]}),
                );
            } else if !known.contains(&key) {
                candidates.insert(key, item);
            }
        }
    }
    if !linked.contains_key(&root) || !live.contains_key(&anchor) {
        return Err(ReadError::NotVisible);
    }
    view["topics"] = json!(linked.into_values().collect::<Vec<_>>());
    view["observations"] = json!(live.values().collect::<Vec<_>>());
    view["candidates"] = json!(candidates.into_values().collect::<Vec<_>>());
    let history = history(conn, q, &live, &mut view).await?;
    view["history"] = json!(history);
    view["suggestion"] = json!(suggestion(&view));
    view["revision"] = json!(content_hash(
        &json!([
            q,
            view["history"],
            view["observations"],
            view["candidates"],
            view["topics"],
            view["state"]
        ])
        .to_string()
    ));
    Ok(view)
}

async fn history(
    conn: &mut PgConnection,
    q: Uuid,
    live: &BTreeMap<Uuid, Value>,
    view: &mut Value,
) -> Result<Vec<Value>> {
    let rows=sqlx::query("SELECT d.action,d.reason,d.recorded_at::text,d.reviewed_refs,r.payload->>'claim' AS claim,
        d.decision_ref FROM insights_review_decision d LEFT JOIN insights_research_revision r USING(revision_ref)
        WHERE d.question_ref=$1 ORDER BY d.decision_ref")
        .bind(q).fetch_all(conn).await?;
    let mut history = vec![];
    let mut state = "proposed";
    let mut used = BTreeSet::new();
    for row in rows {
        let refs: Vec<Uuid> = row.try_get("reviewed_refs")?;
        let allowed = refs.iter().all(|k| live.contains_key(k));
        let action: String = row.try_get("action")?;
        let claim: Option<String> = row.try_get("claim")?;
        if action != "pending" {
            used = refs.into_iter().collect();
            state = match action.as_str() {
                "withdraw" => "withdrawn",
                _ if !allowed => "needs_review",
                _ => "confirmed",
            };
            if state == "confirmed" {
                view["claim"] = json!(claim);
            } else {
                view["claim"] = view["original_claim"].clone();
            }
        }
        history.push(json!({"action":action,"recorded_at":row.try_get::<String,_>("recorded_at")?,
            "reason":if allowed{row.try_get::<String,_>("reason")?}else{"原依据已失效，历史内容不可展示".into()},
            "claim":if allowed && action!="withdraw"{claim}else{None}}));
    }
    view["state"] = json!(state);
    view["unreviewed"] = json!(
        live.keys()
            .filter(|k| !used.contains(k))
            .collect::<Vec<_>>()
    );
    Ok(history)
}

fn suggestion(view: &Value) -> &'static str {
    if view["state"] == "withdrawn" {
        return "已撤回。复核原始提议与现有依据后，可修正并重新确认。";
    }
    if view["state"] == "needs_review" {
        return "原判断的依据已变化，旧判断已停用。请从提议重新核对。";
    }
    let observations = view["observations"].as_array().into_iter().flatten();
    if observations.clone().any(|o| o["role"] == "counter") {
        return "发现反例。对照竞争解释，判断需要收窄条件、修正还是撤回。";
    }
    if observations.clone().any(|o| o["role"] == "limit") {
        return "有适用限制，请核对判断是否超出观察范围。";
    }
    if view["candidates"].as_array().is_some_and(|c| !c.is_empty()) {
        return "同题还有待比对的材料，请先分辨支持、反例与背景。";
    }
    "尚无明确反例。仅记录当前覆盖，跨期有效性仍待验证。"
}
