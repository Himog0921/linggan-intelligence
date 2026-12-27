-- Same accepted, current title/body selection as source_text.sql.
WITH detail AS (
    SELECT d.material_ref,
           CASE WHEN d.title_state='KNOWN' THEN d.title END AS title,
           CASE WHEN d.body_state='KNOWN' THEN d.body_text END AS body
    FROM linggan_material_content_detail d
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE d.content_public_ref=$1
    ORDER BY linggan_material_observed_at(d.observed_at) DESC NULLS LAST,
        d.created_at DESC,d.material_ref DESC LIMIT 1
), finding AS (
    SELECT f.material_ref,CASE WHEN f.title_state='KNOWN' THEN f.title END AS title
    FROM linggan_material_discovery_finding f
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE f.content_public_ref=$1 AND NOT EXISTS(SELECT FROM detail WHERE title IS NOT NULL)
    ORDER BY linggan_material_observed_at(f.observed_at) DESC NULLS LAST,
        f.created_at DESC,f.material_ref DESC LIMIT 1
), material AS (
    SELECT 'title' AS kind,'content_detail' AS source_table,material_ref,title AS raw FROM detail WHERE title IS NOT NULL
    UNION ALL SELECT 'title','discovery_finding',material_ref,title FROM finding WHERE title IS NOT NULL
    UNION ALL SELECT 'body','content_detail',material_ref,body FROM detail WHERE body IS NOT NULL
)
SELECT material.* FROM material
WHERE NOT EXISTS(
    -- A registered excerpt may have been explicitly withdrawn while the raw source remains live.
    -- Sending the entire field would include any such excerpt.
    SELECT FROM insights_research_source_version v
    JOIN insights_research_event w ON w.target_ref=v.evidence_ref AND w.event_kind='source_withdrawn'
    WHERE v.content_public_ref=$1 AND v.source_domain_ref=$2 AND v.kind=material.kind
      AND v.raw_digest=encode(sha256(convert_to(material.raw,'UTF8')),'hex')
      AND NOT EXISTS(SELECT FROM insights_research_event r
        WHERE r.event_kind='source_restored' AND r.before_ref=w.event_ref))
ORDER BY kind DESC
