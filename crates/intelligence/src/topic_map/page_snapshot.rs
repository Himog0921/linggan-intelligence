//! Bounded readers of the same PostgreSQL snapshot as the page's source fingerprint.
use crate::ai_foundation::content_understanding::CoreHistory;
use linggan_storage_postgres::Database;
use sqlx::{Postgres, Transaction};
use std::{collections::BTreeMap, future::Future, sync::Arc, time::Duration};
use tokio::task::JoinSet;

#[derive(Clone)]
pub(crate) struct PageSnapshot {
    readers: Database,
    import_sql: Arc<str>,
    pub(crate) history: Arc<CoreHistory>,
}

impl PageSnapshot {
    pub(super) const MAX_READERS: usize = 7;

    pub(super) fn reader_pool(database: &Database) -> Database {
        database.dedicated(Self::MAX_READERS as u32, Duration::from_secs(5))
    }

    pub(crate) async fn export(
        tx: &mut Transaction<'_, Postgres>,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        let snapshot: String = sqlx::query_scalar("SELECT quote_literal(pg_export_snapshot())")
            .fetch_one(&mut **tx)
            .await?;
        Ok(Self {
            readers: db.clone(),
            history: Arc::default(),
            import_sql: Arc::from(format!("SET TRANSACTION SNAPSHOT {snapshot}")),
        })
    }

    pub(crate) async fn begin(&self) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
        let mut tx = self.readers.pool().begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        // PostgreSQL supplies and quotes the identifier. The exporter stays open until the readers exit.
        sqlx::query(sqlx::AssertSqlSafe(self.import_sql.as_ref()))
            .execute(&mut *tx)
            .await?;
        // Cancelling a Rust task queues a rollback but an already dispatched
        // query can still hold the connection. Bound both SQL and lock waits.
        sqlx::query("SET LOCAL statement_timeout='12s'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SET LOCAL lock_timeout='2s'")
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    pub(crate) async fn read_ordered<Input, Output, Error, Read, ReadFuture>(
        &self,
        inputs: impl IntoIterator<Item = Input>,
        read: Read,
    ) -> Result<Vec<Output>, Error>
    where
        Input: Send + 'static,
        Output: Send + 'static,
        Error: From<sqlx::Error> + Send + 'static,
        Read: Fn(PageSnapshot, Input) -> ReadFuture,
        ReadFuture: Future<Output = Result<Output, Error>> + Send + 'static,
    {
        let mut inputs = inputs.into_iter().enumerate();
        let mut pending = JoinSet::new();
        let mut completed = BTreeMap::new();
        loop {
            while pending.len() < Self::MAX_READERS {
                let Some((index, input)) = inputs.next() else {
                    break;
                };
                let read = read(self.clone(), input);
                pending.spawn(async move { read.await.map(|output| (index, output)) });
            }
            let Some(result) = pending.join_next().await else {
                return Ok(completed.into_values().collect());
            };
            let (index, output) = result.map_err(|error| {
                sqlx::Error::Protocol(format!("topic map page reader failed: {error}"))
            })??;
            completed.insert(index, output);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use linggan_storage_postgres::testing::isolated_proof_schema;

    #[tokio::test]
    #[ignore = "requires disposable synthetic PostgreSQL proof"]
    async fn topic_page_readers_keep_exported_visibility_and_order() {
        let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").expect("disposable proof URL");
        let db = isolated_proof_schema(
            &url,
            "topic_page_readers",
            "CREATE TABLE probe (value integer); INSERT INTO probe VALUES (1);",
        )
        .await
        .unwrap();
        let mut tx = db.pool().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .unwrap();
        let readers = PageSnapshot::reader_pool(&db);
        let snapshot = PageSnapshot::export(&mut tx, &readers).await.unwrap();
        sqlx::query("INSERT INTO probe VALUES (2)")
            .execute(db.pool())
            .await
            .unwrap();
        let reads = snapshot
            .read_ordered(
                0..PageSnapshot::MAX_READERS + 1,
                |snapshot, index| async move {
                    let mut reader = snapshot.begin().await?;
                    let (count, statement_timeout, lock_timeout): (i64, String, String) =
                        sqlx::query_as("SELECT count(*), current_setting('statement_timeout'), current_setting('lock_timeout') FROM probe")
                            .fetch_one(&mut *reader)
                            .await?;
                    assert_eq!(statement_timeout, "12s");
                    assert_eq!(lock_timeout, "2s");
                    reader.commit().await?;
                    Ok::<_, sqlx::Error>((index, count))
                },
            )
            .await
            .unwrap();
        assert_eq!(
            reads,
            (0..PageSnapshot::MAX_READERS + 1)
                .map(|i| (i, 1))
                .collect::<Vec<_>>()
        );
        tx.commit().await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM probe")
            .fetch_one(db.pool())
            .await
            .unwrap();
        assert_eq!(count, 2);
    }
}
