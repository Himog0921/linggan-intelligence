use super::{MAX_ATTEMPTS, Postgres, Transaction, Uuid};

/// Shared by media scheduling, the ledger and its cover route. The outer publication is `kept`.
pub const OPS_COLLECTED_PREVIEW_SQL: &str = "SELECT materialization.materialization_ref, blob.sha256, blob.mime_type,
        blob.byte_size, blob.storage_key, slot.role, projection.work_order_ref
    FROM linggan_ops_publication_media_projection projection
    JOIN linggan_media_slot slot USING(slot_key)
    JOIN linggan_media_download_attempt attempt ON attempt.media_observation_ref=projection.observation_ref
    JOIN linggan_media_materialization materialization USING(download_attempt_ref)
    JOIN linggan_media_blob blob ON blob.sha256=materialization.blob_sha256
    WHERE projection.publication_ref=kept.publication_ref
      AND projection.publication_version=kept.native_version
      AND EXISTS (
          SELECT 1 FROM linggan_ops_publication_material_projection verified
          WHERE verified.work_order_ref=projection.work_order_ref
            AND verified.publication_ref=projection.publication_ref
            AND verified.publication_version=projection.publication_version
      )
      AND materialization.verified_at IS NOT NULL
      AND slot.role IN ('cover','image')
      AND blob.mime_type IN ('image/jpeg','image/png','image/webp')
      AND NOT EXISTS (
          SELECT 1 FROM linggan_current_material_media_disposition disposition
          WHERE disposition.slot_key=projection.slot_key
             OR disposition.materialization_ref=materialization.materialization_ref
             OR disposition.blob_sha256=materialization.blob_sha256
      )
    ORDER BY (slot.role='cover') DESC, slot.ordinal, projection.created_at DESC, materialization.materialization_ref
    LIMIT 1";

/// First eligible cover (or leading image) of each publication still missing a preview.
/// A leased first image keeps later images in the ordinary queue. After three
/// first images, yield to the oldest due work. Re-syncs do not consume turns.
pub(super) async fn claim_candidate(
    tx: &mut Transaction<'_, Postgres>,
    installation_ref: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "WITH first_images AS (
            SELECT DISTINCT ON (kept.publication_ref) job.work_ref
            FROM linggan_ops_publication_media_projection mp
            JOIN collection_work_order wo ON wo.work_order_ref=mp.work_order_ref
            JOIN linggan_ops_publication kept ON kept.publication_ref=mp.publication_ref
                AND kept.native_version=mp.publication_version
            JOIN linggan_media_slot slot ON slot.slot_key=mp.slot_key
            JOIN linggan_media_acquisition_work job ON job.observation_ref=mp.observation_ref
            JOIN linggan_material_media_origin origin ON origin.observation_ref=job.observation_ref
            WHERE slot.role IN ('cover','image') AND job.component_kind='single'
              AND origin.purpose <> 'live_photo'
              AND coalesce(wo.stop_conditions #>> '{{opsPublicationSync,requiredInstallationRef}}', $2::uuid::text)=$2::uuid::text
              AND NOT EXISTS (SELECT 1 FROM linggan_current_material_media_disposition d
                              WHERE d.slot_key=mp.slot_key)
              AND (job.state='leased' OR (job.state IN ('pending','retry_wait')
                   AND job.next_attempt_at<=scope_001_now() AND job.attempt_count < $1))
              AND kept.merged_into_ref IS NULL AND kept.missing_since_batch_ref IS NULL
              AND (kept.source_system <> 'linggan_native' OR kept.native_record_state='active')
              AND NOT EXISTS (SELECT 1 FROM linggan_ops_publication_cover cover
                              WHERE cover.publication_ref=kept.publication_ref)
              AND NOT EXISTS ({OPS_COLLECTED_PREVIEW_SQL})
            ORDER BY kept.publication_ref, (job.state='leased') DESC,
                     (slot.role='cover') DESC, slot.ordinal, mp.created_at DESC, job.work_ref
         )
         SELECT w.work_ref
         FROM first_images f JOIN linggan_media_acquisition_work w USING(work_ref)
         WHERE w.state IN ('pending','retry_wait') AND w.attempt_count < $1
           AND w.next_attempt_at<=scope_001_now()
           -- Do not read the completion history when the priority lane is empty.
           AND CASE WHEN EXISTS (SELECT 1 FROM first_images) THEN NOT EXISTS (
               SELECT 1 FROM (
                   SELECT observation_ref,completed_at FROM linggan_media_acquisition_work
                   WHERE state='completed' ORDER BY completed_at DESC LIMIT 3
               ) recent
               WHERE EXISTS (
                   SELECT 1 FROM linggan_ops_publication_media_projection mp
                   JOIN linggan_media_slot slot ON slot.slot_key=mp.slot_key
                   WHERE mp.observation_ref=recent.observation_ref
                     AND slot.role IN ('cover','image')
                     AND NOT EXISTS (
                         SELECT 1 FROM linggan_ops_publication_media_projection prior
                         JOIN linggan_media_acquisition_work done USING(observation_ref)
                         JOIN linggan_media_slot earlier ON earlier.slot_key=prior.slot_key
                         WHERE prior.publication_ref=mp.publication_ref
                           AND prior.publication_version=mp.publication_version
                           AND earlier.role IN ('cover','image')
                           AND done.completed_at<recent.completed_at
                     )
               )
               HAVING count(*)=3
           ) ELSE false END
         ORDER BY w.next_attempt_at,w.created_at,w.work_ref
         LIMIT 1 FOR UPDATE OF w SKIP LOCKED"
    )))
    .bind(MAX_ATTEMPTS)
    .bind(installation_ref)
    .fetch_optional(&mut **tx)
    .await
}
