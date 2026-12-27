mod args;
mod batch;
mod client;
mod doctor;
mod input;
mod insights;
mod keywords;
mod patrol;
mod python;
mod read;
mod skills;
mod team;
use args::*;
use clap::{CommandFactory, FromArgMatches};
use client::{Api, enc, id};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;

type Result<T> = std::result::Result<T, (u8, String)>;
fn bad(s: &str) -> (u8, String) {
    (2, s.into())
}
fn result(status: &str, data: Value) -> Value {
    json!({"status":status,"data":data})
}
fn main() -> std::process::ExitCode {
    let json_mode = std::env::args().any(|a| a == "--json");
    let mut name = String::new();
    let res = parse(&mut name).and_then(team::dispatch);
    let mut v = match res {
        Ok(v) => v,
        Err((code, message)) => result(
            match code {
                2 => "invalid",
                3 => "forbidden",
                4 => "blocked",
                5 => "failed",
                6 => "partial",
                7 => "waiting",
                _ => "unknown",
            },
            json!({"message":message}),
        ),
    };
    if v["status"].is_null() {
        v = result("unknown", json!({"message":"任务回执缺少状态"}))
    }
    v["command"] = json!(name);
    v["schemaVersion"] = json!("lgi.v1");
    if !v["data"]["message"].is_null() && v["status"] != "succeeded" && v["gaps"].is_null() {
        v["gaps"] = json!([{"code":v["data"]["message"]}]);
    }
    let exit = match v["status"].as_str() {
        Some("preview" | "accepted" | "succeeded") => 0,
        Some("invalid") => 2,
        Some("forbidden" | "unauthorized") => 3,
        Some("blocked") => 4,
        Some("failed") => 5,
        Some("partial") => 6,
        Some("waiting") => 7,
        _ => 8,
    };
    if json_mode {
        println!("{v}")
    } else {
        display(&v)
    }
    std::process::ExitCode::from(exit)
}
fn display(v: &Value) {
    if v["data"]["sampleId"].is_string() {
        return insights::display(v);
    }
    if v["data"]["researchDomains"].is_array() {
        team::display_account(v);
        return;
    }
    if v["data"]["counts"].is_object()
        && v["command"]
            .as_str()
            .is_some_and(|s| s.starts_with("batch "))
    {
        return batch::display(v);
    }
    if v["command"] == "doctor" && v["data"]["checks"].is_array() {
        return doctor::display(&v["data"]);
    }
    if let Some(text) = v["data"].as_str() {
        println!("{text}");
        return;
    }
    let v = if v["command"] == "jobs show" && v["data"]["status"].is_string() {
        &v["data"]
    } else {
        v
    };
    let state = match v["status"].as_str() {
        Some("succeeded") => "已完成",
        Some("preview") => "预览，未执行",
        Some("accepted") => "已受理，等待执行",
        Some("waiting") => "仍在进行",
        Some("partial") => "部分完成",
        Some("blocked") => "受阻",
        Some("failed") => "执行失败",
        Some("invalid") => "输入无效",
        Some("forbidden") => "请检查登录和权限",
        _ => "结果待确认",
    };
    println!("{state}");
    if let Some(job) = v["jobRef"].as_str() {
        println!("任务  {job}")
    }
    if let Some(t) = v["data"]["title"].as_str() {
        println!("作品  {t}")
    }
    if let Some(t) = v["data"]["l1"]["summary"].as_str() {
        println!("摘要  {t}")
    }
    let no_transcript = v["data"]["readiness"]["gaps"]
        .as_array()
        .is_some_and(|items| {
            items
                .iter()
                .any(|item| item["code"] == "video_transcript_unavailable")
        });
    if no_transcript {
        println!("建议  原文和媒体已保留。视频没有有效口播，无法生成整篇内容理解。");
    } else if let Some(t) = v["next"]["message"].as_str() {
        println!("建议  {t}")
    }
    if let Some(gaps) = v["gaps"].as_array() {
        for gap in gaps {
            if gap["code"] == "l1_not_ready" {
                println!("缺口  内容理解的条件尚未满足");
            } else {
                println!("缺口  {gap}")
            }
        }
    }
    let data = &v["data"];
    if let Some(msg) = data["message"].as_str() {
        println!("{msg}");
        return;
    }
    if v["jobRef"].is_string() {
        display_job(data);
        return;
    }
    if data["targetRef"].is_string() && data["targetOutcome"].is_string() {
        println!("观察目标  {}  {}", data["identity"], data["targetRef"]);
        println!(
            "领域角色  {}    巡检  {}",
            if data["role"] == "reference" {
                "参照"
            } else {
                "主研究"
            },
            match data["monitoring"].as_bool() {
                Some(true) => "开启",
                Some(false) => "未开启",
                None => "未知",
            }
        );
        return;
    }
    println!("{}", serde_json::to_string_pretty(data).unwrap())
}
// Global flags may precede either command. A value such as "--domain jobs"
// must not be mistaken for the jobs command itself.
fn skip_globals(argv: &[std::ffi::OsString], mut index: usize) -> usize {
    while let Some(arg) = argv.get(index).and_then(|arg| arg.to_str()) {
        index += match arg {
            "--json" => 1,
            "--domain" | "--server" => 2,
            _ if arg.starts_with("--domain=") || arg.starts_with("--server=") => 1,
            _ => break,
        };
    }
    index
}

