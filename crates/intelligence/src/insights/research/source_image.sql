SELECT i.materialization_ref,b.storage_key,b.byte_size,
    CASE WHEN i.purpose='cover' THEN current.producer_ordinal ELSE i.display_ordinal END AS position,
    to_char(coalesce(linggan_material_observed_at(obs.observed_at),p.accepted_at) AT TIME ZONE 'UTC',
            'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_at
FROM insights_image i
JOIN linggan_material_media_origin current ON current.slot_key=i.slot_key
     AND current.source_generation=i.source_generation
JOIN linggan_media_observation obs USING(observation_ref)
JOIN linggan_runtime_capture_package p ON p.package_ref=current.package_ref
JOIN linggan_media_blob b ON b.sha256=i.blob_sha256
JOIN linggan_media_materialization original_asset ON original_asset.materialization_ref=$2
     AND original_asset.blob_sha256=i.blob_sha256
JOIN linggan_media_download_attempt original_attempt ON original_attempt.download_attempt_ref=original_asset.download_attempt_ref
JOIN linggan_material_media_origin original ON original.observation_ref=original_attempt.media_observation_ref
     AND original.content_public_ref=i.content_public_ref AND original.slot_key=i.slot_key
     AND original.purpose=i.purpose
WHERE i.content_public_ref=$1 AND i.slot_key=$3
 AND i.blob_sha256=$4 AND (i.purpose='cover' OR i.display_ordinal>0)
 AND CASE WHEN i.purpose='cover' THEN original.producer_ordinal=current.producer_ordinal
          ELSE original.display_ordinal=i.display_ordinal END
 AND NOT EXISTS(SELECT FROM linggan_current_material_media_disposition d
     WHERE d.materialization_ref=$2 AND d.state='WITHDRAWN_OR_RESTRICTED')
 AND NOT EXISTS(SELECT FROM linggan_material_media_origin o
     JOIN linggan_runtime_record_disposition a USING(package_ref,record_ordinal)
     WHERE o.content_public_ref=i.content_public_ref AND o.slot_key=i.slot_key
      AND o.source_generation>i.source_generation AND a.disposition='accepted_for_media_identity')
