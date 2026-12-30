//! Only read from Intelligence. The user's assistant supplies the answers.
use super::*;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

macro_rules! method {
    ($name:literal) => {
        include_str!(concat!(
            "../../../crates/intelligence/src/ai_foundation/content_understanding/frozen_r21/",
            $name,
            ".md"
        ))
    };
}

fn instructions(method: &str) -> Value {
    let prompt = match method {
        "l1" => method!("l1"),
        "comments" => method!("comment"),
        "signals" => method!("discovery"),
        _ => {
            include_str!("../../../crates/intelligence/src/insights/research/work_lane/method.txt")
        }
    };
    let shape = match method {
        "l1" => {
            json!({"mainTopicUnitId":"u1","summary":{"text":"仅概括有证据的单元","evidenceRefs":["e1"]},"knowledgeUnits":[{"id":"u1","unitType":"discussion","statement":"一句可核查陈述","assertionKind":"作者主张","evidenceRefs":["e1"]}],"evidenceCandidates":[{"id":"e1","citationId":"s1","quote":"唯一连续原文"}],"limits":["没有提供原图"]})
        }
        "tasks" => {
            json!({"outcome":"tasks / no_new / hold","reason":"依据或缺口","tasks":[{"disposition":"propose / hold","match_id":null,"frame":{"reader":"读者","scene":"场景","decision":"待决定的问题","answer_scope":"可回答范围"},"citations":[{"id":"body","quote":"唯一正文原句"}],"reason":"理由","next_action":"下一步","editorial_use":"编辑动作","limits":["边界"],"next_check":null}]})
        }
        "comments" => {
            json!({"targets":[{"targetKey":"s1","outcome":"signals / needs_context / no_signal","reason":null,"reasonCode":null,"signals":[{"kind":"question","statement":"命题","evidence":"唯一原话","problem":null}]}],"newProblems":[]})
        }
        _ => {
            json!({"observations":[{"materialKey":"s1","quote":"唯一原话","task":{"actor":"主体","situation":"处境","decision":"决定","nextAction":"行动","answerBoundary":"边界"},"editorialUse":"动作","limits":["边界"]}]})
        }
    };
    json!({"method":method,"system":method!("system"),"prompt":prompt,"draftProtocol":"按作品独立回答，resultSchema 为本机答卷单项格式示例。枚举只选一项。任务未提供已有题目，不得归入已有题。未提供原图，已有图片识读仅作为文字材料。外层为 {packetId, answers:[{workRef,result}]}。不要返回推理过程。","resultSchema":shape,"imageInventory":[],"imageReadingBudget":0})
}

pub fn update(args: &Args) -> Result<Value> {
    let base = args
        .server
        .clone()
        .or_else(|| std::env::var("LGI_SERVER").ok())
        .unwrap_or_else(|| "https://intelligence.lingganboom.fun".into());
    let origin = url::Url::parse(&base).map_err(|_| bad("无效服务地址"))?;
    if origin.scheme() != "https" && !matches!(origin.host_str(), Some("localhost" | "127.0.0.1")) {
        return Err(bad("远程服务需要 HTTPS"));
    }
    let path = format!("{}/cli/install.sh", origin.origin().ascii_serialization());
    let script = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .and_then(|c| c.get(&path).send()?.error_for_status()?.text())
        .map_err(|_| (8, "未取得正式版本".into()))?;
    let latest = script
        .lines()
        .find_map(|s| s.strip_prefix("# lgi-version: "))
        .ok_or((8, "安装包未声明版本".into()))?;
    let version = |s: &str| {
        s.split('.')
            .map(str::parse::<u32>)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| bad("版本格式异常"))
    };
    let local = env!("CARGO_PKG_VERSION");
    let available = version(latest)? > version(local)?;
    Ok(result(
        "succeeded",
        json!({"installed":local,"latest":latest,"updateAvailable":available,"installer":path,"next":if available{"请按团队手册更新并重启助手"}else{"无需升级"}}),
    ))
}

