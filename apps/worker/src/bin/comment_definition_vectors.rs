//! Operator-only backfill of local WeMM vectors for comment Problem definitions (G4).
//!
//! The default is a dry run that only counts missing vectors per domain; it starts no model
//! runtime and writes nothing. `--apply` computes them through the ordinary `comment_embedding`
//! gate (task configured, switches on, budget not exhausted) with the local runtime only.
//! `--retry-rejected REASON` lists the definitions the runtime refused; with `--apply` it
//! appends a retry record for each (rejections are never deleted) before computing.
use linggan_intelligence::{
    ai_foundation::comment_understanding::vector::{backfill, retry_rejected},
    pi_adapter::{PiAdapter, WEMM_REVISION},
};
use linggan_storage_postgres::Database;
use std::process::ExitCode;
use uuid::Uuid;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("comment definition vectors: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut apply = false;
    let mut domain = None;
    let mut retry_reason = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => apply = false,
            "--apply" => apply = true,
            "--retry-rejected" => {
                retry_reason = Some(args.next().ok_or("--retry-rejected needs a reason")?)
            }
            "--domain" => {
                domain = Some(Uuid::parse_str(
                    &args.next().ok_or("--domain needs a UUID")?,
                )?)
            }
            _ => {
                return Err(
                    "usage: linggan-comment-definition-vectors [--dry-run|--apply] [--domain UUID] [--retry-rejected REASON]"
                        .into(),
                );
            }
        }
    }
    let dsn = std::env::var("LINGGAN_LOCAL_DATABASE_URL")?;
    let parsed = url::Url::parse(&dsn).map_err(|_| "invalid local database URL")?;
    if !matches!(parsed.scheme(), "postgresql" | "postgres")
        || !matches!(parsed.host_str(), Some("127.0.0.1" | "[::1]"))
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("supply a loopback PostgreSQL URL without connection overrides".into());
    }
    let database = Database::connect(&dsn)
        .await
        .map_err(|_| "local database connection failed")?;
    let retried = match &retry_reason {
        Some(reason) => {
            Some(retry_rejected(&database, domain, WEMM_REVISION, reason, apply).await?)
        }
        None => None,
    };
    let adapter = apply.then(PiAdapter::configured);
    let receipts = backfill(&database, adapter.as_ref(), domain).await?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "mode": if apply { "apply" } else { "dry_run" },
            "rejectedRetried": retried.filter(|_| apply),
            "rejectedListed": retried,
            "domains": receipts,
        }))?
    );
    Ok(())
}
