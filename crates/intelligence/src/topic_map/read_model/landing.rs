//! A disposable default-domain projection across API restarts. The HTTP
//! response and the reusable input are published in one transaction.
use super::{
    Entry, SourceRevision, SourceScope, TopicMapQuery, TopicMapReadModel, first_page, generation,
};
use linggan_storage_postgres::Database;
use sqlx::types::Json;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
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
            "INSERT INTO linggan_topic_landing AS l (domain_ref,built_at,revision,body,qualified)
            VALUES($1,clock_timestamp()-$2*interval '1 second',$3,$4,$5)
            ON CONFLICT(singleton) DO UPDATE SET domain_ref=excluded.domain_ref,
            built_at=excluded.built_at,revision=excluded.revision,body=excluded.body,qualified=excluded.qualified
            WHERE l.built_at<excluded.built_at",
        )
        .bind(domain_ref)
        .bind(self.created.elapsed().as_secs_f64())
        .bind(Json((&self.revision, stamp)))
        .bind(body)
        .bind(serde_json::to_vec(&self.qualified).map_err(|e| super::TopicMapError::Source(e.to_string()))?)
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
        let (body, ..) = verified_payload(db, domain, false).await?;
        Some(body)
    }

    // The caller holds the existing single-builder lock. Scope, validation,
    // pagination and topic filtering are shared with an ordinary page build.
    pub(super) async fn restore_entry(&self, db: &Database, domain: Uuid) -> Option<Arc<Entry>> {
        let scope = SourceScope::from_query(&TopicMapQuery {
            domain_ref: Some(domain),
            ..Default::default()
        });
        if self.entries.lock().await.len() >= 4 {
            return None;
        }
        let started = Instant::now();
        let (bytes, revision, stamp, age) = verified_payload(db, domain, true).await?;
        let qualified = serde_json::from_slice(&bytes).ok()?;
        let created = started.checked_sub(Duration::from_secs_f64(age))?;
        if created.elapsed() >= super::MAX_PAGE_AGE {
            return None;
        }
        let entry = Arc::new(Entry {
            revision,
            generation: Some(stamp),
            created,
            verified_from: started,
            qualified,
            views: Default::default(),
        });
        self.entries.lock().await.insert(scope, entry.clone());
        Some(entry)
    }
}

async fn verified_payload(
    db: &Database,
    domain: Uuid,
    inputs: bool,
) -> Option<(Vec<u8>, SourceRevision, generation::Stamp, f64)> {
    // Equality only. With no in-process qualification, even an additive
    // change requires the normal reader. Never reuse across schema changes.
    let mut tx = db.pool().begin().await.ok()?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .ok()?;
    let (Json((baseline, stamp)), body,age) =
            sqlx::query_as::<_, (Json<(SourceRevision, generation::Stamp)>, Vec<u8>, f64)>(
                "SELECT revision,CASE WHEN $2 THEN qualified ELSE body END,EXTRACT(EPOCH FROM now()-built_at)::float8 FROM linggan_topic_landing WHERE domain_ref=$1
             AND built_at BETWEEN now()-interval '300 seconds' AND now()",
            )
            .bind(domain).bind(inputs)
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
    (baseline == digest && age < 300.0).then_some((body, baseline, stamp, age))
}
