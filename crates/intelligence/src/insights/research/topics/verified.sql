-- The phase-I count and sample never stand in for individually reviewed
-- utterances. Match each accepted signal to the latest authorized observation.
WITH profiles AS (
    SELECT p.profile_ref,p.domain_ref,p.subject_ref,w.platform,btrim(author.author_external_id) AS author_id
    FROM insights_note_semantic_profile p
    JOIN linggan_material_content w ON w.public_ref=p.subject_ref
    CROSS JOIN LATERAL (
      SELECT author_external_id FROM linggan_material_content_author_at(w.public_ref,scope_001_now()) LIMIT 1
    ) author
    WHERE p.profile_ref=ANY($1) AND nullif(btrim(author.author_external_id),'') IS NOT NULL
), latest AS (
    SELECT DISTINCT ON(p.profile_ref,c.comment_external_id)
           p.*, c.comment_external_id, c.material_ref, c.author_external_id, c.body_state, c.body_text,
           c.root_comment_external_id,c.parent_comment_external_id,c.parent_identity_source_field,c.is_reply,
           linggan_material_confirmed_reply_target(c.parent_comment_external_id,
               c.root_comment_external_id,c.parent_identity_source_field) AS parent_key
    FROM profiles p
    JOIN linggan_material_comment c ON c.content_public_ref=p.subject_ref
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE nullif(btrim(c.comment_external_id),'') IS NOT NULL
    ORDER BY p.profile_ref,c.comment_external_id,linggan_material_observed_at(c.observed_at) DESC NULLS LAST,c.created_at DESC,c.material_ref DESC
), decisions AS (
    SELECT DISTINCT ON(c.profile_ref,c.comment_external_id) c.*, n.detail, t.result, u.origin,
        reviewed.material_ref AS reviewed_ref,t.parent_source_ref AS reviewed_parent_ref
    FROM latest c
    JOIN insights_research_need n ON n.profile_ref=c.profile_ref AND n.target_key=c.comment_external_id
        AND n.domain_ref=c.domain_ref AND n.work_ref=c.subject_ref
        AND n.lane='B' AND n.question_key='comment_understanding'
        AND n.state NOT IN ('superseded','blocked','cancelled')
    JOIN insights_comment_b_unit_target t ON t.need_ref=n.need_ref AND t.state IN ('accepted','needs_context')
    JOIN insights_comment_b_unit u USING(unit_ref)
    -- An unchanged recapture still carries the accepted review of this same utterance.
    JOIN linggan_material_comment reviewed ON reviewed.material_ref=t.source_ref
        AND reviewed.content_public_ref=c.subject_ref AND reviewed.comment_external_id=c.comment_external_id
        AND reviewed.body_state='KNOWN' AND reviewed.body_text=c.body_text
        AND reviewed.root_comment_external_id=c.root_comment_external_id AND reviewed.is_reply=c.is_reply
        AND reviewed.parent_comment_external_id IS NOT DISTINCT FROM c.parent_comment_external_id
        AND reviewed.parent_identity_source_field IS NOT DISTINCT FROM c.parent_identity_source_field
        AND nullif(btrim(reviewed.author_external_id),'') IS NOT DISTINCT FROM nullif(btrim(c.author_external_id),'')
    WHERE (t.source_ref::text=n.detail->>'source_ref' OR (u.origin IN ('legacy','production','codex_session')
       AND insights_comment_b_same_source(t.source_ref,(n.detail->>'source_ref')::uuid)))
      AND u.domain_ref=c.domain_ref AND u.work_ref=c.subject_ref
      AND u.stage='comment' AND u.method='comment-understanding.v1' AND u.state IN ('succeeded','partial')
      AND (
          (u.origin='legacy' AND t.binding_ref IS NOT NULL)
          OR (u.origin='production' AND EXISTS(
               SELECT FROM insights_research_dispatch_receipt receipt
               WHERE receipt.job_ref=u.unit_ref AND receipt.state='returned'))
          OR (u.origin='codex_session' AND t.binding_ref IS NULL
              AND t.result_ref IS NULL AND t.invocation_ref IS NULL
              AND EXISTS(SELECT FROM insights_research_policy_revision policy
                         WHERE policy.domain_ref=n.domain_ref AND policy.revision=n.policy_revision
                           AND policy.purpose='operating' AND policy.read_enabled
                           AND NOT EXISTS(SELECT FROM insights_research_policy_revision newer
                               WHERE newer.domain_ref=policy.domain_ref AND newer.revision>policy.revision))
              AND u.input_fingerprint=encode(sha256(convert_to(
                  format('["comment-understanding.v1","%s","%s","%s","%s"]',
                         n.need_ref,t.source_ref,n.input_basis,n.context_basis),'UTF8')),'hex'))
          OR (u.origin='synthetic' AND current_database() ~ '^linggan_intelligence_proof_[0-9]{14}_[0-9]+_[0-9a-f]{8}$')
      )
      AND c.body_state='KNOWN'
      AND c.author_id IS DISTINCT FROM nullif(btrim(c.author_external_id),'')
      AND NOT EXISTS(SELECT FROM insights_first_party_author own
          WHERE own.platform=c.platform AND btrim(own.platform_user_id)=btrim(c.author_external_id))
      AND NOT EXISTS(SELECT FROM linggan_material_comment_restriction restriction
          WHERE restriction.content_public_ref=c.subject_ref
            AND restriction.comment_external_id IN(c.comment_external_id,c.root_comment_external_id,c.parent_comment_external_id))
    ORDER BY c.profile_ref,c.comment_external_id,u.created_at DESC,u.unit_ref DESC
)
SELECT d.profile_ref,d.body_text,d.detail,d.result,d.parent_key,
       parent.body_text AS parent_text,nullif(btrim(parent.author_external_id),'') AS parent_speaker
