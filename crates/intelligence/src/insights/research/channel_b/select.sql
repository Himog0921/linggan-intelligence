SELECT n.need_ref,n.domain_ref,n.work_ref,n.target_key,n.input_basis,n.context_basis,n.detail,n.policy_revision,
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
           bool_or(t.state IN ('running','dispatch_unknown','planned')
                   OR (t.state IN ('accepted','needs_context') AND (
                        $2<>'comment' OR $3='synthetic' OR ($3='legacy'
                          AND t.result_ref::text=n.detail#>>'{legacy,request_ref}'
                          AND t.invocation_ref::text=n.detail#>>'{legacy,invocation_ref}'
                          AND t.parent_source_ref IS NOT DISTINCT FROM (n.detail#>>'{context,source_ref}')::uuid)
                   ))
                   OR (t.state='withheld' AND ($3<>'production' OR t.reason IN ('input_over_limit','contact_review_required')))) AS stop
    FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref)
    WHERE t.need_ref=n.need_ref AND u.stage=$2
      AND u.origin=$3
      AND u.method=CASE WHEN $2='comment' THEN 'comment-understanding.v1' ELSE 'reader-discovery.r2.1.v1' END
      AND CASE
        WHEN $3 IN ('pending','production') THEN insights_comment_b_same_source(t.source_ref,(n.detail->>'source_ref')::uuid)
        WHEN $3='synthetic' THEN true
        ELSE t.source_ref::text=n.detail->>'source_ref'
      END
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
        AND NOT EXISTS(SELECT FROM insights_research_dispatch_active_scope approval
          WHERE approval.domain_ref=n.domain_ref AND approval.work_ref=n.work_ref
            AND approval.policy_revision=n.policy_revision AND approval.lane='comment_unit'
            AND approval.method='comment-understanding.v1')
        AND NOT EXISTS(
          SELECT FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref)
          WHERE t.need_ref=n.need_ref AND u.stage='comment' AND u.origin='production'
            AND u.method='comment-understanding.v1'
            AND (t.state IN ('running','dispatch_unknown') OR (
              t.state IN ('accepted','needs_context') AND EXISTS(
                SELECT FROM insights_research_dispatch_receipt receipt
                WHERE receipt.job_ref=u.unit_ref AND receipt.state='returned'
              )
            ))
            AND insights_comment_b_same_source(t.source_ref,(n.detail->>'source_ref')::uuid)
        )
    )
    OR ($3 IN ('synthetic','pending','production') AND (
        ($2='comment' AND (n.state='handed_off' OR (n.state='failed' AND n.reason='legacy_execution_failed')))
        OR ($2='discovery' AND n.state NOT IN ('blocked','cancelled','superseded') AND EXISTS(
            SELECT 1 FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref)
            WHERE t.need_ref=n.need_ref
              AND u.stage='comment' AND t.state='accepted' AND t.result->>'outcome'='signals'
              AND CASE WHEN $3='synthetic' THEN t.source_ref::text=n.detail->>'source_ref'
                  ELSE u.origin IN ('legacy','production','codex_session')
                    AND u.method='comment-understanding.v1'
                    AND insights_comment_b_same_source(t.source_ref,(n.detail->>'source_ref')::uuid)
              END
        ))
    ))
  )
  AND (
    $4::uuid IS NOT NULL OR (
        NOT coalesce(history.stop,false) AND history.failures<5
        AND ($5::uuid IS NULL OR n.need_ref>$5)
        AND ($3<>'production' OR EXISTS(
          SELECT FROM insights_research_dispatch_active_scope approval
          WHERE approval.domain_ref=n.domain_ref AND approval.work_ref=n.work_ref
            AND approval.policy_revision=n.policy_revision
            AND approval.lane=CASE WHEN $2='comment' THEN 'comment_unit' ELSE 'comment_discovery' END
            -- One attempt per approved target and stage, even when the next
            -- packet has different siblings. A later approval may retry a known failure.
            AND NOT EXISTS (
              SELECT FROM insights_research_dispatch_job j
              JOIN insights_comment_b_unit_target prior ON prior.unit_ref=j.job_ref
              WHERE j.approval_ref=approval.approval_ref AND j.lane=approval.lane
                AND j.work_ref=n.work_ref
                AND insights_comment_b_same_source(prior.source_ref,(n.detail->>'source_ref')::uuid)
            )
            AND approval.method=CASE WHEN $2='comment' THEN 'comment-understanding.v1' ELSE 'reader-discovery.r2.1.v1' END
        ))
    )
  )
ORDER BY n.need_ref LIMIT $6 FOR UPDATE OF n SKIP LOCKED