fn parse(name: &mut String) -> Result<Args> {
    let mut argv: Vec<_> = std::env::args_os().collect();
    let command = skip_globals(&argv, 1);
    if argv.get(command).is_some_and(|arg| arg == "jobs") {
        let next = skip_globals(&argv, command + 1);
        if next == argv.len()
            || argv
                .get(next)
                .and_then(|arg| arg.to_str())
                .is_some_and(|arg| arg == "--limit" || arg.starts_with("--limit="))
        {
            argv.insert(command + 1, "list".into());
        }
    }
    let mut m = Args::command().try_get_matches_from(argv).map_err(|e| {
        if !e.use_stderr() {
            e.exit()
        }
        bad(&e.to_string())
    })?;
    let mut at = &m;
    while let Some((part, sub)) = at.subcommand() {
        if !name.is_empty() {
            name.push(' ')
        }
        name.push_str(part);
        at = sub
    }
    Args::from_arg_matches_mut(&mut m).map_err(|e| bad(&e.to_string()))
}
fn capabilities(filter: &Option<String>) -> Result<Value> {
    let mut list = vec![];
    for group in Args::command().get_subcommands() {
        for leaf in group
            .get_subcommands()
            .chain((!group.has_subcommands()).then_some(group))
        {
            let name = if group.has_subcommands() {
                format!("{} {}", group.get_name(), leaf.get_name())
            } else {
                group.get_name().into()
            };
            if filter.as_ref().is_some_and(|f| *f != name) {
                continue;
            }
            let effect = match name.as_str() {
                "research" | "collect" | "works collect" | "keywords collect"
                | "keywords archive" => "external_capture",
                "l1 run" | "batch submit" => "model",
                "batch plan" | "batch status" | "batch report" | "insights prepare"
                | "insights build" => "local_file",
                "jobs resume" => "resume",
                "watch" | "targets add" | "patrol enable" | "patrol pause" | "patrol resume" => {
                    "write"
                }
                "login" | "auth login" | "auth logout" => "session",
                "use" | "setup" => "configuration",
                _ => "read",
            };
            let role = match group.get_name() {
                "insights" if name == "insights build" => "public",
                "insights" => "researcher",
                "whoami" | "use" | "domains" | "ops" => "member",
                "setup" | "login" | "auth" | "capabilities" | "doctor" => "public",
                "works" if name == "works find" => "admin",
                "keywords" if name != "keywords archive" => "researcher",
                "targets" if name == "targets show" => "admin",
                "targets" | "research" | "watch" | "collect" | "result" | "jobs" | "works"
                | "batch" | "l1" | "search" | "comments" => "researcher",
                _ => "admin",
            };
            let options: Vec<_> = leaf
                .get_arguments()
                .filter_map(|arg| arg.get_long())
                .collect();
            let mut help = leaf.clone();
            let usage = help.render_long_help().to_string();
            list.push(json!({"command":name,"role":role,"options":options,"globalOptions":["domain","server","json"],"effect":effect,"help":usage,"requiresApply":matches!(effect,"write"|"external_capture"|"resume"|"model"),"mayInvokeModel":matches!(effect,"external_capture"|"resume"|"model")}))
        }
    }
    if list.is_empty() {
        return Err(bad("未知命令"));
    }
    Ok(result(
        "succeeded",
        json!({"commands":list,"scope":"本机 CLI，实际权限以服务端为准"}),
    ))
}
const JOBS: &str = "/api/local/note-jobs";
fn wait(api: &Api, job: Uuid, seconds: u64) -> Result<Value> {
    let start = Instant::now();
    let mut last = Value::Null;
    loop {
        let mut v = api.get(&format!("{JOBS}/{job}"))?;
        if v["jobRef"] != job.to_string() {
            return Err((8, "任务编号不一致".into()));
        }
        if !matches!(v["status"].as_str(), Some("accepted" | "waiting")) {
            return Ok(v);
        }
        if last != v["data"]["stage"] {
            last = v["data"]["stage"].clone();
            let stage = match last.as_str() {
                Some("prepare") => "正在核对输入",
                Some("collection") => "等待采集交付",
                Some("materials") => "正在核对媒体",
                Some("transcription") => "等待视频转录",
                Some("l1") => "正在处理内容理解",
                _ => "等待任务进展",
            };
            eprintln!("任务 {job}  {stage}")
        }
        if start.elapsed().as_secs() >= seconds {
            v["status"] = json!("waiting");
            return Ok(v);
        }
        std::thread::sleep(
            Duration::from_secs(3)
                .min(Duration::from_secs(seconds).saturating_sub(start.elapsed())),
        )
    }
}
fn submit(api: &Api, url: String, mut body: Value, sub: &Submit) -> Result<Value> {
    if !sub.mode.apply {
        return Ok(result("preview", body));
    }
    let seconds = input::seconds(&sub.timeout)?;
    let key = sub.mode.request_id.unwrap_or_else(Uuid::new_v4);
    eprintln!("请求编号  {key}");
    body["requestId"] = json!(key);
    let v = api.post(&url, body)?;
    if sub.wait && matches!(v["status"].as_str(), Some("waiting" | "accepted")) {
        wait(api, id(&v["jobRef"])?, seconds)
    } else {
        Ok(v)
    }
}
fn execute(args: &Args) -> Result<Value> {
    if let Cmd::Capabilities { command } = &args.cmd {
        return capabilities(command);
    }
    if let Cmd::Doctor { intent } = &args.cmd {
        return doctor::run(&Api::new(args)?, args, intent);
    }
    let input = input::collect_input(&args.cmd)?;
    if let Cmd::Works(Works::Collect { submit, .. }) = &args.cmd
        && !submit.mode.apply
        && args.server.is_none()
        && std::env::var_os("LGI_SERVER").is_none()
        && std::env::var_os("LGI_SESSION").is_none()
    {
        let mut v = input.unwrap();
        if let Some(link) = v["link"].as_str() {
            v["link"] = json!(link.split(['?', '#']).next())
        }
        v["domain"] = json!(args.domain.as_deref().ok_or_else(|| bad("需要 --domain"))?);
        v["scope"] = json!("离线识别，未核验领域、定位或材料。指定 --server 可联机预检。");
        v["workLimit"] = json!(1);
        v["commentMode"] = json!("none");
        v["mayIncurCost"] = if v["l1"] == true {
            json!(true)
        } else {
            Value::Null
        };
        return Ok(result("preview", v));
    }
    let api = Api::new(args)?;
    if let Cmd::Auth(a) = &args.cmd {
        return Ok(result("succeeded", api.auth(a)?));
    }
    if let Cmd::Batch(cmd) = &args.cmd {
        return batch::dispatch(&api, args.domain.as_deref(), cmd);
    }
    let member = api.auth(&Auth::Status)?;
    if member["member"]["role"] != "admin"
        && matches!(
            args.cmd,
            Cmd::Keywords(Keywords::Archive { .. } | Keywords::Receipt { archive: true, .. })
                | Cmd::Works(Works::Find { .. })
                | Cmd::Patrol(_)
                | Cmd::System(_)
                | Cmd::Targets(Targets::Show { .. })
        )
    {
        return Err((3, "需要管理员权限".into()));
    }
    let fallback = team::current(&api, &member);
    let folder = match &args.cmd {
        Cmd::Domains(_) => {
            return Ok(result("succeeded", api.domains()?));
        }
        Cmd::Jobs(Jobs::Wait { job, timeout }) => {
            return wait(&api, *job, input::seconds(timeout)?);
        }
        Cmd::Jobs(Jobs::Show { job: Some(job), .. }) => {
            return Ok(result("succeeded", api.get(&format!("{JOBS}/{job}"))?));
        }
        Cmd::Jobs(Jobs::Resume {
            job,
            stdin,
            submit: sub,
        }) => {
            let url = if *stdin {
                Some(input::extract(&input::stdin()?)?)
            } else {
                None
            };
            if !sub.mode.apply {
                return Ok(result("preview", api.get(&format!("{JOBS}/{job}"))?));
            }
            return submit(
                &api,
                format!("{JOBS}/{job}/resume"),
                json!({"link":url.as_ref().map(|u|u.as_str())}),
                sub,
            );
        }
        _ => args
            .domain
            .as_deref()
            .or(fallback.as_deref())
            .ok_or_else(|| bad("请指定 --domain 或执行 lgi use 领域名"))?,
    };
    if folder == "all" && matches!(args.cmd, Cmd::Ops(_)) {
        return read::run(&api, Uuid::nil(), &args.cmd);
    }
    let d = api.domain(folder)?;
    if let Cmd::Keywords(k) = &args.cmd {
        let mut v = keywords::run(&api, d, k, member["member"]["role"] == "admin")?;
        v["domainRef"] = json!(d);
        return Ok(v);
    }
    scoped(&api, d, &args.cmd, input)
}
fn scoped(api: &Api, d: Uuid, cmd: &Cmd, input: Option<Value>) -> Result<Value> {
    let mut v = match cmd {
        Cmd::Works(Works::Collect { submit: sub, .. }) => {
            let mut b = input.unwrap();
            b["domainRef"] = json!(d);
            if !sub.mode.apply {
                result("preview", api.post(&format!("{JOBS}/preview"), b)?)
            } else {
                submit(api, JOBS.into(), b, sub)?
            }
        }
        Cmd::L1(L1::Run { work, submit: sub }) => {
            if !sub.mode.apply {
                result("preview", read::preview(api, d, *work)?)
            } else {
                submit(
                    api,
                    JOBS.into(),
                    json!({"domainRef":d,"workRef":work,"l1":true,"researchOnly":true}),
                    sub,
                )?
            }
        }
        Cmd::Targets(Targets::Add {
            creator,
            keyword,
            mode,
        }) => {
            let key = mode.request_id.unwrap_or_else(Uuid::new_v4);
            if mode.apply {
                eprintln!("请求编号  {key}")
            }
            let creator = creator
                .as_deref()
                .map(|s| {
                    if s.contains("://") {
                        input::single_link(s).map(|u| u.to_string())
                    } else {
                        Ok(s.to_owned())
                    }
                })
                .transpose()?;
            let b = json!({"domainRef":d,"creator":creator,"keyword":keyword,"requestId":key});
            let suffix = if mode.apply { "" } else { "/preview" };
            result(
                if mode.apply { "succeeded" } else { "preview" },
                api.post(&format!("/api/collection/targets{suffix}"), b)?,
            )
        }
        Cmd::Result => {
            let jobs = api.get(&format!("{JOBS}?domainRef={d}&limit=1"))?;
            let job = jobs["items"][0]["jobRef"]
                .as_str()
                .ok_or_else(|| bad("当前领域暂无可读取的单篇任务"))?;
            api.get(&format!("{JOBS}/{job}"))?
        }
        Cmd::Patrol(p) => patrol::run(api, d, p)?,
        _ => read::run(api, d, cmd)?,
    };
    v["domainRef"] = json!(d);
    Ok(v)
}

