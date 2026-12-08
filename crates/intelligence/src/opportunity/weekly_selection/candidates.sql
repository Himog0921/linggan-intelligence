WITH verified AS MATERIALIZED (
    SELECT snapshot_ref
    FROM linggan_opportunity_v2_snapshot_validation
    WHERE domain_ref = $1 AND NOT projection_pending
      AND verified_at >= ($2::date::timestamp AT TIME ZONE 'Asia/Shanghai')
      AND verified_at BETWEEN $3::timestamptz - make_interval(mins => $5) AND $3::timestamptz
      AND source_signature = linggan_opportunity_v2_source_signature($1)
), cooldown_terms AS (
    SELECT resolution.current_ref AS problem_ref, d.week +
        CASE WHEN EXISTS (
            SELECT 1 FROM linggan_opportunity_v2_correction_state c
            WHERE c.pick_ref=d.decision_ref AND c.active AND c.correction_reason='recently_done'
        ) THEN $6::integer ELSE $4::integer END AS until
    FROM linggan_opportunity_v2_decision d
    JOIN linggan_comment_problem_resolution resolution USING (problem_ref)
    WHERE d.domain_ref=$1 AND d.result IN ('picked','backfilled')
      AND d.week < $2::date AND d.week > $2::date - $6::integer
), cooldown AS (
    SELECT problem_ref, max(until) AS until FROM cooldown_terms
    WHERE until > $2::date GROUP BY problem_ref
), live_voices AS (
    SELECT problem_ref, bool_or(readable_ref IS NOT NULL AND NOT tombstone) AS has_live_voice
    FROM linggan_opportunity_v2_snapshot_voice WHERE domain_ref = $1 GROUP BY problem_ref
)
SELECT s.problem_ref, s.snapshot_ref, s.rank_position, s.total,
       s.recent_new, s.works, to_char(cooldown.until, 'YYYY-MM-DD') AS ineligible_until,
       coalesce(live_voices.has_live_voice, false) AS has_live_voice,
       jsonb_build_object('kind', s.kind, 'externalCount', s.external_count,
           'externalTopLikes', s.external_top_likes, 'ownCount', s.own_count,
           'ownTopReads', s.own_top_reads) AS gap
FROM linggan_opportunity_v2_snapshot s
JOIN verified USING (snapshot_ref)
JOIN linggan_opportunity_v2_current_problem problem USING (problem_ref, domain_ref)
LEFT JOIN cooldown USING (problem_ref)
LEFT JOIN live_voices USING (problem_ref)
WHERE s.domain_ref = $1
ORDER BY s.rank_position NULLS LAST, s.problem_ref
