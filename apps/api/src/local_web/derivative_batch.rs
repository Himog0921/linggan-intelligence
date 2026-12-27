//! One bounded queue per material router, behind the original public access guard.
//! Batch concurrent checks before the SELECT, never reuse a decision after it.
use super::local_asset_delivery;
use axum::response::Response;
use linggan_evidence::LocalMaterialAsset;
use linggan_storage_postgres::Database;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

type Job = (Uuid, oneshot::Sender<Option<LocalMaterialAsset>>);

#[derive(Clone)]
pub(super) struct Batch(mpsc::Sender<Job>);

impl Batch {
    pub(super) fn start(db: Database) -> Self {
        let (tx, mut rx) = mpsc::channel::<Job>(128);
        tokio::spawn(async move {
            while let Some(first) = rx.recv().await {
                let mut jobs = vec![first];
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                while jobs.len() < 64 {
                    let Ok(job) = rx.try_recv() else { break };
                    jobs.push(job);
                }
                jobs.retain(|(_, reply)| !reply.is_closed());
                if jobs.is_empty() {
                    continue;
                }
                let ids: Vec<_> = jobs.iter().map(|(id, _)| *id).collect();
                let result = linggan_evidence::read_local_derivatives(&db, &ids).await;
                match result {
                    Ok(assets) => {
                        for (id, reply) in jobs {
                            let _ = reply.send(assets.get(&id).cloned());
                        }
                    }
                    Err(error) => eprintln!(
                        "derivative batch failed database_kind={:?}",
                        error.as_database_error().and_then(|e| e.code())
                    ),
                }
            }
        });
        Self(tx)
    }

    pub(super) async fn deliver(&self, id: Uuid) -> Response {
        let (tx, rx) = oneshot::channel();
        if self.0.send((id, tx)).await.is_err() {
            return local_asset_delivery::unavailable("local_media_metadata_unavailable");
        }
        match rx.await {
            Ok(Some(asset)) => local_asset_delivery::stream(asset).await,
            Ok(None) => local_asset_delivery::not_found(),
            Err(_) => local_asset_delivery::unavailable("local_media_metadata_unavailable"),
        }
    }
}
