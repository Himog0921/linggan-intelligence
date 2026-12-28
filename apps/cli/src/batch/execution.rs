use super::*;

fn accept(item: &mut Item, d: Uuid, receipt: &Value) -> Result<()> {
    let job = id(&receipt["jobRef"])?;
    if id(&receipt["requestId"])? != item.request_id
        || id(&receipt["domainRef"])? != d
        || id(&receipt["data"]["workRef"])? != item.work_ref
        || item.job_ref.is_some_and(|j| j != job)
    {
        return Err((8, "收到的回执与原任务不符".into()));
    }
    let l1 = &receipt["data"]["l1"];
    item.job_ref = Some(job);
    item.gaps = receipt["gaps"].clone();
    item.state = match receipt["status"].as_str() {
        Some("accepted" | "waiting") => State::Waiting,
        Some("blocked") => State::Blocked,
        Some("failed") => State::Failed,
        Some("succeeded" | "partial")
            if matches!(l1["state"].as_str(), Some("reused" | "succeeded")) =>
        {
            item.request_ref = Some(id(&l1["requestRef"])?);
            if receipt["status"] == "partial" || l1["sourceChanged"] != false {
                State::Partial
            } else if l1["state"] == "reused" {
                State::Reused
            } else {
                State::Succeeded
            }
        }
        Some("partial") => State::Partial,
        _ => State::Checking,
    };
    Ok(())
}

pub(super) fn refresh(api: &Api, d: Uuid, path: &Path, plan: &mut Plan) -> Result<()> {
    for i in 0..plan.items.len() {
        let item = &mut plan.items[i];
        if !matches!(item.state, State::Waiting | State::Checking) {
            continue;
        }
        let url = item.job_ref.map_or_else(
            || format!("{JOBS}?domainRef={d}&requestId={}", item.request_id),
            |j| format!("{JOBS}/{j}"),
        );
        match api.get(&url) {
            Ok(v) => accept(item, d, &v)?,
            Err(e @ (3, _)) => return Err(e),
            // Keep the original request ID and reconcile only existing receipts.
            Err((4, msg)) if msg == "job_not_found" && item.job_ref.is_none() => {
                item.state = State::Blocked;
                item.gaps = json!([msg]);
            }
            Err((_, msg)) => {
                item.state = State::Checking;
                item.gaps = json!([msg]);
            }
        }
        plan.save(path)?;
    }
    Ok(())
}
