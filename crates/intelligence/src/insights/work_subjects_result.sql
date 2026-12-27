SELECT requested.key, CASE WHEN m.profile_ref IS NOT NULL THEN
 m.facts || jsonb_build_object('profile_ref',m.profile_ref,'evaluation_ref',m.evaluation_ref,
 'domain_ref',m.domain_ref,'rule_version',m.rule_version,'computed_at',m.computed_at,
 'pinned_facts',saved.facts || jsonb_build_object('profile_ref',m.profile_ref,'evaluation_ref',saved.evaluation_ref,
 'domain_ref',m.domain_ref,'rule_version',saved.rule_version,'computed_at',saved.computed_at,
 'allowed_use',m.allowed_use,'bookmarked',m.bookmarked),
 'allowed_use',m.allowed_use,'bookmarked',m.bookmarked,'pinned_evaluation_ref',m.pinned_evaluation_ref,'study_preview',preview.study_preview)
 ELSE jsonb_build_object('identity_state', fallback.identity_state,
 'allowed_use', CASE WHEN fallback.identity_state='own' THEN 'review_only' ELSE 'unavailable' END) END AS item
FROM requested
LEFT JOIN matched m USING(key)
LEFT JOIN insights_semantic_evaluation saved ON saved.evaluation_ref=m.pinned_evaluation_ref
 AND saved.profile_ref=m.profile_ref AND saved.evaluation_ref<>m.evaluation_ref
LEFT JOIN study_previews preview ON preview.profile_ref=m.profile_ref
LEFT JOIN LATERAL (
 SELECT key,identity_state FROM visible_unmapped u WHERE u.key=requested.key ORDER BY (identity_state='own') DESC LIMIT 1
) fallback ON m.profile_ref IS NULL
WHERE m.profile_ref IS NOT NULL OR fallback.key IS NOT NULL
