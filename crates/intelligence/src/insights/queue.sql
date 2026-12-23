WITH requested AS (
 SELECT 'external_material' AS kind,u.content_public_ref AS id FROM linggan_material_domain_usage u
 JOIN linggan_material_content c ON c.public_ref=u.content_public_ref
 WHERE c.platform='xhs' AND ($2::uuid IS NULL OR u.domain_ref=$2)
 UNION SELECT 'own_publication',p.publication_ref FROM linggan_ops_publication p LEFT JOIN linggan_ops_account a USING(account_ref)
 WHERE p.platform='xhs' AND ($2::uuid IS NULL OR coalesce(a.domain_ref,p.native_business_domain_ref)=$2)
 UNION SELECT source_kind,subject_ref FROM insights_note_semantic_profile WHERE visible AND ($2::uuid IS NULL OR domain_ref=$2)
)
INSERT INTO insights_run_item(run_ref,source_kind,subject_ref)
SELECT $1,kind,id FROM requested
