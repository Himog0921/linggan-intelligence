ALTER TABLE insights_research_source_version
    DROP CONSTRAINT insights_research_source_version_kind_check,
    ADD CONSTRAINT insights_research_source_version_kind_check
        CHECK (kind IN ('title','body','image','comment','transcript'));

-- A transcript cites the latest selected immutable audio reading of verified
-- video bytes. Keep its exact reading only while those bytes and its derivative
-- are still authorized for the same active slot.
CREATE VIEW insights_transcript AS
SELECT u.content_public_ref,u.slot_key,r.reading_ref,r.source_version,
       media.materialization_ref AS current_materialization_ref,r.blocks,r.created_at AS observed_at
FROM linggan_material_unit u
JOIN LATERAL (
    SELECT s.reading_ref,s.source_state,s.source_version
    FROM linggan_material_reading_selection s
    WHERE s.unit_ref=u.unit_ref AND s.created_at<=scope_001_now()
    ORDER BY s.revision DESC LIMIT 1
) selection ON selection.source_state='present'
JOIN linggan_material_reading r ON r.unit_ref=u.unit_ref
    AND r.reading_ref=selection.reading_ref AND r.source_version=selection.source_version
JOIN LATERAL (
    SELECT o.observation_ref,o.purpose
    FROM linggan_material_media_origin o
    JOIN linggan_runtime_capture_package p USING(package_ref)
    JOIN linggan_runtime_record_disposition d USING(package_ref,record_ordinal)
    WHERE o.content_public_ref=u.content_public_ref AND o.slot_key=u.slot_key
      AND o.created_at<=scope_001_now() AND p.accepted_at<=scope_001_now()
      AND d.disposition='accepted_for_media_identity'
    ORDER BY o.source_generation DESC LIMIT 1
) origin ON origin.purpose='video'
JOIN LATERAL (
    SELECT m.materialization_ref,m.blob_sha256
    FROM linggan_media_download_attempt a
    JOIN linggan_media_materialization m USING(download_attempt_ref)
    JOIN linggan_media_blob b ON b.sha256=m.blob_sha256
    WHERE a.media_observation_ref=origin.observation_ref AND m.verified_at<=scope_001_now()
      AND (b.mime_type LIKE 'video/%' OR b.mime_type LIKE 'audio/%')
    ORDER BY m.verified_at DESC,m.materialization_ref DESC LIMIT 1
) media ON true
JOIN linggan_media_materialization original ON original.blob_sha256=media.blob_sha256
    AND original.materialization_ref::text=r.source_version AND original.verified_at<=scope_001_now()
WHERE u.kind='audio' AND r.producer_kind IN ('asr','human_edit')
  AND r.created_at<=scope_001_now()
  AND linggan_dossier_slot_active(u.content_public_ref,u.slot_key,scope_001_now())
  AND NOT EXISTS (
      SELECT FROM linggan_current_material_media_disposition d
      WHERE d.state='WITHDRAWN_OR_RESTRICTED' AND (
          d.slot_key=u.slot_key OR d.blob_sha256=media.blob_sha256
          OR d.materialization_ref IN (original.materialization_ref,media.materialization_ref)
          OR d.derivative_ref=r.derivative_ref
      )
  )
  AND NOT EXISTS (
      SELECT FROM linggan_media_derivative d JOIN linggan_media_ocr_retirement retired
          ON retired.retired_job_ref=d.job_ref
      WHERE d.derivative_ref=r.derivative_ref
  );

-- The selected audio reading changes independently of the original video.
-- Reuse the existing material event key so a transaction records one change.
CREATE FUNCTION insights_transcript_selection_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
    SELECT 'material',u.content_public_ref::text,txid_current()::text,p.domain_ref,u.content_public_ref,p.profile_ref
    FROM linggan_material_unit u
    JOIN insights_note_semantic_profile p ON p.subject_ref=u.content_public_ref AND p.visible
        AND p.source_kind='external_material'
    JOIN insights_research_active_scope s USING(domain_ref)
    JOIN insights_external_scope e ON e.domain_ref=p.domain_ref AND e.content_public_ref=u.content_public_ref
    WHERE u.unit_ref=NEW.unit_ref AND u.kind='audio'
    ON CONFLICT DO NOTHING;
    RETURN NULL;
END $$;

CREATE TRIGGER research_transcript_selection AFTER INSERT ON linggan_material_reading_selection
FOR EACH ROW WHEN (NEW.event IN ('automatic','source_changed','edit','adopt'))
EXECUTE FUNCTION insights_transcript_selection_changed();
