SELECT r.object_ref AS material, r.revision_ref AS revision, e.evidence_ref AS evidence
FROM insights_note_semantic_profile p
JOIN insights_research_need n ON n.profile_ref=p.profile_ref AND n.work_ref=p.subject_ref
    AND n.domain_ref=p.domain_ref AND n.lane='B' AND n.target_key=$2
JOIN insights_comment_b_unit_target t ON t.need_ref=n.need_ref AND t.state='accepted'
    AND t.result->>'outcome'='signals'
JOIN insights_comment_b_unit u USING(unit_ref)
JOIN insights_research_revision r ON r.payload->>'need_ref'=n.need_ref::text
    AND r.payload->>'research_unit_ref'=u.unit_ref::text
JOIN insights_research_object o ON o.object_ref=r.object_ref AND o.kind='material'
    AND o.domain_ref=p.domain_ref
JOIN insights_research_dependency d ON d.revision_ref=r.revision_ref
    AND d.fragment_key='quote' AND d.role='support' AND d.use_kind='quote'
JOIN insights_research_source_version e ON e.evidence_ref=d.evidence_ref
    AND e.source_domain_ref=p.domain_ref AND e.content_public_ref=p.subject_ref
    AND e.kind='comment' AND e.stable_key=n.target_key AND e.source_ref=t.source_ref
WHERE p.profile_ref=$1 AND p.visible AND p.source_kind='external_material'
    AND r.schema_version='insights-reader-material.v1' AND r.state IN ('ready','partial')
    AND u.stage='comment' AND u.method='comment-understanding.v1'
    AND u.state IN ('succeeded','partial') AND (u.origin='codex_session' OR t.binding_ref IS NOT NULL)
    AND e.locator->>'quote_digest'=$3
    AND NOT EXISTS(SELECT FROM insights_research_revision head
        WHERE head.object_ref=r.object_ref AND head.revision>r.revision)
ORDER BY r.object_ref, e.evidence_ref
