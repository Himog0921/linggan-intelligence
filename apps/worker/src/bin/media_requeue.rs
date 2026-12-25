//! 一次性的存量重排工具：把旧版本处理器做过的作业，按当前版本重新排一遍。
//!
//! **它不是常驻服务**，也不属于 launchd 托管的那三个进程；跑一次就退出。常驻的
//! `linggan-media-worker` 不会调用它，只为它提供了「排出来的作业真的会被领走」这条路：
//! 重排只往库里插作业，可认领的 work 行由 worker 每 tick 的 `ensure_media_processing_work`
//! 投影出来，认领顺序也仍由 `claim_media_processing_work` 决定。
//!
//! 为什么需要它、抬版本号的规矩，见 `crates/evidence/src/material_processing.rs`。
//!
//! 两种模式：
//!
//! - **版本升级重排**（`--kinds`）：给缺当前版本作业的键补排，并在同一事务里收口永远领不到的
//!   旧版本／实况动态 work 行。沿用最初的约定：不带 `--dry-run` 即写入（2026-09 起的操作手册
//!   都这么用，改默认值会让照旧敲命令的人以为写了其实没写）；`--apply` 可显式写入，不带 `--apply`
//!   直接写入时打印醒目警告。
//! - **按终局失败原因重排**（`--terminal-failure`）：只碰「唯一结局就是这种失败」的键，失败原因
//!   必须登记在 `REQUEUEABLE_TERMINAL_FAILURES`。**默认只预演**，显式 `--apply` 才写入。
//!
//! 预演是「真的执行一遍再回滚」，**不是只读**：执行期间持有它更新到的行锁，会与 worker 的认领
//! 短暂互相等待。两种模式在库里出现本二进制不认识或更新的版本时都整次拒绝（旧二进制保护）。
//!
//! ```text
//! linggan-media-requeue --kinds asr --dry-run
//! linggan-media-requeue --kinds asr
//! linggan-media-requeue --kinds asr --terminal-failure asr_output_missing
//! linggan-media-requeue --kinds asr --terminal-failure asr_output_missing --apply
//! ```

use linggan_evidence::{REGISTERED_PROCESSOR_KINDS, REQUEUEABLE_TERMINAL_FAILURES};
use std::process::ExitCode;

const USAGE: &str = "用法: linggan-media-requeue --kinds <处理器名,逗号分隔> [--dry-run | --apply]\n\
     \x20     linggan-media-requeue --kinds <处理器名> --terminal-failure <失败原因> [--apply]\n\
     \x20 预演（--dry-run，按失败原因重排时为默认）= 执行后回滚，会持有行锁，非只读。";

struct RequeueArgs {
    kinds: Vec<String>,
    dry_run: bool,
    apply: bool,
    terminal_failure: Option<String>,
}

