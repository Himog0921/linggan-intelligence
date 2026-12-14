//! Optional G4 runs below the formal AI queue and borrows its already-warm WeMM.
use crate::{
    ai_foundation::topic_g4_shadow::{self, Selection, ShadowError, WorkQueue},
    model_worker_drain::ModelWorkerDrain,
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::Database;
use std::{fs, path::PathBuf, time::Duration};
use tokio::{sync::watch, time::Instant};
use uuid::Uuid;

const RECONCILE_INTERVAL: Duration = Duration::from_secs(3600);
const RETRY_INTERVAL: Duration = Duration::from_secs(900);

pub(super) fn configured() -> Option<Selection> {
    let domain = std::env::var("LINGGAN_G4_SHARED_DOMAIN").ok()?;
    let domain = Uuid::parse_str(&domain).ok().filter(|id| !id.is_nil())?;
    // Keep the existing eligibility boundary when moving from the independent command.
    let support = std::env::var_os("LINGGAN_SUPPORT_DIR")?;
    let marker = PathBuf::from(support).join("runtime-drain/topic-g4-shadow-since");
    let since = fs::read_to_string(marker).ok()?;
    if since.trim().is_empty() {
        return None;
    }
    Some(Selection {
        domain,
        since: Some(since.trim().to_owned()),
        max_windows: 1,
    })
}

pub(super) async fn run(
    db: Database,
    selection: Selection,
    adapter: PiAdapter,
    mut idle: watch::Receiver<bool>,
    drain: ModelWorkerDrain,
) -> Result<(), ShadowError> {
    // LISTEN before reading the queue. The database generation survives lost notices.
    let mut queue = WorkQueue::listen(&db).await?;
    let domain = selection.domain.to_string();
    let adapter = adapter.shared_g4(idle.clone());
    let mut stopping = drain.subscribe();
    let mut reconcile_at = Instant::now();
    let mut retry_at = Instant::now();
    let mut pending = true;

    while !drain.is_requested() {
        let now = Instant::now();
        let sweeping = now >= reconcile_at;
        let formal_idle = *idle.borrow_and_update();
        if formal_idle && now >= retry_at && (pending || sweeping) {
            let generation = WorkQueue::pending(&db, selection.domain).await?;
            if (sweeping || generation.is_some()) && !host_memory_normal().await {
                pending = true;
                retry_at = Instant::now() + RETRY_INTERVAL;
                continue;
            }
            if sweeping {
                reconcile_at = now + RECONCILE_INTERVAL;
            }
            if sweeping || generation.is_some() {
                let status = topic_g4_shadow::status(&db, &selection).await?;
                if status.has_pending_work() {
                    let tick = topic_g4_shadow::run_once(&db, &adapter, &selection).await?;
                    eprintln!(
                        "{}",
                        serde_json::json!({"event":"topic_g4_shared_tick","tick":tick})
                    );
                    if tick.made_progress() && tick.can_continue() {
                        // Return to the pool between windows, even while draining a backlog.
                        retry_at = Instant::now() + Duration::from_secs(5);
                    } else {
                        retry_at = Instant::now() + RETRY_INTERVAL;
                    }
                    if generation.is_none() {
                        WorkQueue::enqueue(&db, selection.domain).await?;
                    }
                } else if let Some(generation) = generation {
                    WorkQueue::acknowledge(&db, selection.domain, generation).await?;
                    // Recheck after observing an empty queue so a newer generation is preserved.
                    continue;
                }
            }
            pending = generation.is_some() || retry_at > Instant::now();
        }

        let wake = if pending { retry_at } else { reconcile_at };
        tokio::select! {
            _ = stopping.changed() => break,
            changed = idle.changed() => { if changed.is_err() { break; } }
            () = tokio::time::sleep_until(wake), if formal_idle => {}
            notice = queue.notified(&domain) => { notice?; pending = true; }
        }
    }
    Ok(())
}

/// Qualify one synthetic embedding through the already-resident formal model.
pub(super) async fn canary(
    adapter: PiAdapter,
    mut idle: watch::Receiver<bool>,
    drain: ModelWorkerDrain,
) -> bool {
    let adapter = adapter.shared_g4(idle.clone());
    let mut stop = drain.subscribe();
    let mut retry = tokio::time::interval(Duration::from_secs(30));
    retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    while !drain.is_requested() {
        tokio::select! {
            _ = stop.changed() => return false,
            result = idle.changed() => {
                if result.is_err() { return false; }
            }
            _ = retry.tick() => {}
        }
        let formal_idle = *idle.borrow_and_update();
        if !formal_idle || !host_memory_normal().await {
            continue;
        }
        let Ok(ready) = adapter.wemm_runtime_handshake().await else {
            continue;
        };
        let Ok(result) = adapter.probe_shared_g4().await else {
            continue;
        };
        eprintln!(
            "{}",
            serde_json::json!({
                "event": "topic_g4_shared_canary",
                "modelRevision": ready.model_revision,
                "backend": ready.backend,
                "dtype": ready.dtype,
                "dimension": result.dimension,
                "elapsedMs": result.elapsed_ms,
                "peakRssBytes": result.peak_rss_bytes,
                "mpsDriverBytes": result.mps_driver_bytes,
            })
        );
        return true;
    }
    false
}

pub(super) async fn wait_for_activation(drain: &ModelWorkerDrain) -> bool {
    let Some(path) = std::env::var_os("LINGGAN_G4_ACTIVATION_FILE").map(PathBuf::from) else {
        return false;
    };
    let mut stop = drain.subscribe();
    while !drain.is_requested() {
        if path.is_file() {
            return true;
        }
        tokio::select! {
            _ = stop.changed() => return false,
            () = tokio::time::sleep(Duration::from_secs(5)) => {}
        }
    }
    false
}

// The warm-only path adds no model allocation, but still defers on a pressured Mac.
#[cfg(target_os = "macos")]
async fn host_memory_normal() -> bool {
    tokio::time::timeout(
        Duration::from_secs(1),
        tokio::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "kern.memorystatus_vm_pressure_level"])
            .output(),
    )
    .await
    .is_ok_and(|result| {
        result.is_ok_and(|output| output.status.success() && output.stdout == b"1\n")
    })
}

#[cfg(not(target_os = "macos"))]
async fn host_memory_normal() -> bool {
    true
}
