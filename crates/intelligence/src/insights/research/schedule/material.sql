WITH detail AS (
 SELECT CASE WHEN d.title_state='KNOWN' THEN d.title END AS title,
        CASE WHEN d.body_state='KNOWN' THEN d.body_text END AS body
 FROM linggan_material_content_detail d JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 WHERE d.content_public_ref=$1
 ORDER BY linggan_material_observed_at(d.observed_at) DESC NULLS LAST,
     d.created_at DESC,d.material_ref DESC LIMIT 1
), discovery AS (
 SELECT CASE WHEN f.title_state='KNOWN' THEN f.title END AS title
 FROM linggan_material_discovery_finding f JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 WHERE f.content_public_ref=$1
 ORDER BY linggan_material_observed_at(f.observed_at) DESC NULLS LAST,
     f.created_at DESC,f.material_ref DESC LIMIT 1
), media AS (
 SELECT DISTINCT ON(o.slot_key) o.slot_key,o.purpose,o.producer_ordinal,
     o.display_ordinal,o.display_order_state,o.source_generation
 FROM linggan_material_media_origin o JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 JOIN linggan_runtime_record_disposition disposition USING(package_ref,record_ordinal)
 WHERE o.content_public_ref=$1 AND o.purpose IN ('cover','body_image','live_photo')
 ORDER BY o.slot_key,(disposition.disposition='accepted_for_media_identity') DESC,o.source_generation DESC
)
SELECT coalesce((SELECT title FROM detail),(SELECT title FROM discovery)) AS title,
       (SELECT body FROM detail) AS body,
       (SELECT jsonb_agg(jsonb_build_array(t.slot_key,t.reading_ref) ORDER BY t.slot_key)
        FROM insights_transcript t
        WHERE t.content_public_ref=$1 AND EXISTS (
          SELECT FROM jsonb_array_elements(t.blocks) b
          WHERE b->>'kind'<>'gap' AND b->>'contentType' IS DISTINCT FROM 'visual_description'
            AND jsonb_typeof(b->'text')='string' AND btrim(b->>'text')<>'')) AS transcripts,
       coalesce((SELECT jsonb_agg(jsonb_build_array(o.slot_key,o.purpose,o.display_ordinal,
           o.display_order_state,i.blob_sha256)
           ORDER BY o.purpose,o.display_ordinal,o.producer_ordinal,o.slot_key)
        FROM media o LEFT JOIN insights_image i ON i.content_public_ref=$1
          AND i.slot_key=o.slot_key AND i.source_generation=o.source_generation),'[]') AS images
