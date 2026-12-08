, automation_candidates AS (
  SELECT q.content_public_ref, q.comment_external_id, q.material_ref, package.accepted_at,
         original.selection_ref IS NOT NULL AS is_retry,
         package.accepted_at >= $2::timestamptz - interval '24 hours' AS recent
  FROM qualified q
  JOIN linggan_material_comment_first_admission first USING (content_public_ref, comment_external_id)
  JOIN linggan_runtime_capture_package package ON package.package_ref = first.first_package_ref
  LEFT JOIN linggan_comment_research_selection_target original
    ON original.domain_ref=$1 AND original.work_ref=q.content_public_ref
   AND original.comment_external_id=q.comment_external_id AND NOT original.is_retry
  WHERE q.exclusion_reason IS NULL AND q.observation_role = 'primary' AND NOT q.in_progress
    AND q.effective_raw_same IS DISTINCT FROM true
    AND package.accepted_at >= $6::timestamptz AND package.accepted_at <= $2::timestamptz
    AND (
        original.selection_ref IS NULL OR ($8::boolean AND EXISTS (
            SELECT 1 FROM linggan_comment_research_automatic_retry_source eligible
            WHERE eligible.domain_ref=$1 AND eligible.work_ref=q.content_public_ref
              AND eligible.comment_external_id=q.comment_external_id
        ) AND NOT EXISTS (
            SELECT 1 FROM linggan_comment_research_selection_target retry
            WHERE retry.domain_ref=$1 AND retry.work_ref=q.content_public_ref
              AND retry.comment_external_id=q.comment_external_id AND retry.is_retry
        ))
    )
), by_work AS (
  SELECT *, min(accepted_at) OVER (PARTITION BY recent, content_public_ref) AS work_first
  FROM automation_candidates
), ranked AS (
  SELECT *, row_number() OVER (
    PARTITION BY recent ORDER BY work_first, content_public_ref, accepted_at, comment_external_id
  ) AS lane_position
  FROM by_work
)
SELECT content_public_ref, comment_external_id, material_ref, is_retry
FROM ranked
-- Reserve every fourth position for history while both lanes have entries. A shorter
-- lane leaves gaps in the sort keys, so the other lane can fill the remaining limit.
ORDER BY CASE WHEN recent THEN lane_position + (lane_position - 1) / 3 ELSE lane_position * 4 END
LIMIT $7
