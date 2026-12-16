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
    for (name, extra) in [
        ("targets", &[][..]),
        ("collect", &["station", "media"][..]),
        ("l1", &["executor", "model"][..]),
        ("research", &["station", "media", "executor", "model"][..]),
    ] {
        caps[name] = json!(outcome(&checks, &[common.as_slice(), extra].concat()));
    }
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

fn model_check(gaps: &Value) -> Value {
    let Some(codes) = gaps.as_array() else {
        return check("model", "L1 配置", "unknown", "未取得模型配置检查结果");
    };
    if codes.is_empty() {
        return check("model", "L1 配置", "ok", "任务配置和材料授权通过");
    }
    let reasons = codes
        .iter()
        .filter_map(Value::as_str)
        .map(|code| match code {
            "model_connection_billing_paused" => "计费暂停，请核实账户后在模型设置中测试连接",
            "task_not_configured" | "model_configuration_unqualified" => "请配置内容理解模型",
            "current_model_not_probed" => "当前模型尚未通过可用性测试",
            "egress_not_approved" => "尚未批准向该模型发送笔记材料",
            "global_off" | "executor_off" | "task_content_understanding_off" => {
                "AI 或内容理解开关已关闭"
            }
            "connection_disabled" => "模型连接已停用",
            "daily_budget_unconfigured" => "未配置每日预算",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("，");
    check("model", "L1 配置", "blocked", reasons)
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
        "migration":null,"contract":null,"l1Gaps":null});
    let mut checks = vec![];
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
            "账号已登录，当前范围未授予研究权限，可查询领域、选题和发布记录",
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
    inspect_workers(api, &mut data, &mut checks);
    checks.push(model_check(&data["l1Gaps"]));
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
    data["l1Gaps"] = info["l1Gaps"].clone();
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
        ("l1", "已有作品 L1"),
        ("research", "新采集并做 L1"),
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
    fn billing_pause_only_blocks_model_operations() {
        let mut checks = ready();
        checks.push(model_check(&json!(["model_connection_billing_paused"])));
        let r = report(json!({}), checks.clone(), "collect");
        assert_eq!(r["status"], "succeeded");
        assert_eq!(
            r["data"]["capabilities"],
            json!({"offlinePreview":"ok","targets":"ok","collect":"ok","research":"blocked","l1":"blocked"})
        );
        assert_eq!(report(json!({}), checks, "research")["status"], "blocked");
    }
    #[test]
    fn incomplete_signals_never_pass_research() {
        let mut checks = ready();
        checks.push(model_check(&Value::Null));
        assert_eq!(report(json!({}), checks, "research")["status"], "partial");
        let r = report(
            json!({}),
            vec![check("identity", "身份", "blocked", "")],
            "targets",
        );
        assert_eq!(r["status"], "blocked");
        assert_eq!(r["data"]["capabilities"]["offlinePreview"], "ok");
    }
    #[test]
    fn missing_station_does_not_block_existing_work() {
        let mut checks = ready();
        checks.retain(|x| x["key"] != "station");
        checks.push(model_check(&json!([])));
        let r = report(json!({}), checks, "l1");
        assert_eq!(r["status"], "succeeded");
        assert_eq!(r["data"]["capabilities"]["collect"], "unknown");
    }
}
