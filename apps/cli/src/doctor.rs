//! Read-only diagnostics. Keep the outcome of each operation independent.
use super::*;

fn check(key: &str, label: &str, state: &str, summary: impl AsRef<str>) -> Value {
    json!({"key":key,"label":label,"state":state,"summary":summary.as_ref()})
}

fn outcome(checks: &[Value], required: &[&str]) -> &'static str {
    let mut result = "ok";
    for key in required {
        let state = checks
            .iter()
            .find(|x| x["key"] == *key)
            .and_then(|x| x["state"].as_str());
        match state {
            Some("blocked" | "alert") => return "blocked",
            Some("ok" | "skipped") => (),
            _ => result = "unknown",
        }
    }
    result
}

fn report(mut data: Value, checks: Vec<Value>, intent: &str) -> Value {
    let common = ["service", "identity", "domain", "jobs"];
    let mut caps = json!({"offlinePreview":"ok"});
    for (name, extra) in [("targets", &[][..]), ("collect", &["station", "media"][..])] {
        caps[name] = json!(outcome(&checks, &[common.as_slice(), extra].concat()));
    }
    caps["research"] = json!(outcome(
        &checks,
        &["service", "identity", "domain", "python"]
    ));
    let status = match caps[intent].as_str() {
        Some("ok") => "succeeded",
        Some("blocked") => "blocked",
        _ => "partial",
    };
    data["checks"] = json!(checks);
    data["capabilities"] = caps;
    data["intent"] = json!(intent);
    data["scope"] = json!("只读环境预检。未检查具体链接、材料或实时余额，未调用模型。");
    result(status, data)
}

fn inspect_local(intent: &str, checks: &mut Vec<Value>) {
    if intent == "research" {
        if python::interpreter(false).is_ok() {
            checks.push(check(
                "python",
                "本机研究",
                "ok",
                "当前助手完成研究，不调用站内模型",
            ));
        } else {
            checks.push(check(
                "python",
                "本机研究",
                "blocked",
                "需要 Python 3.10 或更高版本",
            ));
        }
        if python::interpreter(true).is_ok() {
            checks.push(check("excel", "表格导出", "ok", "表格环境就绪"));
        } else {
            checks.push(check(
                "excel",
                "表格导出",
                "warn",
                "请重新运行安装程序准备 openpyxl",
            ));
        }
    }
}
pub fn run(api: &Api, args: &Args, intent: &str) -> Result<Value> {
    let source = if args.server.is_some() {
        "--server"
    } else if std::env::var_os("LGI_SERVER").is_some() {
        "LGI_SERVER"
    } else {
        "default"
    };
    let mut data = json!({"clientVersion":env!("CARGO_PKG_VERSION"),"server":api.base,
        "serverSource":source,"domain":args.domain,"domainRef":null,"role":null,
        "migration":null,"contract":null});
    let mut checks = vec![];
    inspect_local(intent, &mut checks);
    let member = api.auth(&Auth::Status);
    let role = member
        .as_ref()
        .ok()
        .and_then(|v| v["member"]["role"].as_str());
    data["role"] = json!(role);
    match &member {
        Ok(_) | Err((3, _)) => checks.push(check("service", "服务", "ok", "收到身份接口响应")),
        _ => checks.push(check(
            "service",
            "服务",
            "unknown",
            "未取得有效响应，请核对服务地址和网络",
        )),
    }
    let research = role.is_some()
        && role != Some("admin")
        && api.get("/api/local/auth/cli").ok().is_some_and(|p| {
            p["researchDomains"].as_array().is_some_and(|ds| {
                ds.iter().any(|d| {
                    args.domain
                        .as_ref()
                        .is_none_or(|name| d["domainRef"] == *name || d["name"] == *name)
                })
            })
        });
    checks.push(match role {
        Some(_) if research => check("identity", "身份", "ok", "研究员"),
        Some("admin") => check("identity", "身份", "ok", "管理员"),
        Some(_) => check(
            "identity",
            "身份",
            "blocked",
            "账号已登录，当前范围未授予研究权限，可查询领域和发布记录",
        ),
        None if matches!(member, Err((3, _))) => check(
            "identity",
            "身份",
            "blocked",
            "未登录或无权访问，请对同一服务执行 lgi auth login",
        ),
        None => check("identity", "身份", "unknown", "未核实身份"),
    });
    if role != Some("admin") && !research {
        return Ok(report(data, checks, intent));
    }
    inspect_service(api, args, &mut data, &mut checks);
    if intent == "research" {
        let ok = api
            .get("/api/insights/domains")
            .is_ok_and(|v| v["domains"].is_array());
        checks.push(if ok {
            check(
                "insights",
                "洞察列表",
                "ok",
                "洞察服务可访问，详情以作品权限为准",
            )
        } else {
            check("insights", "洞察列表", "unknown", "无法确认洞察访问权限")
        });
    }
    inspect_workers(api, &mut data, &mut checks);
    Ok(report(data, checks, intent))
}

