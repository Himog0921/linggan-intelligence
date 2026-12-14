//! Operate local Topic G4 separately from the assignment worker.
use linggan_intelligence::{
    ai_foundation::topic_g4_shadow::{self, MAX_WINDOWS, Selection, WorkQueue},
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::Database;
use serde::Serialize;
use std::{process::ExitCode, time::Duration};
use tokio::time::Instant;
use uuid::Uuid;

const USAGE: &str = "用法\n  linggan-topic-g4-shadow --domain UUID [--since TIMESTAMP] [--limit N] [--apply [--watch | --queued]]\n  linggan-topic-g4-shadow --domain UUID --receipt WINDOW_UUID";

enum Mode {
    Status,
    Apply,
    Watch,
    Queued,
    Receipt(Uuid),
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<(Selection, Mode), &'static str> {
    let mut domain = None;
    let mut since = None;
    let mut max_windows = None;
    let mut apply = false;
    let mut watch = false;
    let mut queued = false;
    let mut receipt = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--domain" if domain.is_none() => {
                domain = Some(Uuid::parse_str(&args.next().ok_or(USAGE)?).map_err(|_| USAGE)?);
            }
            "--since" if since.is_none() => since = Some(args.next().ok_or(USAGE)?),
            "--limit" if max_windows.is_none() => {
                max_windows = Some(
                    args.next()
                        .ok_or(USAGE)?
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (1..=MAX_WINDOWS).contains(n))
                        .ok_or(USAGE)?,
                );
            }
            "--apply" if !apply => apply = true,
            "--watch" if !watch => watch = true,
            "--queued" if !queued => queued = true,
            "--receipt" if receipt.is_none() => {
                receipt = Some(Uuid::parse_str(&args.next().ok_or(USAGE)?).map_err(|_| USAGE)?);
            }
            _ => return Err(USAGE),
        }
    }
    let mode = match (receipt, apply, watch, queued) {
        (Some(window), false, false, false) if since.is_none() && max_windows.is_none() => {
            Mode::Receipt(window)
        }
        (None, false, false, false) => Mode::Status,
        (None, true, false, false) => Mode::Apply,
        (None, true, true, false) => Mode::Watch,
        (None, true, false, true) => Mode::Queued,
        _ => return Err(USAGE),
    };
    Ok((
        Selection {
            domain: domain.filter(|domain| !domain.is_nil()).ok_or(USAGE)?,
            since,
            max_windows: max_windows.unwrap_or(MAX_WINDOWS),
        },
        mode,
    ))
}

fn emit(result: &impl Serialize) -> Result<(), serde_json::Error> {
    println!("{}", serde_json::to_string(result)?);
    Ok(())
}

const RECONCILE_INTERVAL: Duration = Duration::from_secs(3600);
const RETRY_INTERVAL: Duration = Duration::from_secs(900);

