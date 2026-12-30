//! Research retrieval uses the original plan's access checks. Semantic coding and export
//! operate on a local snapshot and never enqueue work or write to the topic library.
use super::*;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn load(path: &Path) -> Result<Value> {
    let bytes = fs::read(path).map_err(|_| bad("无法读取输入文件"))?;
    serde_json::from_slice(&bytes).map_err(|_| bad("需要完整的 JSON 文件"))
}

pub fn run(args: &Args, cmd: &Insights) -> Result<Value> {
    let (out, ext) = match cmd {
        Insights::Prepare { out, .. } => (Some(out), "json"),
        Insights::Build { out, .. } => (out.as_ref(), "xlsx"),
    };
    if let Some(path) = out
        && (path.exists()
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext)))
    {
        return Err(bad(&format!("请使用尚不存在的 .{ext} 文件")));
    }
    let excel = ext == "xlsx" && out.is_some();
    let python = python::interpreter(excel)?;
    let input = match cmd {
        Insights::Prepare {
            source,
            from_report,
            ..
        } => {
            let envelope = if *from_report {
                let v = load(source)?;
                if !matches!(
                    v["command"].as_str(),
                    Some("batch report" | "research finish")
                ) || v["schemaVersion"] != "lgi.v1"
                {
                    return Err(bad(
                        "请使用 research finish 或 batch report 的完整 JSON 报告",
                    ));
                }
                v
            } else {
                batch::dispatch(
                    &Api::new(args)?,
                    args.domain.as_deref(),
                    &Batch::Report {
                        plan: source.clone(),
                        out: None,
                    },
                )?
            };
            json!({"mode":"prepare","report":envelope, "domain":args.domain.as_ref().filter(|_| *from_report)})
        }
        Insights::Build {
            sample,
            analysis,
            top,
            ..
        } => json!({"mode":"build","sample":load(sample)?,
            "analysis":load(analysis)?,"top":top,"domain":args.domain}),
    };
    let code = [
        if excel { include_str!("sheets.py") } else { "" },
        include_str!("insights/engine.py"),
        include_str!("insights/export.py"),
        if excel {
            "main(lambda sample, result, out: export(sample, result, out, sheet, save))"
        } else {
            "main(None)"
        },
    ]
    .join("\n");
    let mut child = Command::new(python)
        .args(["-B", "-c", &code])
        .arg(out.map(|p| p.as_os_str()).unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| bad("无法启动洞察分析"))?;
    let sent = child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes());
    let output = child
        .wait_with_output()
        .map_err(|_| bad("读取洞察结果失败"))?;
    if sent.is_err() || !output.status.success() {
        return Err(bad("洞察处理失败，请检查源文件与表格环境"));
    }
    serde_json::from_slice(&output.stdout).map_err(|_| bad("洞察结果无法解析"))
}

pub fn display(v: &Value) {
    let data = &v["data"];
    let c = &data["counts"];
    println!(
        "{} · 可用 {} / {} 篇 · 缺口 {} 项",
        data["domain"], c["eligible"], c["selected"], c["gaps"]
    );
    if let Some(topics) = data["topics"].as_array() {
        println!(
            "跨篇需求 {} · 单篇线索 {} · 内容机会 {} · 推荐 {} 题",
            c["clusters"],
            c["signals"],
            c["opportunities"],
            topics.len()
        );
        for topic in topics {
            println!(
                "{}  {}（{} 篇）",
                topic["rank"], topic["title"], topic["works"]
            );
        }
    } else {
        println!("已整理证据。请用 lgi-insights 归纳，再运行 insights build。");
    }
    if let Some(reason) = data["reason"].as_str() {
        println!("{reason}")
    }
    if let Some(path) = data["out"].as_str() {
        println!("文件 {path}")
    }
}
