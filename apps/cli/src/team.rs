use super::*;
use std::{fs, io::IsTerminal, path::PathBuf};

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| bad("未找到用户目录"))
}
fn defaults(api: &Api, profile: &Value) -> Result<PathBuf> {
    let member = id(&profile["member"]["ref"])?;
    use sha2::{Digest, Sha256};
    Ok(home()?
        .join(".config/lgi")
        .join(hex::encode(Sha256::digest(&api.base)))
        .join(member.to_string()))
}
pub fn current(api: &Api, profile: &Value) -> Option<String> {
    let value = fs::read_to_string(defaults(api, profile).ok()?).ok()?;
    Uuid::parse_str(value.trim()).ok().map(|d| d.to_string())
}
fn who(api: &Api) -> Result<Value> {
    let mut data = api.get("/api/local/auth/cli")?;
    data["defaultDomainRef"] = json!(current(api, &data));
    data["server"] = json!(api.base);
    Ok(result("succeeded", data))
}

pub fn dispatch(args: Args) -> Result<Value> {
    match &args.cmd {
        Cmd::Setup {
            skip_login,
            no_open,
        } => {
            let skills = skills::install(home()?)?;
            eprintln!("技能已安装，请重新打开智能助手。");
            if *skip_login {
                return Ok(result("succeeded", json!({"skills":skills})));
            }
            let api = Api::new(&args)?;
            if matches!(api.auth(&Auth::Status), Err((3, _))) {
                api.browser(*no_open)?;
            }
            let mut v = who(&Api::new(&args)?)?;
            v["data"]["skills"] = json!(skills);
            Ok(v)
        }
        Cmd::Login { no_open } => {
            Api::new(&args)?.browser(*no_open)?;
            who(&Api::new(&args)?)
        }
        Cmd::Whoami => who(&Api::new(&args)?),
        Cmd::Research(cmd) => agent::run(&args, cmd),
        Cmd::Discovery(cmd) => agent::discovery(&args, cmd),
        Cmd::Update => agent::update(&args),
        Cmd::Insights(cmd) => insights::run(&args, cmd),
        Cmd::Use { domain_name } => {
            let api = Api::new(&args)?;
            let member = api.auth(&Auth::Status)?;
            let d = api.domain(domain_name)?;
            let path = defaults(&api, &member)?;
            fs::create_dir_all(path.parent().unwrap())
                .and_then(|()| fs::write(path, d.to_string()))
                .map_err(|_| bad("默认领域写入失败"))?;
            Ok(result(
                "succeeded",
                json!({"defaultDomain":domain_name,"domainRef":d}),
            ))
        }
        Cmd::Collect(_) | Cmd::Watch { .. } => shortcut(args),
        Cmd::Doctor { .. } if args.domain.is_none() => {
            let api = Api::new(&args)?;
            let mut opts = args;
            opts.domain = api.auth(&Auth::Status).ok().and_then(|m| current(&api, &m));
            execute(&opts)
        }
        _ => execute(&args),
    }
}

fn clipboard() -> Result<String> {
    let output = std::process::Command::new("pbpaste")
        .output()
        .map_err(|_| bad("无法读取剪贴板，请用 --stdin"))?;
    String::from_utf8(output.stdout).map_err(|_| bad("剪贴板中没有可用的文字"))
}
fn shortcut(args: Args) -> Result<Value> {
    let interactive = !args.json && std::io::stdin().is_terminal();
    let api = Api::new(&args)?;
    let member = api.auth(&Auth::Status)?;
    let domain = args
        .domain
        .or_else(|| current(&api, &member))
        .ok_or_else(|| bad("请先用 lgi use 领域名 选择默认领域，或指定 --domain"))?;
    let d = api.domain(&domain)?;
    let mut cmd = match args.cmd {
        Cmd::Watch {
            creator,
            keyword,
            mode,
        } => Cmd::Targets(Targets::Add {
            creator,
            keyword,
            mode,
        }),
        Cmd::Collect(q) => {
            let link = if q.clipboard {
                Some(clipboard()?)
            } else if q.stdin {
                Some(input::stdin()?)
            } else {
                q.link
            };
            Cmd::Works(Works::Collect {
                link,
                stdin: false,
                work: None,
                refresh: false,
                add_author: q.add_author,
                submit: q.submit,
            })
        }
        _ => unreachable!(),
    };
    let input = input::collect_input(&cmd)?;
    let mode = match &mut cmd {
        Cmd::Works(Works::Collect { submit, .. }) => {
            submit.wait = true;
            &mut submit.mode
        }
        Cmd::Targets(Targets::Add { mode, .. }) => mode,
        _ => unreachable!(),
    };
    let prompt = interactive && !mode.apply && !mode.dry_run;
    let mut out = scoped(&api, d, &cmd, input.clone())?;
    if prompt && out["status"] == "preview" {
        display(&out);
        eprintln!("领域 {domain} · 仅本次操作。确认提交？输入 y 后回车，其他输入保留预览。");
        let mut answer = String::new();
        std::io::stdin()
            .read_line(&mut answer)
            .map_err(|_| bad("未确认操作"))?;
        if answer.trim().eq_ignore_ascii_case("y") {
            match &mut cmd {
                Cmd::Works(Works::Collect { submit, .. }) => submit.mode.apply = true,
                Cmd::Targets(Targets::Add { mode, .. }) => mode.apply = true,
                _ => unreachable!(),
            }
            out = scoped(&api, d, &cmd, input)?;
        }
    }
    Ok(out)
}

pub fn display_account(v: &Value) {
    let data = &v["data"];
    let domains = data["researchDomains"].as_array().unwrap();
    println!(
        "已登录  {}  ·  {}",
        data["member"]["displayName"].as_str().unwrap_or("未知"),
        if data["member"]["role"] == "admin" {
            "管理员"
        } else if domains.is_empty() {
            "团队成员"
        } else {
            "研究员"
        }
    );
    for d in domains {
        println!(
            "可研究  {}{}{}",
            d["name"].as_str().unwrap_or("未命名"),
            if d["domainRef"] == data["defaultDomainRef"] {
                "（默认）"
            } else {
                ""
            },
            if d["keywordBatch"] == true {
                " · 可按关键词批量采集"
            } else {
                ""
            }
        )
    }
    if data["defaultDomainRef"].is_null() {
        println!("使用 lgi domains list 查看领域，运行 lgi use 领域名 设置默认领域。")
    } else {
        println!("默认领域  {}", data["defaultDomainRef"])
    }
}