async fn run_queued(
    db: &Database,
    selection: &Selection,
) -> Result<(), Box<dyn std::error::Error>> {
    // Subscribe before reading the durable queue so a commit cannot fall between
    // the initial read and LISTEN. The hourly sweep also repairs lost wake-ups.
    let mut queue = WorkQueue::listen(db).await?;
    let domain = selection.domain.to_string();
    let mut sweep_at = Instant::now();
    let mut retry_at = Instant::now();
    let mut adapter = PiAdapter::configured_for_g4();
    let stop = tokio::signal::ctrl_c();
    tokio::pin!(stop);

    loop {
        let now = Instant::now();
        let sweeping = now >= sweep_at;
        if now >= retry_at {
            let generation = WorkQueue::pending(db, selection.domain).await?;

            if sweeping || generation.is_some() {
                if sweeping {
                    sweep_at = now + RECONCILE_INTERVAL;
                }
                let status = topic_g4_shadow::status(db, selection).await?;
                if status.has_pending_work() {
                    let tick = tokio::select! {
                        result = &mut stop => { result?; return Ok(()); }
                        tick = topic_g4_shadow::run_once(db, &adapter, selection) => tick?,
                    };
                    emit(&tick)?;
                    if tick.made_progress() && tick.can_continue() {
                        // Reuse the one bounded model process while draining the backlog.
                        continue;
                    }
                    retry_at = Instant::now() + RETRY_INTERVAL;
                    // Backlog detected by the sweep can predate the queue migration.
                    if generation.is_none() {
                        WorkQueue::enqueue(db, selection.domain).await?;
                    }
                } else if let Some(generation) = generation {
                    WorkQueue::acknowledge(db, selection.domain, generation).await?;
                    // Recheck in case a publisher committed during the preceding read.
                    adapter = PiAdapter::configured_for_g4();
                    continue;
                }
            }
            adapter = PiAdapter::configured_for_g4();
        }

        let wake_at = if retry_at > Instant::now() {
            retry_at
        } else {
            sweep_at
        };
        tokio::select! {
            result = &mut stop => { result?; return Ok(()); }
            () = tokio::time::sleep_until(wake_at) => {}
            notice = queue.notified(&domain) => notice?,
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    let (selection, mode) = parse(args)?;
    let dsn = std::env::var("LINGGAN_LOCAL_DATABASE_URL")
        .map_err(|_| "请设置 LINGGAN_LOCAL_DATABASE_URL")?;
    let parsed = url::Url::parse(&dsn).map_err(|_| "本机数据库地址格式无效")?;
    if !matches!(parsed.scheme(), "postgresql" | "postgres")
        || !matches!(parsed.host_str(), Some("127.0.0.1" | "[::1]"))
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("请提供本机回环地址的 PostgreSQL URL，连接参数由系统管理".into());
    }
    let db = Database::connect(&dsn)
        .await
        .map_err(|_| "无法连接本机数据库")?;
    match mode {
        Mode::Status => emit(&topic_g4_shadow::status(&db, &selection).await?)?,
        Mode::Receipt(window) => {
            emit(&topic_g4_shadow::receipt(&db, selection.domain, window).await?)?
        }
        Mode::Apply => {
            emit(
                &topic_g4_shadow::run_once(&db, &PiAdapter::configured_for_g4(), &selection)
                    .await?,
            )?;
        }
        Mode::Queued => run_queued(&db, &selection).await?,
        Mode::Watch => {
            let adapter = PiAdapter::configured_for_g4();
            let stop = tokio::signal::ctrl_c();
            tokio::pin!(stop);
            loop {
                tokio::select! {
                    result = &mut stop => { result?; break; }
                    result = topic_g4_shadow::run_once(&db, &adapter, &selection) => {
                        match result {
                            Ok(tick) => emit(&tick)?,
                            Err(error) => eprintln!("Topic G4 旁路本轮失败：{error}"),
                        }
                    }
                }
                tokio::select! {
                    result = &mut stop => { result?; break; }
                    () = tokio::time::sleep(Duration::from_secs(60)) => {}
                }
            }
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_and_watch_modes_are_explicit() {
        let parse_mode = |mode: &[&str]| {
            parse(
                ["--domain", "00000000-0000-4000-8000-000000000001"]
                    .into_iter()
                    .chain(mode.iter().copied())
                    .map(str::to_owned),
            )
            .map(|(_, mode)| mode)
        };
        assert!(matches!(parse_mode(&[]), Ok(Mode::Status)));
        assert!(matches!(parse_mode(&["--apply"]), Ok(Mode::Apply)));
        assert!(matches!(
            parse_mode(&["--apply", "--queued"]),
            Ok(Mode::Queued)
        ));
        assert!(parse_mode(&["--queued"]).is_err());
        assert!(parse_mode(&["--apply", "--queued", "--watch"]).is_err());
        assert!(matches!(
            parse_mode(&["--apply", "--watch"]),
            Ok(Mode::Watch)
        ));
        assert!(parse_mode(&["--watch"]).is_err());
        assert!(parse_mode(&["--limit", "9"]).is_err());
        assert!(
            parse_mode(&[
                "--since",
                "2026-12-12T00:00:00+08:00",
                "--receipt",
                "00000000-0000-4000-8000-000000000001"
            ])
            .is_err()
        );
    }
}
