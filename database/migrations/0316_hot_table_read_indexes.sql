-- Wave 1 (PR-1A): Add missing lookup indexes on empirically verified hot seq-scan tables.
--
-- Evidence from live pg_stat_user_tables + pg_indexes audit (2026-12-30):
-- 1) linggan_ai_returned_response (981 rows, 3.3B seq_scan): only had PK (invocation_ref);
--    returned.rs polls unreconciled rows (local_state IS NULL ORDER BY received_at) and joins
--    by (invocation_ref, item_ref).
-- 2) linggan_topic_map_binding (191 rows, 659M seq_scan, idx_scan=0): queries DISTINCT ON
--    (topic_ref) ORDER BY topic_ref, version DESC and filters by domain_ref.
-- 3) linggan_material_media_disposition_event (411 rows, 103M seq_scan, idx_scan=0): only had
--    PK (event_ref); linggan_current_material_media_disposition filters by one of four mutually
--    exclusive target keys (CHECK num_nonnulls=1) plus recorded_at/effective_at.
-- 4) insights_ownership_history (1,741 rows, 65M seq_scan): only had PK (platform, native_id,
--    publication_ref); add lookup index on publication_ref.

CREATE INDEX IF NOT EXISTS linggan_ai_returned_response_item_ref_idx
    ON linggan_ai_returned_response (item_ref, invocation_ref);

CREATE INDEX IF NOT EXISTS linggan_ai_returned_response_unreconciled_idx
    ON linggan_ai_returned_response (received_at, item_ref)
    WHERE local_state IS NULL;

CREATE INDEX IF NOT EXISTS linggan_topic_map_binding_topic_version_desc_idx
    ON linggan_topic_map_binding (topic_ref, version DESC)
    INCLUDE (domain_ref, parent_topic_ref);

CREATE INDEX IF NOT EXISTS linggan_topic_map_binding_domain_topic_idx
    ON linggan_topic_map_binding (domain_ref, topic_ref, version DESC);

CREATE INDEX IF NOT EXISTS linggan_material_media_disposition_materialization_idx
    ON linggan_material_media_disposition_event (materialization_ref, recorded_at, effective_at)
    WHERE materialization_ref IS NOT NULL;

CREATE INDEX IF NOT EXISTS linggan_material_media_disposition_derivative_idx
    ON linggan_material_media_disposition_event (derivative_ref, recorded_at, effective_at)
    WHERE derivative_ref IS NOT NULL;

CREATE INDEX IF NOT EXISTS linggan_material_media_disposition_blob_idx
    ON linggan_material_media_disposition_event (blob_sha256, recorded_at, effective_at)
    WHERE blob_sha256 IS NOT NULL;

CREATE INDEX IF NOT EXISTS linggan_material_media_disposition_slot_idx
    ON linggan_material_media_disposition_event (slot_key, recorded_at, effective_at)
    WHERE slot_key IS NOT NULL;

CREATE INDEX IF NOT EXISTS insights_ownership_history_publication_idx
    ON insights_ownership_history (publication_ref);
