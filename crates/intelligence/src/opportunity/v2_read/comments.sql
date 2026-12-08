WITH matching AS MATERIALIZED (
    SELECT p.* FROM linggan_opportunity_v2_page_comment p
    WHERE domain_ref=$1 AND problem_ref=$2 AND snapshot_ref=$3 AND (NOT $7 OR is_recent)
), page AS (
    SELECT *, row_number() OVER (ORDER BY CASE WHEN $8 THEN likes END DESC NULLS LAST,
        commented_at DESC NULLS LAST,content_ref,comment_external_id) AS position
    FROM matching
    ORDER BY position LIMIT $5 OFFSET $6
), visible AS (
    SELECT page.*, title.title,
           current.body_text AS body,
           current.body_state IS DISTINCT FROM 'KNOWN'
             OR current.body_text IS DISTINCT FROM original.body_text
             OR EXISTS (SELECT 1 FROM linggan_material_comment_restriction r
                        WHERE (r.content_public_ref,r.comment_external_id)=(page.content_ref,page.comment_external_id)) AS tombstone
    FROM page
    JOIN linggan_material_comment original ON original.material_ref=page.source_material_ref
    LEFT JOIN linggan_material_comment_current current
      ON (current.content_public_ref,current.comment_external_id)=(page.content_ref,page.comment_external_id)
    LEFT JOIN LATERAL (
        SELECT d.title FROM linggan_material_content_detail d
        WHERE d.content_public_ref=page.content_ref AND d.created_at<=$4::timestamptz
        ORDER BY d.created_at DESC,d.material_ref DESC LIMIT 1
    ) title ON true
)
SELECT coalesce(jsonb_agg(jsonb_build_object(
    'commentRef',jsonb_build_object('contentRef',content_ref,'commentExternalId',comment_external_id),
    'text',CASE WHEN NOT tombstone THEN body END,'likes',CASE WHEN NOT tombstone THEN likes END,
    'commentedOn',to_char(commented_at AT TIME ZONE 'Asia/Shanghai','YYYY-MM-DD'),'timeBasis',time_basis,
    'work',jsonb_build_object('workRef',content_ref,'title',title),'tombstone',tombstone
) ORDER BY position),'[]'::jsonb), (SELECT count(*) FROM matching)
FROM visible
