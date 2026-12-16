use super::*;

fn check_run(v: Value, domain: Uuid, run: Option<Uuid>, status: &str) -> Result<Value> {
    let (d, r) = if v["run_ref"].is_string() {
        (id(&v["domain_ref"])?, id(&v["run_ref"])?)
    } else {
        (id(&v["domainRef"])?, id(&v["runRef"])?)
    };
    if d != domain || run.is_some_and(|expected| r != expected) {
        return Err((8, "采集任务或领域与请求不符".into()));
    }
    Ok(result(status, v))
}

fn archive_receipt(v: Value, request: Uuid) -> Result<Value> {
    if v["action"] != "archive" || id(&v["requestRef"])? != request {
        return Err((8, "建档回执与请求不符".into()));
    }
    let status = match v["outcome"].as_str() {
        Some("applied") => "accepted",
        Some("rejected") => "blocked",
        _ => "unknown",
    };
    Ok(result(status, v))
}

pub fn run(api: &Api, d: Uuid, cmd: &Keywords, admin: bool) -> Result<Value> {
    let runs = if admin {
        "/api/collection/runs"
    } else {
        let profile = api.get("/api/local/auth/cli")?;
        if !profile["researchDomains"]
            .as_array()
            .is_some_and(|domains| {
                domains
                    .iter()
                    .any(|row| row["domainRef"] == json!(d) && row["keywordBatch"] == true)
            })
        {
            return Err((3, "当前领域未开放批量采集，请核对研究权限和服务版本".into()));
        }
        "/api/local/keyword-runs"
    };
    match cmd {
        Keywords::Collect {
            keyword,
            limit,
            sort,
            comments,
            mode,
        } => {
            let word = keyword.trim();
            if word.is_empty() || word.chars().count() > 80 {
                return Err(bad("关键词长度应为 1 至 80 个字符"));
            }
            let mut body = json!({"domainRef": d, "source":{"kind":"temporary_keyword","query":word},
                "ranking":sort.replace('-',"_"),"workLimit":limit,"commentMode":comments.replace('-',"_")});
            if !mode.apply {
                return Ok(result("preview", body));
            }
            let key = mode.request_id.unwrap_or_else(Uuid::new_v4);
            eprintln!("请求编号  {key}");
            body["idempotencyKey"] = json!(key);
            check_run(api.post(runs, body)?, d, None, "accepted")
        }
        Keywords::Status { run } => check_run(
            api.get(&format!("{runs}/{run}?domainRef={d}"))?,
            d,
            Some(*run),
            "succeeded",
        ),
        Keywords::Works { run, page } => check_run(
            api.get(&format!("{runs}/{run}/works?domainRef={d}&page={page}"))?,
            d,
            Some(*run),
            "succeeded",
        ),
        Keywords::Receipt {
            request,
            archive: false,
        } => check_run(
            api.get(&format!("{runs}/requests/{request}?domainRef={d}"))?,
            d,
            None,
            "accepted",
        ),
        Keywords::Receipt {
            request,
            archive: true,
        } => archive_receipt(
            api.get(&format!(
                "/api/collection/commands/receipts/{request}?action=archive"
            ))?,
            *request,
        ),
        Keywords::Archive { target, gaps, mode } => {
            let current = patrol::target(api, d, *target)?;
            if current["target"]["kind"] != "keyword" {
                return Err(bad("请选择已登记的关键词目标"));
            }
            let mut fields = json!({"row_target_ref":target,"domain_ref":d,"return_domain":d});
            if *gaps {
                fields["archive_action"] = json!("gaps");
            }
            if !mode.apply {
                return Ok(result(
                    "preview",
                    json!({"target":current["target"],"fields":fields}),
                ));
            }
            let key = mode.request_id.unwrap_or_else(Uuid::new_v4);
            let context = api.get("/api/collection/commands/context")?;
            eprintln!("请求编号  {key}");
            archive_receipt(
                api.post(
                    "/api/collection/commands/archive",
                    json!({"requestRef":key,"epoch":context["epoch"],"fields":fields}),
                )?,
                key,
            )
        }
    }
}