fn inspect_service(api: &Api, args: &Args, data: &mut Value, checks: &mut Vec<Value>) {
    let domain = args
        .domain
        .as_deref()
        .map(|name| api.domain(name))
        .transpose();
    let mut path = "/api/local/note-jobs/diagnostics".to_owned();
    if let Ok(Some(d)) = domain {
        data["domainRef"] = json!(d);
        path += &format!("?domainRef={d}");
    }
    let remote = api.get(&path);
    let info = remote.as_ref().unwrap_or(&Value::Null);
    data["signals"] = info["signals"].clone();
    data["migration"] = info["schema"]["version"].clone();
    data["contract"] = info["contract"].clone();
    checks.push(match domain {
        Ok(None) => check(
            "domain",
            "领域",
            "skipped",
            "未指定，仅检查环境；可加 --domain 核对领域",
        ),
        Err((2, reason)) => check("domain", "领域", "blocked", reason),
        Ok(Some(_)) if info["domainActive"] == true => {
            check("domain", "领域", "ok", "已有唯一匹配，领域已启用")
        }
        Ok(Some(_)) if info["domainActive"] == false => {
            check("domain", "领域", "blocked", "领域未启用")
        }
        _ => check("domain", "领域", "unknown", "未能确认领域状态"),
    });
    checks.push(match &remote {
        Ok(_) if info["contract"] == "note-jobs.v1" && info["schema"]["noteJobs"] == true => check(
            "jobs",
            "单篇服务",
            "ok",
            format!(
                "接口兼容，数据库 {}",
                data["migration"].as_str().unwrap_or("版本未知")
            ),
        ),
        Err((_, code)) if code == "diagnostics_not_found" => check(
            "jobs",
            "单篇服务",
            "blocked",
            "服务缺少诊断接口，请核对配套版本和 0289 迁移",
        ),
        Ok(_) if info["schema"]["noteJobs"] == false => check(
            "jobs",
            "单篇服务",
            "blocked",
            "缺少单篇任务表，请核对 0289 迁移",
        ),
        _ => check(
            "jobs",
            "单篇服务",
            "unknown",
            "未能核实单篇接口或数据库版本",
        ),
    });
}

fn inspect_workers(api: &Api, data: &mut Value, checks: &mut Vec<Value>) {
    let readiness = if data["role"] != "admin" {
        json!({"signals":data["signals"]})
    } else {
        api.get("/api/local/automation/readiness")
            .unwrap_or(Value::Null)
    };
    data["evaluatedAt"] = readiness["evaluatedAt"].clone();
    for (key, label, signal) in [
        ("station", "采集工位", "execution_stations"),
        ("media", "媒体队列", "media_processing"),
        ("executor", "AI 执行器", "ai_executor"),
    ] {
        let row = readiness["signals"]
            .as_array()
            .and_then(|rows| rows.iter().find(|x| x["key"] == signal))
            .unwrap_or(&Value::Null);
        let state = if key == "station" && row["evidence"]["acceptingStations"] == 0 {
            "blocked"
        } else {
            row["state"].as_str().unwrap_or("unknown")
        };
        let mut item = check(
            key,
            label,
            state,
            row["summary"].as_str().unwrap_or("未取得状态"),
        );
        item["evidence"] = row["evidence"].clone();
        checks.push(item);
    }
}

fn label(state: &Value) -> &'static str {
    match state.as_str() {
        Some("ok") => "通过",
        Some("skipped") => "跳过",
        Some("warn") => "注意",
        Some("alert" | "blocked") => "受阻",
        _ => "待核实",
    }
}

pub fn display(data: &Value) {
    println!(
        "lgi {}    {}  ({})",
        env!("CARGO_PKG_VERSION"),
        data["server"].as_str().unwrap_or_default(),
        data["serverSource"].as_str().unwrap_or_default()
    );
    if let Some(d) = data["domain"].as_str() {
        println!("领域  {d}");
    }
    for row in data["checks"].as_array().into_iter().flatten() {
        println!(
            "{}  {}  {}",
            label(&row["state"]),
            row["label"].as_str().unwrap_or_default(),
            row["summary"].as_str().unwrap_or_default()
        );
    }
    println!();
    for (name, title) in [
        ("offlinePreview", "离线识别"),
        ("targets", "目标登记"),
        ("collect", "单篇采集"),
        ("research", "助手研究"),
    ] {
        let mark = if data["intent"] == name { " ←" } else { "" };
        println!("{}  {title}{mark}", label(&data["capabilities"][name]));
    }
    println!("{}", data["scope"].as_str().unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ready() -> Vec<Value> {
        [
            "service", "identity", "domain", "jobs", "station", "media", "executor",
        ]
        .into_iter()
        .map(|key| check(key, key, "ok", ""))
        .collect()
    }
    #[test]
    fn collection_and_target_readiness_are_independent() {
        let mut checks = ready();
        assert_eq!(
            report(json!({}), checks.clone(), "collect")["status"],
            "succeeded"
        );
        checks.retain(|row| row["key"] != "station");
        let report = report(json!({}), checks, "collect");
        assert_eq!(report["status"], "partial");
        assert_eq!(
            report["data"]["capabilities"],
            json!({"offlinePreview":"ok","targets":"ok","collect":"unknown","research":"unknown"})
        );
    }
}
