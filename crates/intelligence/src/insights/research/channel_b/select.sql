SELECT n.need_ref,n.domain_ref,n.work_ref,n.target_key,n.input_basis,n.context_basis,n.detail,
       (n.detail->>'source_ref')::uuid AS source_ref,
       coalesce(history.truncations,0) AS truncations
FROM insights_research_need n
JOIN insights_research_active_scope a ON a.domain_ref=n.domain_ref
 AND a.policy_revision=n.policy_revision AND a.purpose='operating'
JOIN insights_note_semantic_profile p ON p.profile_ref=n.profile_ref AND p.domain_ref=n.domain_ref
 AND p.subject_ref=n.work_ref AND p.source_kind='external_material' AND p.visible
JOIN insights_external_scope s ON s.domain_ref=n.domain_ref AND s.content_public_ref=n.work_ref
 AND s.role='primary'
LEFT JOIN LATERAL(
    SELECT count(*) FILTER(WHERE u.reason='output_truncated') AS truncations,
           count(*) FILTER(WHERE t.state='failed') AS failures,
           bool_or(t.state IN ('running','dispatch_unknown','needs_context','accepted','withheld','planned')) AS stop
    FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref)
    WHERE t.need_ref=n.need_ref AND u.stage=$2
      AND (u.origin=$3 OR ($3='pending' AND $2='comment' AND u.origin='codex_session'
          AND u.state IN ('succeeded','partial') AND t.state IN ('accepted','needs_context')))
      AND ($3='synthetic' OR t.source_ref::text=n.detail->>'source_ref')
) history ON true
WHERE n.lane='B' AND n.question_key='comment_understanding'
  AND n.detail->>'source_ref' IS NOT NULL
  AND ($7::uuid[] IS NULL OR n.profile_ref=ANY($7))
  AND ($1::uuid IS NULL OR n.domain_ref=$1)
  AND ($4::uuid IS NULL OR n.need_ref=$4)
  AND (
    ($3='legacy' AND (n.state='reused' OR (n.state='waiting' AND n.reason='legacy_needs_context')))
    OR ($3='codex_session' AND $2='comment'
        AND (n.state='handed_off' OR (n.state='failed' AND n.reason='legacy_execution_failed'))
        AND EXISTS(SELECT FROM insights_research_policy_revision policy
          WHERE policy.domain_ref=n.domain_ref AND policy.revision=n.policy_revision AND NOT policy.dispatch_enabled)
    )
    OR ($3 IN ('synthetic','pending') AND (
        ($2='comment' AND (n.state='handed_off' OR (n.state='failed' AND n.reason='legacy_execution_failed')))
        OR ($2='discovery' AND n.state NOT IN ('blocked','cancelled','superseded') AND EXISTS(
            SELECT 1 FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref)
            WHERE t.need_ref=n.need_ref AND t.source_ref::text=n.detail->>'source_ref'
              AND u.stage='comment' AND t.state='accepted' AND t.result->>'outcome'='signals'
              AND ($3='synthetic' OR u.origin='legacy')
        ))
    ))
  )
  AND (
    $4::uuid IS NOT NULL OR (
        NOT coalesce(history.stop,false) AND history.failures<5
        AND ($5::uuid IS NULL OR n.need_ref>$5)
    )
  )
ORDER BY n.need_ref LIMIT $6 FOR UPDATE OF n SKIP LOCKED
