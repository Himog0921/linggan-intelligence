WITH current_detail AS MATERIALIZED (
    SELECT d.material_ref, d.title, d.title_state, d.body_text, d.body_state
    FROM insights_note_semantic_profile p
    JOIN insights_external_scope s ON s.domain_ref=p.domain_ref
        AND s.content_public_ref=p.subject_ref AND s.role='primary'
    JOIN linggan_material_content_detail d ON d.content_public_ref=p.subject_ref
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE p.profile_ref=$1 AND p.subject_ref=$2 AND p.visible
        AND p.source_kind='external_material'
    ORDER BY linggan_material_observed_at(d.observed_at) DESC NULLS LAST,
        d.created_at DESC, d.material_ref DESC LIMIT 1
)
SELECT material_ref, CASE $3 WHEN 'title' THEN title WHEN 'body' THEN body_text END
FROM current_detail
WHERE ($3='title' AND title_state='KNOWN') OR ($3='body' AND body_state='KNOWN')
