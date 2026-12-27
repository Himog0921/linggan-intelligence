//! A frozen input manifest belongs to a single request, work and material time.
//! Store only its historical comparison within one exported read snapshot.
//! Domain, cutoff, current readiness and current source checks run before lookup.
use super::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::OnceCell;

type Key = (Uuid, Uuid, String);
type Comparison = Arc<OnceCell<bool>>;

#[derive(Default)]
pub(crate) struct CoreHistory(Mutex<HashMap<Key, Comparison>>);

impl CoreHistory {
    pub(super) async fn available(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        work: Uuid,
        request: Uuid,
        saved: &Packet,
        current: &Packet,
    ) -> Result<bool, FoundationError> {
        // Each materialization identifies one observation and one blob. Even
        // historical reads apply today's disposition and local file check.
        // Absence from the current inventory can simply mean replacement and
        // must still read the old dossier. Never infer availability here.
        if unreadable_original(saved, current) {
            return Ok(false);
        }
        let key = (work, request, saved.snapshot.material_as_of.clone());
        let cell = self.0.lock().unwrap().entry(key).or_default().clone();
        // Only a completed comparison is shared. Do not retain errors, raw
        // evidence, or the result of a current (as opposed to frozen) check.
        cell.get_or_try_init(|| source::historical_available(tx, work, saved))
            .await
            .copied()
    }
}

fn unreadable_original(saved: &Packet, current: &Packet) -> bool {
    saved.snapshot.images.iter().any(|image| {
        current
            .inventory
            .as_array()
            .into_iter()
            .flatten()
            .any(|slot| {
                slot["component"] == "image"
                    && slot["available"] == false
                    && slot["sourceRef"]
                        .as_str()
                        .and_then(|s| s.parse::<Uuid>().ok())
                        == Some(image.source_ref)
                    && slot["sourceVersion"] == image.source_version
                    && slot["blobSha256"] == image.blob_sha256
            })
    })
}

#[cfg(test)]
#[path = "history_postgres.rs"]
mod tests;
