//! Expected pre-dispatch deferrals never leave a phantom running call or consume an attempt.
use super::{ExecutorError, queue::ClaimedItem};
use crate::{
    ai_foundation::store::FoundationError, content_workbench_ai::AiError,
    model_settings::ModelError,
};
use linggan_storage_postgres::Database;

pub(super) async fn topic<F, T>(work: F) -> Result<T, ExecutorError>
where
    F: std::future::Future<Output = Result<T, ExecutorError>>,
{
    match tokio::time::timeout(super::queue::TOPIC_PREPARATION_TIMEOUT, work).await {
        Ok(Err(ExecutorError::Database(sqlx::Error::Database(error))))
            if error.code().as_deref() == Some("P0001")
                && error.message() == "ai_item_stale_owner" =>
        {
            // PostgreSQL rejected the expired claim before admission. Dropping the
            // preparation transaction rolls back reservations and any invocation stamp.
            Err(ExecutorError::TopicPreparationLeaseExpired)
        }
        Ok(result) => result,
        Err(_) => Err(ExecutorError::TopicPreparationTimedOut),
    }
}

pub(super) async fn handle(
    db: &Database,
    item: &ClaimedItem,
    error: ExecutorError,
) -> Result<(), ExecutorError> {
    match error {
        error @ (ExecutorError::TopicPreparationTimedOut
        | ExecutorError::TopicPreparationLeaseExpired) => {
            eprintln!(
                "topic preparation deferred before dispatch: item={} reason={}",
                item.item_ref,
                error.code()
            );
            // The queue's ordinary expired-claim recovery owns the retry.
            Ok(())
        }
        ExecutorError::DailyBudgetExhausted { retry_at } => {
            item.defer_until(db, "daily_budget_exhausted", &retry_at)
                .await
        }
        ExecutorError::Model(ModelError::SecretUnavailable) => {
            item.defer(db, "model_secret_unavailable").await
        }
        ExecutorError::Model(ModelError::InputLimit) => {
            item.skip_unattempted(db, "ai_input_limit_before_dispatch")
                .await
        }
        ExecutorError::Writing(AiError::Model)
        | ExecutorError::Configuration(
            FoundationError::ConfigurationIncomplete
            | FoundationError::NotConnected
            | FoundationError::NotFound,
        ) => item.defer(db, "configuration_unavailable").await,
        // The process may enter drain between a successful claim and prepare's running-only fence.
        // defer itself proves that the same current owner still holds an untouched item lease.
        ExecutorError::FenceLost => item.defer(db, "executor_draining").await,
        error => Err(error),
    }
}
