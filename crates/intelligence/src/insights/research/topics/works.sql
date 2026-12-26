SELECT p.profile_ref, w.platform,
       nullif(btrim(author.author_external_id),'') AS author_id, e.facts, rules.config
FROM insights_note_semantic_profile p
JOIN insights_semantic_evaluation e USING(evaluation_ref)
JOIN linggan_material_content w ON w.public_ref=p.subject_ref
LEFT JOIN insights_domain_thresholds rules ON rules.domain_ref=p.domain_ref
    AND rules.platform=w.platform AND rules.rule_version=e.rule_version
LEFT JOIN LATERAL linggan_material_content_author_at(w.public_ref,scope_001_now()) author ON true
WHERE p.profile_ref=ANY($1)
  AND NOT EXISTS (
      SELECT FROM insights_first_party_author own
      WHERE own.platform=w.platform AND btrim(own.platform_user_id)=btrim(author.author_external_id)
  )
