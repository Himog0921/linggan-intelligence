use linggan_intelligence::insights::research::{channel_b, schedule};
use linggan_storage_postgres::Database;
use tokio::{
    sync::watch,
    time::{Duration, MissedTickBehavior},
};
use uuid::Uuid;

pub async fn run(db: Database, domain: Option<Uuid>, mut stop: watch::Receiver<bool>) {
    let mut timer = tokio::time::interval(Duration::from_secs(60));
    timer.set_missed_tick_behavior(MissedTickBehavior::Delay);
    while !*stop.borrow() {
        let result = tokio::select! {
            biased;
            _ = stop.changed() => return,
            result = async {timer.tick().await; schedule::tick(&db,domain).await?; channel_b::tick(&db,domain).await} => result,
        };
        if let Err(error) = result {
            let code = error.as_database_error().and_then(|error| error.code());
            eprintln!(
                "linggan worker: insights research consumer failed ({})",
                code.as_deref().unwrap_or("database_unavailable")
            );
        }
    }
}
