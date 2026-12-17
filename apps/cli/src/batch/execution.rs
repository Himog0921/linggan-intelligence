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
            // A missing submission has no server receipt. A later explicit submit
            // can use the same immutable request ID. Status never posts.
            Err((4, msg)) if msg == "job_not_found" && item.job_ref.is_none() => {
                item.state = State::Ready;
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

pub(super) fn submit(api: &Api, d: Uuid, path: &Path, plan: &mut Plan, limit: usize) -> Result<()> {
    refresh(api, d, path, plan)?;
    if plan.items.iter().any(|i| i.state == State::Checking) {
        return Err((8, "存在待核对回执，请先用 batch status 核对原请求".into()));
    }
    let reserved = plan
        .items
        .iter()
        .filter(|i| i.job_ref.is_some() || i.state == State::Ready)
        .count();
    if reserved > limit {
        return Err(bad(&format!(
            "整份计划已有及待提交任务共 {reserved} 篇，超过 --max-new {limit}，未新增提交。请调整选篇范围"
        )));
    }
    for index in 0..plan.items.len() {
        let item = &mut plan.items[index];
        if item.state != State::Ready {
            continue;
        }
        select::inspect(api, d, item)?;
        if item.state != State::Ready {
            plan.save(path)?;
            continue;
        }
        let body = json!({"domainRef":d,"workRef":item.work_ref,"l1":true,"researchOnly":true,"requestId":item.request_id});
        item.state = State::Checking;
        plan.save(path)?;
        let item = &mut plan.items[index];
        match api.post(JOBS, body) {
            Ok(v) => accept(item, d, &v)?,
            Err((code, message)) => {
                if matches!(code, 2..=4) {
                    item.state = State::Blocked
                }
                item.gaps = json!([message]);
                plan.save(path)?;
                if code == 3 {
                    return Err((3, message));
                }
                if code == 8 {
                    break;
                }
                continue;
            }
        }
        plan.save(path)?;
        if plan.items[index].state == State::Checking {
            break;
        }
    }
    Ok(())
}
