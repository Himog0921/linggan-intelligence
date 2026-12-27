//! ADHD 历史材料分批回填。预览只读，执行沿用现有研究消费者。
//! 首批执行前须停止同库消费者，并排空采集和 AI 执行器。
//! 独立启用持续复用后，续批可以交给常驻消费者。
#[path = "insights_historical_backfill/batch.rs"]
mod batch;
#[path = "insights_historical_backfill/manifest.rs"]
mod manifest;

use linggan_intelligence::insights::research::schedule;
use linggan_storage_postgres::Database;
use manifest::Manifest;
use serde_json::json;
use uuid::{Uuid, uuid};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const ADHD: Uuid = uuid!("00000000-0000-4000-8000-000000000001");
const TAG: &str = "d3-history.v1";

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let url = std::env::var("LINGGAN_LOCAL_DATABASE_URL")?;
    let local = url::Url::parse(&url).map_err(|_| "本机数据库地址无效")?;
    let restored = local
        .path()
        .strip_prefix("/go_live_")
        .is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        });
    if local.scheme() != "postgresql"
        || local.host_str() != Some("127.0.0.1")
        || !(matches!(local.path(), "/proof" | "/linggan_intelligence_dev") || restored)
        || local.query().is_some()
        || local.fragment().is_some()
    {
        return Err("请使用本机日常库或恢复的 proof 副本".into());
    }
    let db = Database::connect(&url).await?;
    let output = match args.as_slice() {
        [mode] if mode == "--inventory" => {
            let rows = manifest::inventory(&db, None).await?;
            manifest::summary(&rows)
        }
        [mode, phase] if mode == "--plan" && matches!(phase.as_str(), "first" | "next") => {
            let rows = manifest::inventory(&db, None).await?;
            serde_json::to_value(Manifest::plan(&rows, phase == "first")?)?
        }
        [mode, path] if mode == "--preview" => {
            let manifest = Manifest::read(path)?;
            let works: Vec<_> = manifest.works.iter().map(|entry| entry.work_ref).collect();
            let core = schedule::preview_historical_core(&db, ADHD, &works).await?;
            json!({"manifest":manifest,"core":core})
        }
        [mode, path, window] if mode == "--apply" && window == "--maintenance" => {
            let manifest = Manifest::read(path)?;
            batch::apply(&db, &manifest, actor()?).await?
        }
        [mode, path] if mode == "--enqueue" => {
            let manifest = Manifest::read(path)?;
            batch::enqueue(&db, &manifest, actor()?).await?
        }
        [mode, path] if mode == "--report" => {
            let manifest = Manifest::read(path)?;
            batch::inspect(&db, &manifest).await?
        }
        [mode, path, window] if mode == "--stop" && window == "--maintenance" => {
            let manifest = Manifest::read(path)?;
            let stopped = batch::stop(&db, &manifest, actor()?, false).await?;
            json!({"batch_ref":manifest.batch_ref,"scope_disabled":stopped})
        }
        _ => return Err("用法：--inventory | --plan first/next | --preview 清单 | --apply 清单 --maintenance | --stop 清单 --maintenance | --enqueue 清单 | --report 清单".into()),
    };
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}

fn actor() -> Result<Uuid> {
    Ok(Uuid::parse_str(&std::env::var("LGI_BACKFILL_ADMIN_REF")?)?)
}
