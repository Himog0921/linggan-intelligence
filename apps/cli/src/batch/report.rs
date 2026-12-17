use super::*;
use std::process::{Command, Stdio};

fn workbook(out: &Path, data: &Value) -> Result<()> {
    use std::io::Write;
    if out.exists()
        || out
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("xlsx"))
    {
        return Err(bad("请指定尚不存在的 .xlsx 文件"));
    }
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| bad("找不到用户目录"))?;
    let python = [
        home.join(".local/share/lgi/venv/bin/python3"),
        home.join(".cache/codex-runtimes/codex-primary-runtime/dependencies/python/bin/python3"),
        "python3".into(),
    ]
    .into_iter()
    .find(|bin| {
        Command::new(bin)
            .args(["-B", "-c", "import openpyxl"])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
    .ok_or_else(|| bad("Excel 需要 Python 和 openpyxl，请重跑安装命令"))?;
    let mut child = Command::new(python)
        .args(["-B", "-c", include_str!("workbook.py")])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|_| bad("无法启动 Excel 导出"))?;
    let sent = child
        .stdin
        .take()
        .unwrap()
        .write_all(data.to_string().as_bytes());
    if !child.wait().is_ok_and(|s| s.success()) || sent.is_err() {
        return Err(bad("Excel 导出或回读失败，请检查目标文件"));
    }
    Ok(())
}

fn card(api: &Api, d: Uuid, w: Uuid, r: Uuid) -> Result<Value> {
    let doc = api.get(&format!(
        "{}/requests/{r}?domainRef={d}&workRef={w}",
        read::CU
    ))?;
    let a = &doc["analysis"];
    if id(&doc["workRef"])? != w
        || id(&a["requestRef"])? != r
        || a["state"] != "succeeded"
        || !a["result"]["card"]["core"].is_object()
    {
        return Err((8, "原研究结果不可用".into()));
    }
    let card = &a["result"]["card"];
    Ok(
        json!({"workRef":w,"requestRef":r,"sourceChanged":a["sourceChanged"],
        "core":card["core"],"evidence":card["evidence"]}),
    )
}

pub(super) fn run(
    api: &Api,
    d: Uuid,
    path: &Path,
    plan: &Plan,
    out: Option<&Path>,
) -> Result<Value> {
    let mut v = plan.receipt(plan.status(), path);
    let mut cards = vec![];
    let mut issues = vec![];
    for item in &plan.items {
        let Some(r) = item.request_ref else { continue };
        match card(api, d, item.work_ref, r) {
            Ok(c) => {
                if c["sourceChanged"] != false {
                    issues.push(
                        json!({"workRef":item.work_ref,"issue":"材料已变或无法确认，保留原研究"}),
                    )
                }
                cards.push(c)
            }
            Err(e @ (3, _)) => return Err(e),
            Err((_, why)) => issues.push(json!({"workRef":item.work_ref,"issue":why})),
        }
    }
    if !issues.is_empty() {
        v["status"] = json!("partial")
    }
    v["data"]["issues"] = json!(issues);
    v["data"]["cards"] = json!(cards);
    v["data"]["counts"]["readableCards"] = json!(cards.len());
    if let Some(file) = out {
        workbook(file, &v["data"])?;
        v["data"]["out"] = json!(file)
    }
    Ok(v)
}
