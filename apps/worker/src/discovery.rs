//! Kept separate from patrol so missing capture capacity never blocks judgment.
use linggan_evidence::{COLLECTION_RUNTIME_REQUIREMENTS, probe_runtime_readiness};
use linggan_storage_postgres::Database;
use tokio::time::Duration;

pub async fn run(db: Database, domain: Option<uuid::Uuid>) {
    let mut timer = tokio::time::interval(Duration::from_secs(60));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        timer.tick().await;
        // This clock outlives the initial readiness check in the patrol loop.
        if !probe_runtime_readiness(&db, &COLLECTION_RUNTIME_REQUIREMENTS)
            .await
            .is_ready()
        {
            continue;
        }
        if let Err(error) = linggan_intelligence::insights::advance(&db, None).await {
            eprintln!("linggan worker: discovery projection failed: {error}");
            continue;
        }
        if let Err(error) = linggan_intelligence::insights::plans::tick(&db, domain).await {
            eprintln!("linggan worker: discovery comment scheduling failed: {error}");
        }
    }
}