FROM decisions d
LEFT JOIN latest parent ON parent.profile_ref=d.profile_ref AND parent.comment_external_id=d.parent_key
    AND parent.body_state='KNOWN' AND parent.root_comment_external_id=d.root_comment_external_id
    AND (d.origin<>'codex_session' OR d.reviewed_parent_ref IS NULL
        OR insights_comment_b_same_source(d.reviewed_parent_ref,parent.material_ref))
    AND NOT EXISTS(SELECT FROM linggan_material_comment_restriction restriction
       WHERE restriction.content_public_ref=parent.subject_ref AND restriction.comment_external_id IN(
          parent.comment_external_id,parent.root_comment_external_id,parent.parent_comment_external_id))
    AND NOT EXISTS(SELECT FROM insights_first_party_author own WHERE own.platform=d.platform
       AND btrim(own.platform_user_id)=btrim(parent.author_external_id))
    AND nullif(btrim(parent.author_external_id),'') IS DISTINCT FROM d.author_id
WHERE NOT EXISTS(
    SELECT FROM insights_research_source_version s
    JOIN insights_research_event ev ON ev.target_ref=s.evidence_ref AND ev.event_kind='source_withdrawn'
    WHERE d.origin='codex_session' AND s.source_domain_ref=d.domain_ref
      AND s.content_public_ref=d.subject_ref AND s.kind='comment' AND s.stable_key=d.parent_key
      AND d.detail->'context'->>'type'='parent'
      AND (insights_comment_b_same_source(s.source_ref,d.reviewed_parent_ref)
        OR insights_comment_b_same_source(s.source_ref,parent.material_ref))
      AND NOT EXISTS(SELECT FROM insights_research_event restored
                     WHERE restored.event_kind='source_restored' AND restored.before_ref=ev.event_ref)
)
AND NOT EXISTS(
    SELECT FROM insights_research_source_version s
    JOIN insights_research_event ev ON ev.target_ref=s.evidence_ref AND ev.event_kind='source_withdrawn'
    WHERE s.source_ref IN (d.material_ref,d.reviewed_ref) AND s.source_domain_ref=d.domain_ref AND s.kind='comment'
      AND NOT EXISTS(SELECT FROM insights_research_event restored
                     WHERE restored.event_kind='source_restored' AND restored.before_ref=ev.event_ref)
      AND NOT EXISTS (
          SELECT FROM insights_research_source_version sibling
          WHERE sibling.source_ref IN (d.material_ref,d.reviewed_ref) AND sibling.source_domain_ref=s.source_domain_ref
            AND sibling.kind='comment' AND sibling.evidence_ref<>s.evidence_ref
            AND NOT EXISTS(
                SELECT FROM insights_research_event w
                WHERE w.event_kind='source_withdrawn' AND w.target_ref=sibling.evidence_ref
                  AND NOT EXISTS(SELECT FROM insights_research_event r
                                 WHERE r.event_kind='source_restored' AND r.before_ref=w.event_ref)
            )
      )
)
