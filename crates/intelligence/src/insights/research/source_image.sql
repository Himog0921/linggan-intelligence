SELECT material.materialization_ref,material.storage_key,material.byte_size,current.purpose,
    CASE WHEN current.purpose<>'cover' THEN current.display_ordinal END AS position,
    to_char(coalesce(linggan_material_observed_at(obs.observed_at),p.accepted_at) AT TIME ZONE 'UTC',
            'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_at
FROM LATERAL (
    SELECT o.*,d.disposition FROM linggan_material_media_origin o
    JOIN linggan_runtime_capture_package p USING(package_ref)
    JOIN linggan_runtime_record_disposition d USING(package_ref,record_ordinal)
    WHERE o.content_public_ref=$1 AND o.slot_key=$3 AND o.purpose IN ('cover','body_image','live_photo')
      AND o.created_at<=scope_001_now() AND p.accepted_at<=scope_001_now()
      AND (d.disposition='accepted_for_media_identity' OR (
        o.purpose='cover' AND d.disposition='accepted_for_library_discovery' AND EXISTS (
          SELECT FROM linggan_discovery_cover_media_link link
          JOIN linggan_material_discovery_finding finding USING(material_ref)
          JOIN linggan_runtime_submission_receipt receipt ON receipt.attempt_id=p.attempt_id
          WHERE link.observation_ref=o.observation_ref AND finding.content_public_ref=o.content_public_ref
            AND finding.package_ref=o.package_ref AND finding.record_ordinal=o.record_ordinal
            AND receipt.material_admission='ACCEPTED'
        )
      ))
    ORDER BY (d.disposition='accepted_for_media_identity') DESC,o.source_generation DESC LIMIT 1
) current
JOIN linggan_media_observation obs USING(observation_ref)
JOIN linggan_runtime_capture_package p ON p.package_ref=current.package_ref
JOIN LATERAL (
    SELECT m.materialization_ref,m.blob_sha256,b.storage_key,b.byte_size
    FROM linggan_media_download_attempt a JOIN linggan_media_materialization m USING(download_attempt_ref)
    JOIN linggan_media_blob b ON b.sha256=m.blob_sha256
    WHERE a.media_observation_ref=current.observation_ref AND m.verified_at<=scope_001_now()
      AND b.mime_type IN ('image/jpeg','image/png','image/webp')
    ORDER BY m.verified_at DESC,m.materialization_ref DESC LIMIT 1
) material ON material.blob_sha256=$4
JOIN linggan_media_materialization original_asset ON original_asset.materialization_ref=$2
     AND original_asset.blob_sha256=material.blob_sha256
JOIN linggan_media_download_attempt original_attempt ON original_attempt.download_attempt_ref=original_asset.download_attempt_ref
JOIN linggan_material_media_origin original ON original.observation_ref=original_attempt.media_observation_ref
     AND original.content_public_ref=current.content_public_ref AND original.slot_key=current.slot_key
     AND original.purpose=current.purpose
JOIN linggan_runtime_record_disposition original_disposition ON original_disposition.package_ref=original.package_ref
     AND original_disposition.record_ordinal=original.record_ordinal
WHERE (
    (current.disposition='accepted_for_media_identity'
     AND original_disposition.disposition='accepted_for_media_identity')
    OR (current.disposition='accepted_for_library_discovery' AND material.materialization_ref=$2)
 )
 AND CASE WHEN current.purpose='cover' THEN original.producer_ordinal=current.producer_ordinal
          ELSE original.display_ordinal IS NOT DISTINCT FROM current.display_ordinal END
 AND NOT EXISTS(SELECT FROM linggan_current_material_media_disposition d
     WHERE d.slot_key=current.slot_key OR d.blob_sha256=material.blob_sha256
       OR d.materialization_ref=material.materialization_ref
       OR (d.materialization_ref=$2 AND d.state='WITHDRAWN_OR_RESTRICTED'))
