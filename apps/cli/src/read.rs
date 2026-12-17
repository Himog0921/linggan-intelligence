use super::*;
pub(super) const CU: &str = "/api/local/content-understanding";
pub fn preview(api: &Api, d: Uuid, w: Uuid) -> Result<Value> {
    api.get(&format!("{CU}/preview?domainRef={d}&workRef={w}"))
}
fn catalog_path(d: Uuid, p: &Page, kind: &str, query: &str, extra: &str) -> String {
    let mut path = format!(
        "/api/local/comment-study/{kind}?domain={d}&limit={}&q={}{}",
        p.limit,
        enc(query),
        extra
    );
    if let Some(cursor) = &p.cursor {
        path += &format!("&cursor={}", enc(cursor))
    }
    path
}
fn grouped(api: &Api, paths: Vec<(&str, String)>) -> Result<Value> {
    let mut data = json!({});
    let mut gaps = vec![];
    for (name, path) in &paths {
        match api.get(path) {
            Ok(v) => data[name.to_string()] = v,
            Err((code, msg)) => gaps.push(json!({"section":name,"code":code,"message":msg})),
        }
    }
    let mut v = result(
        if gaps.is_empty() {
            "succeeded"
        } else if gaps.len() == paths.len() {
            "failed"
        } else {
            "partial"
        },
        data,
    );
    v["gaps"] = json!(gaps);
    Ok(v)
}
fn week(api: &Api, d: Uuid, w: &str) -> Result<Value> {
    if w != "current"
        && !w
            .chars()
            .all(|c| c.is_ascii_digit() || c == '-' || c == 'W')
    {
        return Err(bad("周次格式错误"));
    }
    api.get(&format!("/api/local/opportunity/v2/domains/{d}/weeks/{w}"))
}
pub fn run(api: &Api, d: Uuid, cmd: &Cmd) -> Result<Value> {
    let data = match cmd {
        Cmd::System(_) => {
            return grouped(
                api,
                vec![
                    (
                        "collection",
                        format!("/api/collection/workspace/shell?domain={d}"),
                    ),
                    (
                        "runtime",
                        format!("/api/collection/workspace/runtime?domain={d}"),
                    ),
                    ("readiness", "/api/local/automation/readiness".into()),
                    ("automation", format!("{CU}/automation?domainRef={d}")),
                ],
            );
        }
        Cmd::Works(Works::Find { query, cursor }) => find(api, d, query, cursor.as_deref())?,
        Cmd::Works(Works::Metadata { work, as_of }) => metadata(api, d, work, as_of.as_deref())?,
        Cmd::Works(Works::List { page }) => api.get(&catalog_path(d, page, "works", "", ""))?,
        Cmd::Works(Works::Show { work } | Works::Dossier { work, .. }) => {
            let fmt = match cmd {
                Cmd::Works(Works::Dossier { format, .. }) => format.as_str(),
                _ => "json",
            };
            let mut v = api.get(&format!(
                "/api/local/work-resources/{work}/research-dossier?domain={d}&format={fmt}"
            ))?;
            if matches!(cmd, Cmd::Works(Works::Show { .. })) {
                v = v["dossier"]["note"].take()
            }
            v
        }
        Cmd::Comments(Comments::Search {
            query,
            work,
            min_likes,
            sort,
            page,
        }) => {
            let mut extra = String::new();
            if let Some(w) = work {
                extra += &format!("&workRef={w}")
            }
            if let Some(n) = min_likes {
                extra += &format!("&minLikes={n}")
            }
            if sort.as_deref() == Some("likes") {
                extra += "&sort=like_desc"
            }
            api.get(&catalog_path(d, page, "comments", query, &extra))?
        }
        Cmd::Search { query, kinds, page } => return search(api, d, query, kinds, page),
        Cmd::Topics(Topics::Week { week: w }) => week(api, d, w)?,
        Cmd::Topics(Topics::Explain { week: w, pick }) => {
            return explain(api, d, w, pick);
        }
        Cmd::Ops(Ops::Publications { from, to, page }) => {
            let domain = if d.is_nil() {
                "all".to_string()
            } else {
                d.to_string()
            };
            let mut path = format!("/api/local/ops/publications?domain={domain}&page={page}");
            for (k, v) in [("from", from), ("to", to)] {
                if let Some(s) = v {
                    path += &format!("&{k}={}", enc(s))
                }
            }
            api.get(&path)?
        }
        Cmd::Targets(Targets::List) => {
            api.get(&format!("/api/collection/workspace/targets?domain={d}"))?
        }
        Cmd::Targets(Targets::Show { target }) => patrol::target(api, d, *target)?,
        Cmd::L1(L1::Preview { work }) => return Ok(result("preview", preview(api, d, *work)?)),
        Cmd::L1(L1::Show { work, request }) => {
            let path = request.map_or("latest".into(), |r| format!("requests/{r}"));
            api.get(&format!("{CU}/{path}?domainRef={d}&workRef={work}"))?
        }
        Cmd::Jobs(Jobs::List { limit }) => {
            api.get(&format!("{JOBS}?domainRef={d}&limit={limit}"))?
        }
        Cmd::Jobs(Jobs::Show {
            request_id: Some(k),
            ..
        }) => api.get(&format!("{JOBS}?domainRef={d}&requestId={k}"))?,
        _ => return Err(bad("缺少命令参数")),
    };
    Ok(result("succeeded", data))
}

