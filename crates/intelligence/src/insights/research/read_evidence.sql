SELECT s.*,to_char(s.observed_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_text,
       to_char(s.occurred_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS occurred_text,
       (SELECT p.profile_ref FROM insights_note_semantic_profile p
        JOIN insights_semantic_evaluation e USING(evaluation_ref)
        WHERE p.visible AND p.source_kind='external_material' AND p.subject_ref=s.content_public_ref
          AND p.domain_ref=s.source_domain_ref AND e.computed_at<=scope_001_now()) AS source_profile_ref
FROM insights_research_source_version s
WHERE s.evidence_ref=ANY($1) AND s.source_domain_ref=ANY($2)
  AND NOT EXISTS(SELECT FROM insights_research_event revoked WHERE revoked.target_ref=s.evidence_ref
      AND revoked.event_kind='source_withdrawn' AND NOT EXISTS(
          SELECT FROM insights_research_event restored
          WHERE restored.event_kind='source_restored' AND restored.before_ref=revoked.event_ref))
