-- Select accepted current source before checking availability. The original
-- observation can survive an identical recapture in the same source table.
WITH detail AS MATERIALIZED (
    SELECT d.material_ref,
           CASE WHEN $3='title' AND d.title_state='KNOWN' THEN d.title
                WHEN $3='body' AND d.body_state='KNOWN' THEN d.body_text END AS raw_text
    FROM linggan_material_content_detail d
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE d.content_public_ref=$1
    ORDER BY linggan_material_observed_at(d.observed_at) DESC NULLS LAST,
             d.created_at DESC,d.material_ref DESC LIMIT 1
), current_text AS (
    SELECT material_ref,raw_text,'content_detail' AS source_table FROM detail WHERE raw_text IS NOT NULL
    UNION ALL
    SELECT observation.material_ref,observation.raw_text,'discovery_finding'
    FROM LATERAL (
        SELECT f.material_ref,CASE WHEN f.title_state='KNOWN' THEN f.title END AS raw_text
        FROM linggan_material_discovery_finding f
        JOIN insights_accepted_record a USING(package_ref,record_ordinal)
        WHERE f.content_public_ref=$1 AND $3='title'
          AND NOT EXISTS(SELECT FROM detail WHERE raw_text IS NOT NULL)
        ORDER BY linggan_material_observed_at(f.observed_at) DESC NULLS LAST,
                 f.created_at DESC,f.material_ref DESC LIMIT 1
    ) observation
), original AS (
    SELECT CASE WHEN $3='title' AND d.title_state='KNOWN' THEN d.title
                WHEN $3='body' AND d.body_state='KNOWN' THEN d.body_text END AS raw_text,
           'content_detail' AS source_table,
           coalesce(linggan_material_observed_at(d.observed_at),a.accepted_at) AS observed_at,d.published_at AS occurred_at
    FROM linggan_material_content_detail d JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE d.content_public_ref=$1 AND d.material_ref=$2 AND $4='content_detail'
    UNION ALL
    SELECT CASE WHEN f.title_state='KNOWN' THEN f.title END,'discovery_finding',
           coalesce(linggan_material_observed_at(f.observed_at),a.accepted_at),NULL::timestamptz
    FROM linggan_material_discovery_finding f JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE f.content_public_ref=$1 AND f.material_ref=$2 AND $3='title' AND $4='discovery_finding'
)
SELECT o.raw_text,
       to_char(o.observed_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_at,
       to_char(o.occurred_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS occurred_at
FROM original o JOIN current_text c USING(raw_text,source_table)
