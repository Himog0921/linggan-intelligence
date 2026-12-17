//! Pinned local plan. The existing note-job service owns model execution.
use super::*;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::Path};
mod execution;
mod report;
mod select;

const SCHEMA: &str = "lgi.l1-plan.v1";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    schema: String,
    owner: Value,
    domain: String,
    sort: String,
    top: Option<u32>,
    unique: usize,
    excluded: Vec<Value>,
    items: Vec<Item>,
}
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum State {
    Ready,
    Checking,
    Waiting,
    Reused,
    Succeeded,
    Blocked,
    Failed,
    Partial,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    work_ref: Uuid,
    title: Option<String>,
    sources: Vec<Value>,
    metric: Option<u64>,
    state: State,
    request_id: Uuid,
    job_ref: Option<Uuid>,
    request_ref: Option<Uuid>,
    gaps: Value,
}

impl Plan {
    fn counts(&self) -> Value {
        let count = |s| self.items.iter().filter(|i| i.state == s).count();
        json!({"unique":self.unique,"missingMetric":self.excluded.len(),"selected":self.items.len(),
            "ready":count(State::Ready),"reused":count(State::Reused),"succeeded":count(State::Succeeded),
            "waiting":count(State::Waiting),"checking":count(State::Checking),"partial":count(State::Partial),
            "blocked":count(State::Blocked),"failed":count(State::Failed),"cost":Value::Null})
    }
    fn status(&self) -> &'static str {
        if self.items.iter().any(|i| i.state == State::Waiting) {
            "waiting"
        } else if self.items.is_empty()
            || self
                .items
                .iter()
                .any(|i| !matches!(i.state, State::Reused | State::Succeeded))
        {
            "partial"
        } else {
            "succeeded"
        }
    }
    fn save(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| bad("计划无法序列化"))?;
        let temp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
        use std::io::Write;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .open(&temp)
            .and_then(|mut file| file.write_all(&bytes))
            .and_then(|()| fs::rename(&temp, path))
            .map_err(|_| bad("计划保存失败，请检查路径、写入权限和空间"))
    }
    fn receipt(&self, status: &str, path: &Path) -> Value {
        result(
            status,
            json!({"plan":path,"counts":self.counts(),"domain":self.domain,
           "items":self.items,"sort":self.sort,"top":self.top,"excluded":self.excluded}),
        )
    }
}

fn read_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let data = fs::read(path).map_err(|_| bad("计划文件无法读取"))?;
    serde_json::from_slice(&data).map_err(|_| bad("计划文件格式不正确"))
}

fn dispatch_owner(api: &Api, profile: &Value, d: Uuid) -> Result<Value> {
    if !profile["researchDomains"]
        .as_array()
        .is_some_and(|ds| ds.iter().any(|row| row["domainRef"] == json!(d)))
    {
        return Err((3, "需要该领域的研究授权".into()));
    }
    Ok(json!({"server":api.base,"memberRef":id(&profile["member"]["ref"])?,"domainRef":d}))
}

pub(super) fn dispatch(api: &Api, domain: Option<&str>, cmd: &Batch) -> Result<Value> {
    let profile = api.get("/api/local/auth/cli")?;
    let path = match cmd {
        Batch::Plan(args) => {
            if args.out.exists() {
                return Err(bad("计划已存在，请接续或另选文件名"));
            }
            let source = args.batch.as_deref().map(read_file::<Value>).transpose()?;
            let fallback = team::current(api, &profile);
            let name = domain
                .or_else(|| source.as_ref()?.get("owner")?["domainRef"].as_str())
                .or(fallback.as_deref())
                .ok_or_else(|| bad("请指定 --domain 或设置默认领域"))?;
            let d = api.domain(name)?;
            let owner = dispatch_owner(api, &profile, d)?;
            let mut plan = select::plan(
                api,
                d,
                args,
                source,
                owner,
                profile["member"]["role"] == "admin",
            )?;
            if let Some(name) = profile["researchDomains"]
                .as_array()
                .and_then(|rows| rows.iter().find(|r| r["domainRef"] == json!(d)))
                .and_then(|r| r["name"].as_str())
            {
                plan.domain = name.to_owned();
            }
            plan.save(&args.out)?;
            return Ok(plan.receipt("preview", &args.out));
        }
        Batch::Submit { plan, .. } | Batch::Status { plan, .. } | Batch::Report { plan, .. } => {
            plan
        }
    };
    let mut plan: Plan = read_file(path)?;
    let d = id(&plan.owner["domainRef"])?;
    if plan.owner != dispatch_owner(api, &profile, d)?
        || domain
            .map(|name| api.domain(name))
            .transpose()?
            .is_some_and(|requested| requested != d)
    {
        return Err((3, "请使用原批次的账号、站点和领域".into()));
    }
    let mut works = HashSet::new();
    let mut keys = HashSet::new();
    if plan.schema != SCHEMA
        || plan
            .items
            .iter()
            .any(|i| !works.insert(i.work_ref) || !keys.insert(i.request_id))
    {
        return Err(bad("研究计划版本不符或存在重复编号"));
    }
    match cmd {
        Batch::Submit { apply: false, .. } => return Ok(plan.receipt("preview", path)),
        Batch::Submit { max_new, .. } => execution::submit(
            api,
            d,
            path,
            &mut plan,
            max_new.ok_or_else(|| bad("请指定 --max-new"))?,
        )?,
        Batch::Status { wait, timeout, .. } => {
            let start = Instant::now();
            let limit = Duration::from_secs(input::seconds(timeout)?);
            loop {
                execution::refresh(api, d, path, &mut plan)?;
                if !wait || plan.status() != "waiting" || start.elapsed() >= limit {
                    break;
                }
                std::thread::sleep(
                    limit
                        .saturating_sub(start.elapsed())
                        .min(Duration::from_secs(5)),
                );
            }
        }
        Batch::Report { out, .. } => {
            execution::refresh(api, d, path, &mut plan)?;
            return report::run(api, d, path, &plan, out.as_deref());
        }
        Batch::Plan(_) => unreachable!(),
    }
    Ok(plan.receipt(plan.status(), path))
}

pub(super) fn display(v: &Value) {
    let r = &v["data"];
    let c = &r["counts"];
    println!(
        "领域 {} · 去重 {} 篇 · 入选 {} 篇 · 指标未知未参排 {} 篇",
        r["domain"], c["unique"], c["selected"], c["missingMetric"]
    );
    println!(
        "待新做 {} · 复用 {} · 新完成 {} · 等待 {} · 待核对 {} · 部分完成 {} · 受阻 {} · 失败 {}",
        c["ready"],
        c["reused"],
        c["succeeded"],
        c["waiting"],
        c["checking"],
        c["partial"],
        c["blocked"],
        c["failed"]
    );
    if v["status"] == "preview" {
        println!("预览未提交。新研究可能产生费用，金额未知。")
    }
    if let Some(n) = c["readableCards"].as_u64() {
        println!(
            "已读 {n} 张研究卡，核对缺口 {} 项",
            r["issues"].as_array().unwrap().len()
        );
    }
    println!("计划 {}", r["plan"]);
    if let Some(f) = r["out"].as_str() {
        println!("报告 {f}")
    }
}
