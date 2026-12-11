//! Feature-gated incremental refresh of opportunity v2 snapshots.
//! A failed projection is retried by the existing automation tick and cannot roll back publication.

use linggan_storage_postgres::Database;
use std::sync::Arc;

mod failure_log;
mod v2;
use failure_log::FailureLog;
use v2::SnapshotSchedule;

pub(super) struct OpportunitySync {
    v2_snapshot: SnapshotSchedule,
}

impl OpportunitySync {
    pub(super) fn from_environment() -> Option<Arc<Self>> {
        if std::env::var("LINGGAN_OPPORTUNITY_CARD").as_deref() != Ok("enabled") {
            return None;
        }
        Some(Arc::new(Self::new()))
    }

    fn new() -> Self {
        Self {
            v2_snapshot: SnapshotSchedule::new(),
        }
    }

    pub(super) fn request_v2(&self) {
        self.v2_snapshot.request();
    }

    pub(super) async fn run_v2_if_pending(&self, database: &Database) {
        self.v2_snapshot.run_if_due(database).await;
    }
}
