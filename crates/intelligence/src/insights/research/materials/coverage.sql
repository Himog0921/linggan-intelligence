WITH work AS (
 SELECT p.subject_ref,p.domain_ref,e.facts,w.platform,nullif(btrim(author.author_external_id),'') AS author_id
 FROM insights_note_semantic_profile p
 JOIN insights_semantic_evaluation e USING(evaluation_ref)
 JOIN linggan_material_content w ON w.public_ref=p.subject_ref
 LEFT JOIN LATERAL (
   SELECT author_external_id FROM linggan_material_content_author_at(w.public_ref,scope_001_now()) LIMIT 1
 ) author ON true
 WHERE p.profile_ref=$1
), latest AS (
 SELECT DISTINCT ON(c.comment_external_id)
    c.comment_external_id,c.material_ref,c.content_public_ref,c.author_external_id,c.body_state,c.body_text,
    c.root_comment_external_id,c.parent_comment_external_id,w.domain_ref,w.platform,w.author_id,
    linggan_material_confirmed_reply_target(c.parent_comment_external_id,
      c.root_comment_external_id,c.parent_identity_source_field) AS parent_key
 FROM work w JOIN linggan_material_comment c ON c.content_public_ref=w.subject_ref
 JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 WHERE nullif(btrim(c.comment_external_id),'') IS NOT NULL
 ORDER BY c.comment_external_id,linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
          c.created_at DESC,c.material_ref DESC
), current_comments AS (
 SELECT c.* FROM latest c
 WHERE NOT EXISTS(SELECT FROM linggan_material_comment_restriction r WHERE r.content_public_ref=c.content_public_ref
     AND r.comment_external_id IN (c.comment_external_id,c.root_comment_external_id,c.parent_comment_external_id))
), targets AS (
 SELECT DISTINCT ON(n.target_key) n.target_key,n.state,t.state AS processed
 FROM insights_research_need n JOIN current_comments c ON c.comment_external_id=n.target_key
 -- Pausing incremental consumption does not erase accepted reviews from the current policy.
 JOIN insights_research_policy_revision s ON s.domain_ref=n.domain_ref AND s.revision=n.policy_revision
 AND s.read_enabled AND s.purpose='operating'
 AND NOT EXISTS(SELECT FROM insights_research_policy_revision newer
                WHERE newer.domain_ref=s.domain_ref AND newer.revision>s.revision)
 LEFT JOIN LATERAL (
   SELECT t.state,u.origin FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref)
   WHERE t.need_ref=n.need_ref AND u.stage='comment'
    AND ((u.origin='legacy' AND t.source_ref=c.material_ref)
      OR (u.origin='codex_session' AND u.method='comment-understanding.v1'
        AND u.domain_ref=c.domain_ref AND u.work_ref=c.content_public_ref AND u.state IN ('succeeded','partial')
        AND t.state IN ('accepted','needs_context') AND t.binding_ref IS NULL
        AND t.result_ref IS NULL AND t.invocation_ref IS NULL
        AND t.result->>'contract'='comment-study.semantic.v2'
        AND n.detail->>'cleaner_version'=$2
        AND c.body_state='KNOWN' AND c.author_id IS NOT NULL
        AND c.author_id IS DISTINCT FROM nullif(btrim(c.author_external_id),'')
        AND insights_comment_b_same_source(t.source_ref,c.material_ref)
        AND insights_comment_b_same_source(t.source_ref,(n.detail->>'source_ref')::uuid)
        AND u.input_fingerprint=encode(sha256(convert_to(
            format('["comment-understanding.v1","%s","%s","%s","%s"]',
                   n.need_ref,t.source_ref,n.input_basis,n.context_basis),'UTF8')),'hex')
        AND NOT EXISTS(SELECT FROM insights_first_party_author own
          WHERE own.platform=c.platform AND btrim(own.platform_user_id)=btrim(c.author_external_id))
        AND (n.detail->'context'->>'type'='none' OR EXISTS(
            SELECT FROM current_comments parent
            WHERE parent.comment_external_id=c.parent_key AND parent.root_comment_external_id=c.root_comment_external_id
              AND parent.body_state='KNOWN' AND parent.body_text IS NOT NULL
              AND parent.author_id IS DISTINCT FROM nullif(btrim(parent.author_external_id),'')
              AND insights_comment_b_same_source(parent.material_ref,(n.detail->'context'->>'source_ref')::uuid)
              AND (t.parent_source_ref IS NULL OR insights_comment_b_same_source(parent.material_ref,t.parent_source_ref))
              AND NOT EXISTS(SELECT FROM insights_first_party_author own
                WHERE own.platform=parent.platform AND btrim(own.platform_user_id)=btrim(parent.author_external_id))
        ))
        AND NOT EXISTS(
            SELECT FROM insights_research_source_version source
            JOIN insights_research_event ev ON ev.target_ref=source.evidence_ref AND ev.event_kind='source_withdrawn'
            WHERE source.source_domain_ref=c.domain_ref AND source.content_public_ref=c.content_public_ref
              AND source.kind='comment' AND source.stable_key IN (c.comment_external_id,c.parent_key)
              AND (insights_comment_b_same_source(source.source_ref,t.source_ref)
                OR insights_comment_b_same_source(source.source_ref,(n.detail->'context'->>'source_ref')::uuid))
              AND NOT EXISTS(SELECT FROM insights_research_event restored
                  WHERE restored.event_kind='source_restored' AND restored.before_ref=ev.event_ref)
        ))
      OR (u.origin='production' AND insights_comment_b_same_source(t.source_ref,c.material_ref)
       AND (t.state NOT IN ('accepted','needs_context') OR EXISTS(
            SELECT FROM insights_research_dispatch_receipt receipt
            WHERE receipt.job_ref=u.unit_ref AND receipt.state='returned'))))
   ORDER BY u.created_at DESC,u.unit_ref DESC LIMIT 1
 ) t ON true
 WHERE n.profile_ref=$1 AND n.lane='B' AND n.state NOT IN ('superseded','cancelled','blocked')
   AND (c.material_ref::text=n.detail->>'source_ref' OR t.origin='codex_session')
 ORDER BY n.target_key,n.updated_at DESC,n.need_ref DESC
)
SELECT jsonb_build_object(
 'platform_total',w.facts->>'comment_count',
 'collected',(SELECT nullif(count(*),0) FROM current_comments),
 'sampled',w.facts->'sampled_comment_count',
 'input_targets',NULLIF(count(t.target_key),0),
 'reviewed',CASE WHEN count(t.target_key)>0 THEN count(*) FILTER(WHERE processed IN ('accepted','needs_context')) END,
 'usable',NULL,'recognizable_readers',NULL,'same_topic_support',NULL,
 'waiting_context',CASE WHEN count(t.target_key)>0 THEN count(*) FILTER(WHERE t.state='waiting' OR processed='needs_context') END,
 'failed',CASE WHEN count(t.target_key)>0 THEN count(*) FILTER(WHERE t.state='failed' OR processed='failed') END
) FROM work w LEFT JOIN targets t ON true GROUP BY w.facts
