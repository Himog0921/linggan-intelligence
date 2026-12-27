use super::super::write::{self, Dependency, Projection, RevisionCommand, WriteOutcome};
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    revision: String,
    action: String,
    reason: String,
    claim: Option<String>,
}

pub async fn decide(v: &Viewer, q: Uuid, d: Decision) -> Result<Value> {
    if v.members.is_some() {
        return Err(ReadError::Forbidden);
    }
    if !matches!(d.action.as_str(), "keep" | "amend" | "withdraw" | "pending")
        || !valid(&d.reason)
        || match d.action.as_str() {
            "amend" => !d.claim.as_deref().is_some_and(valid),
            _ => d.claim.is_some(),
        }
    {
        return Err(ReadError::Invalid);
    }
    let mut tx = begin(v).await?;
    let data = coverage::load(&mut tx, v, q, true).await?;
    check(&data, &d.revision)?;
    if d.action == "keep" && matches!(data["state"].as_str(), Some("withdrawn" | "needs_review")) {
        return Err(ReadError::Invalid);
    }
    let refs = data["observations"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|o| id(o, "evidence_ref"))
        .collect::<Result<Vec<_>>>()?;
    // Continuing observation neither publishes a proposal nor changes a confirmed claim.
    let rev = if d.action == "pending" {
        None
    } else {
        let previous: Option<Uuid> = sqlx::query_scalar(
            "SELECT revision_ref FROM insights_research_revision
           WHERE object_ref=$1 ORDER BY revision DESC LIMIT 1",
        )
        .bind(q)
        .fetch_optional(&mut *tx)
        .await?;
        let cmd = command(&data, v.member, q, previous, &d)?;
        match write::accept_in(&mut tx, &cmd, None).await? {
            WriteOutcome::Accepted(r)
            | WriteOutcome::Unchanged(r)
            | WriteOutcome::Duplicate(Some(r)) => Some(r),
            WriteOutcome::Rejected("invalid_actor_or_event") => return Err(ReadError::Forbidden),
            _ => return Err(ReadError::VersionChanged),
        }
    };
    sqlx::query("INSERT INTO insights_review_decision(question_ref,member_ref,action,reason,revision_ref,reviewed_refs) VALUES($1,$2,$3,$4,$5,$6)")
      .bind(q).bind(v.member).bind(&d.action).bind(d.reason.trim()).bind(rev).bind(refs).execute(&mut *tx).await?;
    let new = coverage::load(&mut tx, v, q, false).await?;
    tx.commit().await?;
    Ok(json!({"question_ref":q,"revision":new["revision"],"action":d.action}))
}

fn command(
    data: &Value,
    actor: Uuid,
    q: Uuid,
    previous: Option<Uuid>,
    d: &Decision,
) -> Result<RevisionCommand> {
    let observations = data["observations"]
        .as_array()
        .ok_or(ReadError::NotVisible)?;
    let anchor = observations
        .iter()
        .find(|o| o["evidence_ref"] == data["evidence_ref"])
        .ok_or(ReadError::NotVisible)?;
    let withdraw = d.action == "withdraw";
    let claim = d
        .claim
        .as_deref()
        .map(str::trim)
        .or(data["claim"].as_str())
        .ok_or(ReadError::Invalid)?;
    let mut dependencies = vec![];
    let mut counters = vec![];
    if !withdraw {
        for item in observations {
            let reference = id(item, "evidence_ref")?;
            let role = item["role"].as_str().ok_or(ReadError::Invalid)?;
            if role == "counter" {
                counters.push(reference);
            }
            dependencies.push(Dependency {
                fragment_key: "claim".into(),
                group_key: "reviewed".into(),
                evidence_ref: Some(reference),
                upstream_revision_ref: None,
                role: role.into(),
                use_kind: "fact".into(),
            });
        }
    }
    let fragments = if withdraw {
        vec![]
    } else {
        vec![json!({"fragment_key":"claim","claim_kind":"research_interpretation","text":claim})]
    };
    let payload = json!({
        "judgment_ref":q,"previous_revision_ref":previous,"question":data["question"],
        "claim":claim,"unit":"读者任务","scope":{"conditions":[data["conditions"]],"sample_range":data["sample_range"]},
        "as_of":data["as_of"],"next_check":data["next_check"],"alternative":data["alternative"],
        "discriminator":data["discriminator"],"reason":d.reason.trim(),"counter_refs":counters,
        "affected_fragments":["claim"],"review_state":"confirmed","change_kind":d.action,"fragments":fragments,
    });
    Ok(RevisionCommand {
        event_key: format!("review:{q}:{}", d.revision),
        actor_ref: actor,
        profile_ref: id(anchor, "profile_ref")?,
        object_ref: q,
        kind: "judgment".into(),
        business_key: format!("question:{q}"),
        previous_revision_ref: previous,
        method_version: "R2.1".into(),
        schema_version: "insights-judgment.v1".into(),
        state: if withdraw { "stale" } else { "ready" }.into(),
        reason_code: withdraw.then(|| "withdrawn".into()),
        payload,
        origin: "reviewed".into(),
        projection: Some(Projection {
            slot: "judgment".into(),
            ordinal: 0,
        }),
        dependencies,
    })
}
