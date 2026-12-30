use super::*;

fn add(items: &mut Vec<Item>, work: Uuid, title: Option<&str>, source: Option<Value>) {
    let i = if let Some(found) = items.iter_mut().find(|i| i.work_ref == work) {
        found
    } else {
        items.push(Item {
            work_ref: work,
            title: title.map(str::to_owned),
            sources: vec![],
            metric: None,
            state: State::Ready,
            request_id: Uuid::new_v4(),
            job_ref: None,
            request_ref: None,
            gaps: Value::Null,
        });
        items.last_mut().unwrap()
    };
    if let Some(v) = source
        && !i.sources.contains(&v)
    {
        i.sources.push(v)
    }
}

fn collect_run(
    api: &Api,
    d: Uuid,
    run: Uuid,
    term: Option<&str>,
    admin: bool,
    items: &mut Vec<Item>,
) -> Result<()> {
    let progress = keywords::run(api, d, &Keywords::Status { run }, admin)?;
    let row = &progress["data"];
    if row["ended"] != true
        || row["source_kind"] != "temporary_keyword"
        || term.is_some_and(|k| row["name"] != k)
    {
        return Err(bad("请核对关键词与任务编号，等待采集结束后再选篇"));
    }
    let mut seen = HashSet::new();
    for page in 1.. {
        let reply = keywords::run(api, d, &Keywords::Works { run, page }, admin)?;
        let data = &reply["data"];
        let rows = data["items"]
            .as_array()
            .ok_or_else(|| bad("作品清单不可用"))?;
        let total = data["total"]
            .as_u64()
            .ok_or_else(|| bad("未取得任务作品总数"))?;
        for r in rows {
            let work = id(&r["publicRef"])?;
            if !seen.insert(work) {
                return Err(bad("任务分页有重复，无法确定完整范围"));
            }
            add(
                items,
                work,
                r["title"].as_str(),
                Some(
                    json!({"keyword":row["name"],"runRef":run,"ordinal":r["ordinal"],"gap":r["gapReason"]}),
                ),
            );
        }
        if seen.len() as u64 == total {
            break;
        }
        if rows.is_empty() || seen.len() as u64 > total {
            return Err(bad("任务清单不完整"));
        }
    }
    Ok(())
}

pub(super) fn plan(
    api: &Api,
    d: Uuid,
    args: &BatchPlan,
    source: Option<Value>,
    owner: Value,
    admin: bool,
    mode: Selection,
) -> Result<Plan> {
    let mut items = vec![];
    if let Some(b) = source {
        if b["schema"] != "lgi.keyword-plan.v1" || b["owner"] != owner {
            return Err((3, "请使用原账号、站点、领域和已提交的关键词计划".into()));
        }
        for row in b["items"].as_array().ok_or_else(|| bad("没有关键词记录"))? {
            let term = row["keyword"].as_str().ok_or_else(|| bad("未取得关键词"))?;
            let run =
                id(&row["runRef"]).map_err(|_| bad("有关键词尚未取得任务编号，请先核对回执"))?;
            collect_run(api, d, run, Some(term), admin, &mut items)?;
        }
    }
    for run in &args.run {
        collect_run(api, d, *run, None, admin, &mut items)?
    }
    for work in &args.work {
        add(&mut items, *work, None, None)
    }
    let unique = items.len();
    if unique == 0 {
        return Err(bad("来源中没有作品"));
    }
    let mut excluded = vec![];
    if args.sort != "input" {
        for item in &mut items {
            let v = read::metadata(api, d, &item.work_ref, None)?;
            item.metric = v["metadata"]["interaction"][&args.sort]["value"].as_u64();
            if item.metric.is_none() {
                excluded.push(json!({"workRef":item.work_ref,"sources":item.sources,"reason":"metric_unknown"}));
            }
        }
        items.retain(|i| i.metric.is_some());
        items.sort_by_key(|i| std::cmp::Reverse(i.metric));
    }
    if let Some(n) = args.top {
        items.truncate(n as usize)
    }
    for item in &mut items {
        if mode != Selection::Fresh {
            match inspect(api, d, item) {
                Err((4, _)) if mode == Selection::PreferHistory => (),
                other => other?,
            }
        }
        if item.title.is_none() && (mode == Selection::Legacy || item.request_ref.is_some()) {
            let doc = api.get(&format!(
                "/api/local/work-resources/{}/research-dossier?domain={d}",
                item.work_ref
            ))?;
            if id(&doc["dossier"]["workRef"])? != item.work_ref {
                return Err(bad("底稿编号不一致"));
            }
            item.title = doc["dossier"]["note"]["displayTitle"]
                .as_str()
                .map(str::to_owned);
        }
    }
    Ok(Plan {
        schema: SCHEMA.into(),
        owner,
        domain: d.to_string(),
        sort: args.sort.clone(),
        top: args.top,
        unique,
        excluded,
        items,
    })
}

pub(super) fn inspect(api: &Api, d: Uuid, item: &mut Item) -> Result<()> {
    let w = item.work_ref;
    let v = api.get(&format!("{}/latest?domainRef={d}&workRef={w}", read::CU))?;
    if id(&v["workRef"])? != w || v.get("analysis").is_none() {
        return Err(bad("无法确认原研究状态"));
    }
    let a = &v["analysis"];
    if a["state"] == "succeeded"
        && a["sourceChanged"] == false
        && a["result"]["card"]["core"].is_object()
    {
        item.request_ref = Some(id(&a["requestRef"])?);
        item.state = State::Reused;
        item.gaps = Value::Null;
        return Ok(());
    }
    if [a, &v["currentRequest"]]
        .iter()
        .any(|r| matches!(r["state"].as_str(), Some("pending" | "running")))
    {
        item.state = State::Blocked;
        item.gaps = json!(["l1_already_running"]);
        return Ok(());
    }
    item.state = State::Blocked;
    item.gaps =
        json!({"reasons":["legacy_research_retired"],"material":v["materialReadiness"]["state"]});
    Ok(())
}
