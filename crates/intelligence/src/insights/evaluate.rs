use super::rules::Rules;
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};

fn observations(facts: &mut Value, rows: &[Value]) {
    let known = |o: &Value, key: &str| o[format!("{key}_state")] == "KNOWN" && o[key].is_number();
    let detail = rows.iter().find(|o| o["channel"] == "detail");
    let discovery = |key: &str| {
        rows.iter()
            .find(|o| o["channel"] == "discovery" && known(o, key))
    };
    facts["latest_observed_at"] = rows
        .first()
        .map(|o| o["observed"].clone())
        .unwrap_or_default();
    facts["source_time_gap"] = json!(rows.iter().any(|o| o["observed"].is_null()));
    if let Some(d) = detail {
        if known(d, "comment_count") {
            facts["detail_comment_count"] = d["comment_count"].clone();
        }
        facts["detail_ref"] = d["material_ref"].clone();
        facts["published_at"] = d["published_at"].clone();
    }
    if let Some(d) = discovery("comment_count") {
        facts["discovery_comment_count"] = d["comment_count"].clone();
    }
    let mut versions = std::collections::BTreeSet::new();
    for key in ["like_count", "collect_count", "comment_count"] {
        let source = detail
            .filter(|o| known(o, key))
            .or_else(|| discovery(key))
            .or(detail)
            .or(rows.first());
        let state = format!("{key}_state");
        let Some(o) = source else {
            facts["metrics"][key] = json!({"state":"NOT_OBSERVED","value":null});
            facts[key] = Value::Null;
            continue;
        };
        let value = if o[&state] == "KNOWN" {
            o[key].clone()
        } else {
            Value::Null
        };
        facts[key] = value.clone();
        versions.insert(o["material_ref"].as_str());
        facts["metrics"][key] = json!({"state":o[&state],"value":value,"channel":o["channel"],
     "observed_at":o["observed"],"created_at":o["created_at"],"source_ref":o["material_ref"],
     "package_ref":o["package_ref"],"receipt_ref":o["receipt_ref"]});
    }
    facts["multiple_observations"] = json!(versions.len() > 1);
}

pub(super) fn evaluate(
    row: &PgRow,
    own: bool,
    config: Option<&Value>,
) -> Result<Value, sqlx::Error> {
    let rule: Rules = serde_json::from_value(config.cloned().unwrap_or(row.try_get("config")?))
        .map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
    if !rule.valid() {
        return Err(sqlx::Error::Protocol("invalid insights rule".into()));
    }
    let (mut facts, decision) = if own {
        let mut facts: Value = row.try_get("facts")?;
        let d = rule.own(&facts);
        facts.as_object_mut().unwrap().remove("age_days");
        (facts, d)
    } else {
        let obs: Option<Value> = row.try_get("observations")?;
        let samples: Option<Value> = row.try_get("samples")?;
        let mut f = json!({"role":row.get::<String,_>("role"),"author_known":row.get::<bool,_>("author_known")});
        observations(
            &mut f,
            obs.as_ref()
                .and_then(Value::as_array)
                .map_or(&[], Vec::as_slice),
        );
        let (mut n, mut h, mut excluded) = (0, 0, 0);
        let mut refs = vec![];
        let mut last = None;
        for s in samples
            .iter()
            .flat_map(|v| v.as_array().into_iter().flatten())
        {
            let Some(body) = s[1].as_str() else {
                excluded += 1;
                continue;
            };
            n += 1;
            h += i64::from(rule.is_hook(body, s[2] == true));
            refs.push(&s[0]);
            last = last.max(s[3].as_str());
        }
        f["sample_as_of"] = json!(last);
        f["excluded_comments"] = json!(excluded);
        f["comment_version"] = json!(crate::research_text::content_hash(&json!(refs).to_string()));
        f["sample_refs"] = json!(refs);
        let d = rule.external(&f, n, h, row.try_get("nominated")?);
        let (first, latest) = qualification(
            obs.as_ref()
                .and_then(Value::as_array)
                .map_or(&[], Vec::as_slice),
            &rule,
            n,
            h,
        );
        f["first_hit_at"] = first;
        f["qualification_at"] = latest;
        (f, d)
    };
    facts
        .as_object_mut()
        .unwrap()
        .extend(decision.as_object().unwrap().clone());
    Ok(facts)
}

// Walk accepted observations in event order. A reread above the same line isn't a
// new qualification. A missing input cannot prove that the work fell below it.
fn qualification(rows: &[Value], rule: &Rules, n: i64, h: i64) -> (Value, Value) {
    let mut first = Value::Null;
    let mut was_hit = false;
    let mut at = Value::Null;
    let mut detail = None;
    let mut known = [None; 3];
    let keys = ["like_count", "collect_count", "comment_count"];
    for o in rows.iter().rev().filter(|o| o["observed"].is_string()) {
        if o["channel"] == "detail" {
            detail = Some(o);
        } else {
            for (i, k) in keys.iter().enumerate() {
                if o[format!("{k}_state")] == "KNOWN"
                    && let Some(value) = o[*k].as_i64()
                {
                    known[i] = Some(value);
                }
            }
        }
        let mut input = json!({});
        for (i, k) in keys.iter().enumerate() {
            input[*k] = json!(
                detail
                    .filter(|d| d[format!("{k}_state")] == "KNOWN")
                    .and_then(|d| d[*k].as_i64())
                    .or(known[i])
            );
        }
        let d = rule.external(&input, n, h, false);
        if d["external_tier"] == "data_pending" {
            continue;
        }
        if !was_hit && d["featured"] == true {
            at = o["observed"].clone();
            if first.is_null() {
                first = at.clone();
            }
        }
        was_hit = d["featured"] == true;
    }
    (first, at)
}

#[cfg(test)]
#[test]
fn repeated_or_late_reads_do_not_promote_the_event() {
    let r = serde_json::from_str(include_str!("defaults.json")).unwrap();
    let row = |v: i64, t: &str| json!({"like_count_state":"KNOWN","collect_count_state":"KNOWN","comment_count_state":"KNOWN","like_count":v,"collect_count":1,"comment_count":1,"channel":"detail","observed":t});
    let history = [row(900, "today"), row(700, "before"), row(100, "old")];
    assert_eq!(
        qualification(&history, &r, 0, 0),
        (json!("before"), json!("before"))
    );
    let history = [row(900, "today"), row(90, "before"), row(300, "old")];
    assert_eq!(
        qualification(&history, &r, 0, 0),
        (json!("old"), json!("today"))
    );
}