fn display_job(data: &Value) {
    for (label, key) in [
        ("采集", "collection"),
        ("作者登记", "target"),
        ("内容理解", "l1"),
    ] {
        if let Some(s) = data[key]["state"].as_str() {
            let text = match s {
                "not_requested" => "未请求",
                "pending" | "waiting" => "等待中",
                "prepared" => "预检通过",
                "running" => "进行中",
                "succeeded" => "已完成",
                "reused" => "已复用",
                "blocked" => "受阻",
                "failed" => "失败",
                _ => "结果待确认",
            };
            println!("{label}  {text}");
        }
    }
    for (label, val) in [
        ("作品编号", &data["workRef"]),
        ("作者目标", &data["target"]["targetRef"]),
        ("研究请求", &data["l1"]["requestRef"]),
        ("采集任务", &data["collection"]["runRef"]),
        ("材料范围", &data["readiness"]["scopeNote"]),
    ] {
        if let Some(s) = val.as_str() {
            println!("{label}  {s}")
        }
    }
    if let Some(m) = data["media"].as_object() {
        println!(
            "图片可读  {} / {}",
            m["readableImages"], m["observedImages"]
        )
    }
    for r in [
        &data["l1"]["reasons"],
        &data["collection"]["reason"],
        &data["readiness"]["gaps"],
    ] {
        if let Some(items) = r.as_array() {
            for item in items {
                if let Some(message) = item["message"].as_str().or_else(|| item.as_str()) {
                    let message = match message {
                        "materials_not_ready" => "当前材料不满足研究要求",
                        "current_model_not_probed" => "当前模型尚未通过连通性测试",
                        "model_connection_billing_paused" => "模型连接因计费问题已暂停",
                        other => other,
                    };
                    println!("说明  {message}");
                } else {
                    println!("说明  {item}");
                }
            }
        } else if !r.is_null() {
            println!("说明  {r}")
        }
    }
    if let Some(ev) = data["l1"]["evidence"].as_array() {
        for e in ev.iter().take(3) {
            if let Some(q) = e["quote"].as_str() {
                println!("依据  {q}")
            }
        }
    }
}
