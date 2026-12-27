//! A disposable default landing page across API restarts. The warm-up is
//! the only writer. Current reads and non-default filters never use it.
use super::{
    Entry, SourceRevision, SourceScope, TopicMapQuery, TopicMapReadModel, first_page, generation,
};
use linggan_storage_postgres::Database;
use sqlx::types::Json;
use uuid::Uuid;

impl Entry {
    pub(super) async fn publish_landing(
        &self,
        db: &Database,
        domain_ref: Uuid,
    ) -> Result<(), super::TopicMapError> {
        let Some(stamp) = self.generation.as_ref() else {
            return Ok(());
        };
        let query = TopicMapQuery {
            domain_ref: Some(domain_ref),
            ..Default::default()
        };
        let snapshot = self.project(&query).await?;
        let body = first_page(&snapshot)
            .and_then(|v| serde_json::to_vec(&v))
            .map_err(|e| super::TopicMapError::Source(e.to_string()))?;
        // Preserve the existing 300s age limit; never reset it on restore.
        sqlx::query(
            "INSERT INTO linggan_topic_landing AS l (domain_ref,built_at,revision,body)
            VALUES($1,clock_timestamp()-$2*interval '1 second',$3,$4)
            ON CONFLICT(singleton) DO UPDATE SET domain_ref=excluded.domain_ref,
            built_at=excluded.built_at,revision=excluded.revision,body=excluded.body
            WHERE l.built_at<excluded.built_at",
        )
        .bind(domain_ref)
        .bind(self.created.elapsed().as_secs_f64())
        .bind(Json((&self.revision, stamp)))
        .bind(body)
        .execute(db.pool())
        .await?;
        Ok(())
    }
}

impl TopicMapReadModel {
    pub async fn restored_landing(&self, db: &Database, q: &TopicMapQuery) -> Option<Vec<u8>> {
        let domain = q.domain_ref?;
        if q.topic_ref.is_some()
            || q.platform.is_some()
            || q.window_days.is_some()
            || q.overlay.is_some()
            || q.path.is_some()
            || q.include_reference
            || q.reference_window_days.unwrap_or(30) != 30
            || self
                .entries
                .lock()
                .await
                .contains_key(&SourceScope::from_query(q))
            || std::env::var("LINGGAN_TOPIC_MAP_REVISION").as_deref() == Ok("off")
        {
            return None;
        }
        // Equality only. With no in-process qualification, even an additive
        // change requires the normal reader. Never reuse across schema changes.
        let mut tx = db.pool().begin().await.ok()?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .ok()?;
        let (Json((baseline, stamp)), body) =
            sqlx::query_as::<_, (Json<(SourceRevision, generation::Stamp)>, Vec<u8>)>(
                "SELECT revision,body FROM linggan_topic_landing WHERE domain_ref=$1
             AND built_at BETWEEN now()-interval '300 seconds' AND now()",
            )
            .bind(domain)
            .fetch_optional(&mut *tx)
            .await
            .ok()??;
        let current = generation::capture(&mut tx).await.ok()??;
        let tables = stamp.tables_to_scan(&current)?;
        let digest =
            super::source_revision_query_in(&mut tx, false, None, Some((&baseline, tables)), true)
                .await
                .ok()?;
        tx.commit().await.ok()?;
        (baseline == digest).then_some(body)
    }
}