fn explain(api: &Api, d: Uuid, w: &str, pick: &Uuid) -> Result<Value> {
    let v = week(api, d, w)?;
    let p = v["picks"]
        .as_array()
        .and_then(|a| a.iter().find(|p| p["pickRef"] == pick.to_string()))
        .ok_or_else(|| bad("本周未找到此入选记录"))?;
    let mut output = json!({"pick":p,"rules":v["rules"],"week":v["week"],"data":v["data"]});
    let kind = p["sourceKind"].as_str().unwrap_or("comment_problem");
    let suffix = match kind {
        "comment_problem" => format!("problems/{}", id(&p["problemRef"])?),
        "own_hit" | "external_hit" | "manual_seed" => {
            format!("items/{kind}/{}", id(&p["sourceRef"])?)
        }
        _ => return Err((8, "选题来源无法识别".into())),
    };
    match api.get(&format!(
        "/api/local/opportunity/v2/domains/{d}/{suffix}?week={}",
        enc(v["week"]["week"].as_str().unwrap_or(w))
    )) {
        Ok(detail) => output["detail"] = detail,
        Err((code, message)) => {
            let mut reply = result("partial", output);
            reply["gaps"] = json!([{"section":"detail","code":code,"message":message}]);
            return Ok(reply);
        }
    }
    Ok(result("succeeded", output))
}

fn search(api: &Api, d: Uuid, query: &str, kinds: &str, page: &Page) -> Result<Value> {
    if page.cursor.is_some() && kinds.contains(',') {
        return Err(bad("分页时请选一个类型"));
    }
    let mut paths = Vec::new();
    for k in kinds.split(',') {
        if !matches!(k, "works" | "comments") {
            return Err(bad("类型为 works 或 comments"));
        }
        let path = catalog_path(d, page, k, query, "");
        paths.push((k, path))
    }
    grouped(api, paths)
}

pub(super) fn metadata(api: &Api, d: Uuid, work: &Uuid, as_of: Option<&str>) -> Result<Value> {
    let mut path = format!(
        "/api/local/work-resources/{work}/research-dossier/metadata?domain={d}&sections=author,interaction,publication"
    );
    if let Some(at) = as_of {
        path += &format!("&asOf={}", enc(at));
    }
    let response = api.get(&path)?;
    if id(&response["workRef"])? != *work {
        return Err((8, "元数据作品编号不符".into()));
    }
    Ok(response)
}

fn find(api: &Api, d: Uuid, query: &str, cursor: Option<&str>) -> Result<Value> {
    if query.trim().is_empty() {
        return Err(bad("请指定非空关键词"));
    }
    let mut path = format!(
        "/api/local/work-resources?projection=compact&domain={d}&q={}",
        enc(query.trim())
    );
    if let Some(c) = cursor {
        path += &format!("&cursor={}", enc(c));
    }
    api.get(&path)
}