fn parse_requeue_args() -> Result<RequeueArgs, ExitCode> {
    let mut kinds: Vec<String> = Vec::new();
    let mut dry_run = false;
    let mut apply = false;
    let mut terminal_failure: Option<String> = None;
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--dry-run" => dry_run = true,
            "--apply" => apply = true,
            "--terminal-failure" => {
                let Some(value) = arguments.next().filter(|value| !value.is_empty()) else {
                    eprintln!("--terminal-failure 后面没给失败原因。{USAGE}");
                    return Err(ExitCode::from(2));
                };
                terminal_failure = Some(value);
            }
            "--kinds" => {
                let Some(value) = arguments.next() else {
                    eprintln!("--kinds 后面没给处理器名。{USAGE}");
                    return Err(ExitCode::from(2));
                };
                kinds.extend(
                    value
                        .split(',')
                        .filter(|kind| !kind.is_empty())
                        .map(str::to_owned),
                );
            }
            other => {
                eprintln!("未知参数：{other}\n{USAGE}");
                return Err(ExitCode::from(2));
            }
        }
    }
    if kinds.is_empty() {
        eprintln!(
            "{USAGE}\n登记的处理器：{}",
            REGISTERED_PROCESSOR_KINDS.join(",")
        );
        return Err(ExitCode::from(2));
    }
    // 名字打错必须当场报错。安静地排 0 条会被读成「这一类没有旧作业」——那是本次重排要
    // 消灭的失败形态（196 条 asr 里 195 条静默失败就是这么藏了三天）。
    for kind in &kinds {
        if !REGISTERED_PROCESSOR_KINDS.contains(&kind.as_str()) {
            eprintln!(
                "没有登记的处理器：{kind}。登记的处理器：{}",
                REGISTERED_PROCESSOR_KINDS.join(",")
            );
            return Err(ExitCode::from(2));
        }
    }
    if dry_run && apply {
        eprintln!("--dry-run 与 --apply 不能同时给。{USAGE}");
        return Err(ExitCode::from(2));
    }
    if let Some(failure) = &terminal_failure
        && (kinds.len() != 1
            || !REQUEUEABLE_TERMINAL_FAILURES.contains(&(kinds[0].as_str(), failure.as_str())))
    {
        eprintln!(
            "按失败原因重排只接受一个处理器和一个已登记的失败原因。已登记：{}",
            REQUEUEABLE_TERMINAL_FAILURES
                .iter()
                .map(|(kind, failure)| format!("{kind}/{failure}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        return Err(ExitCode::from(2));
    }
    Ok(RequeueArgs {
        kinds,
        dry_run,
        apply,
        terminal_failure,
    })
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_requeue_args() {
        Ok(args) => args,
        Err(code) => return code,
    };
    let Ok(url) = std::env::var("LINGGAN_LOCAL_DATABASE_URL") else {
        eprintln!("linggan media requeue: LINGGAN_LOCAL_DATABASE_URL is not set");
        return ExitCode::FAILURE;
    };
    let database = match linggan_storage_postgres::Database::connect(&url).await {
        Ok(database) => database,
        Err(error) => {
            eprintln!("linggan media requeue: cannot reach the local database: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(failure) = args.terminal_failure {
        return requeue_terminal_failure(&database, &args.kinds[0], &failure, !args.apply).await;
    }
    requeue_outdated_kinds(&database, &args.kinds, args.dry_run, args.apply).await
}

async fn requeue_outdated_kinds(
    database: &linggan_storage_postgres::Database,
    kinds: &[String],
    dry_run: bool,
    apply: bool,
) -> ExitCode {
    println!(
        "linggan media requeue: {} [{}]",
        if dry_run {
            "预演（执行后回滚，会持有行锁，非只读）"
        } else {
            "写入"
        },
        kinds.join(",")
    );
    if !dry_run && !apply {
        eprintln!(
            "linggan media requeue: 警告：版本升级重排没有带 --dry-run，将直接写入。\
             建议先 --dry-run 核对条数，再用 --apply 显式写入。"
        );
    }
    // **先核对全部点名的类，再写任何一类。** 逐类事务意味着第二类被版本核对拒绝时第一类已经
    // 提交；在写之前对所有类做一遍只读核对，库里有本二进制不认识或更新的版本时一类都不写。
    if let Err(error) = linggan_evidence::check_requeue_versions(database, kinds).await {
        eprintln!("linggan media requeue: 版本核对未通过，未写入任何一类：{error}");
        return ExitCode::FAILURE;
    }
    // **逐类调用、逐类打印。** 函数内部本来就是「一类一个事务」，一次传多个名字并不会让它们变成一个
    // 事务；但如果第二类在数据库层失败，第一类**已经提交**却一个字都还没打印，操作员就看不到「刚刚
    // 排进去多少」。重跑是幂等的，所以这不是数据风险，而是「刚发生了什么」不可见——对着生产跑的工具
    // 上不值得省这一行。名字仍然在上面一次性校验完，误输不会走到这里。
    for kind in kinds {
        match linggan_evidence::requeue_outdated_processor_jobs(
            database,
            std::slice::from_ref(kind),
            dry_run,
        )
        .await
        {
            Ok(summaries) => {
                for summary in &summaries {
                    let verb = if dry_run { "会" } else { "已" };
                    println!(
                        "  {} → {}：{verb}排 {} 条；{verb}收口旧版本 {} 条、实况动态 {} 条；\
                         收口后仍待处理的旧版本 {} 条",
                        summary.processor_kind,
                        summary.target_version,
                        summary.enqueued_jobs,
                        summary.superseded_works,
                        summary.live_photo_motion_works,
                        summary.remaining_outdated_backlog
                    );
                }
            }
            Err(error) => {
                eprintln!("linggan media requeue: 失败：{error}");
                // 上面那句是错误链的**最外层**（`Internal(#[source] sqlx::Error)` 的 Display 只印
                // 「事务没有提交」）。真实原因——唯一约束冲突、被触发器拒绝、连接断开——在 `Debug`
                // 里。这是对着生产跑一次就退的工具，失败必须说得出为什么，否则操作员下一步只能猜。
                eprintln!("  原因：{error:?}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

async fn requeue_terminal_failure(
    database: &linggan_storage_postgres::Database,
    kind: &str,
    failure: &str,
    dry_run: bool,
) -> ExitCode {
    println!(
        "linggan media requeue: {} [{kind}/{failure}]",
        if dry_run {
            "预演（执行后回滚，会持有行锁，非只读；写入需 --apply）"
        } else {
            "写入"
        }
    );
    match linggan_evidence::requeue_terminal_failure_jobs(database, kind, failure, dry_run).await {
        Ok(summary) => {
            let verb = if dry_run { "会" } else { "已" };
            println!(
                "  {} → {}：{verb}排 {} 条；{verb}收口旧版本 {} 条",
                summary.processor_kind,
                summary.target_version,
                summary.enqueued_jobs,
                summary.superseded_works
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("linggan media requeue: 失败：{error}");
            eprintln!("  原因：{error:?}");
            ExitCode::FAILURE
        }
    }
}
