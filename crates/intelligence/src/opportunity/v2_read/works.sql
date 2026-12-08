WITH matching AS MATERIALIZED (
    SELECT p.* FROM linggan_opportunity_v2_page_work p
    WHERE domain_ref=$1 AND problem_ref=$2 AND snapshot_ref=$3
), page AS (
    SELECT *, row_number() OVER (ORDER BY mentioners DESC NULLS LAST,content_ref) AS position
    FROM matching ORDER BY position LIMIT $5 OFFSET $6
)
SELECT coalesce(jsonb_agg(jsonb_build_object(
    'workRef',page.content_ref,'title',detail.title,
    'author',jsonb_build_object('creatorId',page.creator_id,
                'name',CASE WHEN detail.author_external_id=page.creator_id THEN detail.creator_display_name END),
    'likes',engagement.like_count,'mentioners',page.mentioners,'answer',NULL
) ORDER BY page.position),'[]'::jsonb), (SELECT count(*) FROM matching)
FROM page
LEFT JOIN LATERAL (
    SELECT d.title,d.creator_display_name,d.author_external_id
    FROM linggan_material_content_detail d
    WHERE d.content_public_ref=page.content_ref AND d.created_at<=$4::timestamptz
    ORDER BY d.created_at DESC,d.material_ref DESC LIMIT 1
) detail ON true
LEFT JOIN LATERAL (
    SELECT e.like_count FROM linggan_material_engagement_observation e
    WHERE e.content_public_ref=page.content_ref AND e.created_at<=$4::timestamptz
    ORDER BY e.created_at DESC,e.package_ref DESC,e.source_lane,e.like_count DESC NULLS LAST LIMIT 1
) engagement ON true
