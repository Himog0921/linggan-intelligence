//! Kept separate from patrol so missing capture capacity never blocks judgment.
use linggan_storage_postgres::Database;
use tokio::{sync::watch, time::Duration};

pub async fn run(db: Database, domain: Option<uuid::Uuid>, mut stop: watch::Receiver<bool>) {
    let mut timer = tokio::time::interval(Duration::from_secs(60));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            _ = timer.tick() => {
                if *stop.borrow() { break; }
                if let Err(error)=linggan_intelligence::insights::advance(&db,None).await {
                    eprintln!("linggan worker: discovery projection failed: {error}");
                    continue;
                }
                if let Err(error)=linggan_intelligence::insights::plans::tick(&db,domain).await {
                    eprintln!("linggan worker: discovery comment scheduling failed: {error}");
                }
            }
        }
    }
}