pub fn discovery(args: &Args, cmd: &Discovery) -> Result<Value> {
    let api = Api::new(args)?;
    let base = "/api/insights/discovery/notes";
    let path = match cmd {
        Discovery::List {
            page,
            query,
            from,
            to,
            state,
            sort,
        } => {
            let profile = api.get("/api/local/auth/cli")?;
            let fallback = team::current(&api, &profile);
            let d = api.domain(
                args.domain
                    .as_deref()
                    .or(fallback.as_deref())
                    .ok_or_else(|| bad("请指定 --domain"))?,
            )?;
            let mut url = format!(
                "{base}?domain_ref={d}&source_kind=external_material&scope=current&featured=false&limit={}&sort={sort}",
                page.limit
            );
            for (key, value) in [
                ("q", query),
                ("cursor", &page.cursor),
                ("from", from),
                ("to", to),
                ("study_state", state),
            ] {
                if let Some(v) = value {
                    url += &format!("&{key}={}", enc(v))
                }
            }
            url
        }
        Discovery::Brief {
            profile,
            evaluation,
        } => format!(
            "{base}/{profile}/research{}",
            evaluation
                .map(|id| format!("?evaluation_ref={id}"))
                .unwrap_or_default()
        ),
        Discovery::Evidence {
            profile,
            evidence,
            revision,
        } => format!(
            "{base}/{profile}/research/evidence/{evidence}?brief_revision={}",
            enc(revision)
        ),
    };
    Ok(result("succeeded", api.get(&path)?))
}

fn load(path: &Path) -> Result<Value> {
    serde_json::from_slice(&std::fs::read(path).map_err(|_| bad("无法读取研究文件"))?)
        .map_err(|_| bad("需要完整的研究 JSON"))
}
fn save(path: &Path, v: &Value) -> Result<()> {
    if path.extension().is_none_or(|x| x != "json") {
        return Err(bad("请指定 .json 文件"));
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
        .and_then(|mut f| f.write_all(v.to_string().as_bytes()))
        .map_err(|_| bad("请使用未占用且可写的 JSON 路径"))
}
fn engine(input: Value) -> Result<Value> {
    let mut child = Command::new(python::interpreter(false)?)
        .args(["-B", "-c", include_str!("agent.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| bad("无法启动本机研究校验"))?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .map_err(|_| bad("无法传入材料"))?;
    let output = child
        .wait_with_output()
        .map_err(|_| bad("读取校验结果失败"))?;
    let v: Value = serde_json::from_slice(&output.stdout).map_err(|_| bad("本机研究处理失败"))?;
    if let Some(msg) = v["error"].as_str() {
        return Err(bad(msg));
    }
    Ok(v)
}

pub fn run(args: &Args, cmd: &Research) -> Result<Value> {
    match cmd {
        Research::Prompt { method } => Ok(result("succeeded", instructions(method))),
        Research::Prepare {
            selection,
            method,
            fresh,
            comment_limit,
            reuse,
        } => {
            let comments =
                matches!(method.as_str(), "comments" | "signals").then_some(*comment_limit);
            let data = batch::for_assistant(
                &Api::new(args)?,
                args.domain.as_deref(),
                selection,
                !fresh && method == "l1",
                comments,
            )?;
            let packet = engine(
                json!({"selection":data,"instructions":instructions(method),"reuse":reuse.as_deref().map(load).transpose()?}),
            )?;
            save(&selection.out, &packet)?;
            Ok(result(
                "preview",
                json!({"out":selection.out,"packetId":packet["packetId"],"method":method,"counts":packet["counts"],"next":"当前助手按研究包提示词填写答卷，未提交站内模型"}),
            ))
        }
        Research::Status { packet, answers }
        | Research::Finish {
            packet, answers, ..
        } => {
            let p = load(packet)?;
            if args
                .domain
                .as_ref()
                .is_some_and(|d| p["domain"] != *d && p["owner"]["domainRef"] != *d)
            {
                return Err(bad("研究包与指定领域不符"));
            }
            let report =
                engine(json!({"packet":p,"answers":answers.as_deref().map(load).transpose()?}))?;
            if let Research::Finish { out, excel, .. } = cmd {
                if let Some(file) = excel
                    && (file.exists() || file.extension().is_none_or(|x| x != "xlsx"))
                {
                    return Err(bad("请指定新 .xlsx 文件"));
                }
                save(out, &report)?;
                if let Some(file) = excel {
                    batch::report::workbook(file, &report["data"])?;
                }
            }
            Ok(result(
                report["status"].as_str().unwrap_or("unknown"),
                json!({"counts":report["data"]["counts"],"remaining":report["data"]["remaining"],"issues":report["data"]["issues"],"method":report["data"]["method"],"packetId":p["packetId"]}),
            ))
        }
    }
}
