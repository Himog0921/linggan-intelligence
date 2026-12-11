-- Replace the correlated LEFT JOIN LATERAL scan in linggan_comment_problem_current with a
-- single set-based GROUP BY aggregation over linggan_comment_problem_support.
-- Preserves exact columns, types, and semantics (0-row diff verified) while eliminating
-- O(problems * support) nested-loop lookups on opportunity week/queue reads.
CREATE OR REPLACE VIEW linggan_comment_problem_current AS
SELECT d.problem_ref,
       d.definition_ref,
       d.domain_ref,
       d.label,
       d.actor,
       d.goal,
       d.barrier,
       d.context,
       COALESCE(s.signal_count, 0::bigint) AS signal_count,
       COALESCE(s.comment_count, 0::bigint) AS comment_count,
       COALESCE(s.author_count, 0::bigint) AS author_count,
       COALESCE(s.work_count, 0::bigint) AS work_count,
       s.last_researched_at,
       CASE
           WHEN COALESCE(s.author_count, 0::bigint) >= 2 THEN 'formal'::text
           ELSE 'candidate'::text
       END AS state
FROM linggan_comment_problem_definition d
JOIN linggan_comment_problem_resolution r
  ON r.problem_ref = d.problem_ref AND r.current_ref = d.problem_ref
LEFT JOIN (
    SELECT support.problem_ref,
           count(*) AS signal_count,
           count(DISTINCT ROW(support.work_ref, support.comment_external_id)) AS comment_count,
           count(DISTINCT ROW(support.platform, support.author_external_id))
               FILTER (WHERE support.author_external_id IS NOT NULL) AS author_count,
           count(DISTINCT support.work_ref) AS work_count,
           max(support.researched_at) AS last_researched_at
    FROM linggan_comment_problem_support support
    GROUP BY support.problem_ref
) s ON s.problem_ref = d.problem_ref;
