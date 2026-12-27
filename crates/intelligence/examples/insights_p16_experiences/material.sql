SELECT r.object_ref,r.revision_ref,r.payload,o.business_key,s.evidence_ref,edges.dependencies
FROM insights_research_revision r
JOIN insights_research_object o USING(object_ref)
JOIN insights_comment_b_unit u ON u.unit_ref::text=r.payload->>'research_unit_ref'
 AND u.origin='codex_session' AND u.stage='comment' AND u.state='succeeded'
JOIN insights_comment_b_unit_target t ON t.unit_ref=u.unit_ref AND t.state='accepted' AND t.source_ref=$2
JOIN insights_research_need n ON n.need_ref=t.need_ref AND n.profile_ref=$1 AND n.domain_ref=o.domain_ref
 AND n.work_ref=u.work_ref AND n.detail->>'source_ref'=t.source_ref::text
 AND n.state NOT IN ('blocked','cancelled','superseded')
JOIN insights_research_dependency q ON q.revision_ref=r.revision_ref
 AND q.fragment_key='quote' AND q.role='support' AND q.use_kind='quote'
JOIN insights_research_source_version s ON s.evidence_ref=q.evidence_ref
 AND s.source_domain_ref=o.domain_ref AND s.content_public_ref=u.work_ref AND s.kind='comment'
 AND s.source_ref=t.source_ref AND s.stable_key=n.target_key AND s.locator->>'quote_digest'=$3
CROSS JOIN LATERAL (
 SELECT jsonb_agg(to_jsonb(d)-'edge_ref'-'revision_ref') AS dependencies
 FROM insights_research_dependency d WHERE d.revision_ref=r.revision_ref
) edges
WHERE o.domain_ref=$4 AND o.kind='material' AND r.origin='computed' AND r.state='ready'
 AND r.schema_version='insights-reader-material.v1' AND r.payload->>'material_kind'='experience'
 AND r.payload->>'relation_state'='separate'
 AND NOT EXISTS(SELECT FROM insights_research_revision newer
                WHERE newer.object_ref=r.object_ref AND newer.revision>r.revision)
