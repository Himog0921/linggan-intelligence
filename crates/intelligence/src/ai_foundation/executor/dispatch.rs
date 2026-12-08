//! A lost item lease stops publication; it does not discard an already-started bounded call.
use super::queue::ClaimedItem;
use crate::{
    ai_foundation::TaskKey,
    pi_adapter::{PiAdapter, PiRequest, PiResponse},
};
use linggan_storage_postgres::Database;
use std::time::Duration;

pub(super) async fn call(
    db: &Database,
    item: &ClaimedItem,
    adapter: &PiAdapter,
    request: &PiRequest,
) -> Option<PiResponse> {
    call_with_submitted(db, item, adapter, request, None).await
}

pub(super) async fn call_with_submitted(
    db: &Database,
    item: &ClaimedItem,
    adapter: &PiAdapter,
    request: &PiRequest,
    submitted: Option<tokio::sync::oneshot::Sender<()>>,
) -> Option<PiResponse> {
    let response = adapter.call_with_submitted(
        request,
        submitted,
        item.task_key == TaskKey::CommentUnderstanding,
    );
    let renewal = async {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            match item.renew(db).await {
                Ok(()) => {}
                Err(error) if error.is_database() => {}
                Err(_) => break,
            }
        }
    };
    tokio::pin!(response, renewal);
    tokio::select! {
        result = &mut response => result.ok(),
        _ = &mut renewal => response.await.ok(),
    }
}

/// Runs a bounded local step (an embedding request) under the same 5-second lease renewal as a
/// provider call, so a slow or cold runtime cannot let the item's lease lapse and be recovered
/// and prepared twice. A lost lease does not abort the step; later fenced writes reject it.
pub(super) async fn renewing<F: std::future::Future>(
    db: &Database,
    item: &ClaimedItem,
    work: F,
) -> F::Output {
    let renewal = async {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            match item.renew(db).await {
                Ok(()) => {}
                Err(error) if error.is_database() => {}
                Err(_) => break,
            }
        }
    };
    tokio::pin!(work, renewal);
    tokio::select! {
        result = &mut work => result,
        _ = &mut renewal => work.await,
    }
}
