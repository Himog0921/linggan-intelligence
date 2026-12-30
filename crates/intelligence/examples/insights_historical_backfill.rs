//! ADHD 历史材料分批回填。预览只读，执行沿用现有研究消费者。
//! 原作批次先固定全量清单，再逐批核对需求、复用及调用账。
//! 旧 d3 回填的首批维护窗口须停止同库消费者，并排空采集和 AI 执行器。
#[path = "insights_historical_backfill/batch.rs"]
mod batch;
#[path = "insights_historical_backfill/comment_batch.rs"]
mod comment_batch;
#[path = "insights_historical_backfill/manifest.rs"]
mod manifest;
#[path = "insights_historical_backfill/work_batch.rs"]
mod work_batch;
#[path = "insights_historical_backfill/work_direct.rs"]
mod work_direct;
#[path = "insights_historical_backfill/work_reuse.rs"]
mod work_reuse;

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
    let direct = work_direct::Command::parse(&args)?;
    let url = local_database_url(&args)?;
    if matches!(
        args.first().map(String::as_str),
        Some("--work-preview" | "--work-apply" | "--work-reuse-preview" | "--work-reuse-apply")
    ) {
        work_batch::check_media_root()?;
    }
    let db = Database::connect(&url).await?;
    if let Some(direct) = direct {
        let output = direct.execute(&db).await?;
        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }
    let output = match args.as_slice() {
        [mode, work] if mode == "--comment-inventory" => {
            comment_batch::inventory(&db, Uuid::parse_str(work)?, None).await?
        }
        [mode, work, after] if mode == "--comment-inventory" => {
            comment_batch::inventory(&db, Uuid::parse_str(work)?, Some(after)).await?
        }
        [mode, path] if mode == "--comment-preview" => comment_batch::preview(&db, path).await?,
        [mode, path, window] if mode == "--comment-apply" && window == "--maintenance" => {
            comment_batch::apply(&db, path, actor()?, comment_batch::Window::Maintenance).await?
        }
        [mode, path, window] if mode == "--comment-project" && window == "--maintenance" => {
            comment_batch::project(&db, path, actor()?, comment_batch::Window::Maintenance).await?
        }
        [mode, path, window, audit] if mode == "--comment-apply"
            && window == "--maintenance" && audit == "--reconcile-ordinary-business" => {
            comment_batch::apply(&db, path, actor()?, comment_batch::Window::ReconcileOrdinaryBusiness).await?
        }
        [mode, path, window, audit] if mode == "--comment-project"
            && window == "--maintenance" && audit == "--reconcile-ordinary-business" => {
            comment_batch::project(&db, path, actor()?, comment_batch::Window::ReconcileOrdinaryBusiness).await?
        }
        [mode] if mode == "--work-inventory" => work_batch::inventory(&db).await?,
        [mode] if mode == "--work-plan" => work_batch::plan(&db).await?,
        [mode, path] if mode == "--work-preview" => {
            let manifest = work_batch::WorkBatch::read(path)?;
            work_batch::preview(&db, &manifest).await?
        }
        [mode, path, window] if mode == "--work-apply" && window == "--maintenance" => {
            let manifest = work_batch::WorkBatch::read(path)?;
            work_batch::apply(&db, &manifest, actor()?).await?
        }
        [mode, path] if mode == "--work-reuse-preview" => work_reuse::preview(&db, path).await?,
        [mode, path, window] if mode == "--work-reuse-apply" && window == "--maintenance" => {
            work_reuse::apply(&db, path, actor()?).await?
        }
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
        _ => return Err(format!("用法：--comment-inventory 作品引用 [评论游标] | --comment-preview 清单 | --comment-apply 清单 --maintenance [--reconcile-ordinary-business] | --comment-project 清单 --maintenance [--reconcile-ordinary-business] | --work-inventory | --work-plan | --work-preview 清单 | --work-apply 清单 --maintenance | --work-reuse-preview 作品编号清单 | --work-reuse-apply 清单 --maintenance | --inventory | --plan first/next | --preview 清单 | --apply 清单 --maintenance | --stop 清单 --maintenance | --enqueue 清单 | --report 清单 | {}", work_direct::USAGE).into()),
    };
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}

fn local_database_url(args: &[String]) -> Result<String> {
    let url = std::env::var("LINGGAN_LOCAL_DATABASE_URL")?;
    let local = url::Url::parse(&url).map_err(|_| "本机数据库地址无效")?;
    let work_readonly_preview = matches!(
        args.first().map(String::as_str),
        Some("--work-reuse-preview" | "--work-direct-preview")
    );
    let readonly_options =
        "-c default_transaction_read_only=on -c statement_timeout=10000 -c lock_timeout=1000";
    let approved_preview_query = work_readonly_preview
        && local
            .query_pairs()
            .eq([("options".into(), readonly_options.into())]);
    let restored = local
        .path()
        .strip_prefix("/go_live_")
        .is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        });
    if local.scheme() != "postgresql"
        || local.host_str() != Some("127.0.0.1")
        || !(matches!(local.path(), "/proof" | "/linggan_intelligence_dev") || restored)
        || (local.query().is_some() && !approved_preview_query)
        || local.fragment().is_some()
    {
        return Err("请使用本机日常库或恢复的 proof 副本".into());
    }
    Ok(url)
}

fn actor() -> Result<Uuid> {
    Ok(Uuid::parse_str(&std::env::var("LGI_BACKFILL_ADMIN_REF")?)?)
}
