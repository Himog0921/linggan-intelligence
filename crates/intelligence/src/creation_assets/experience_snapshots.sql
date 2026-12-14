-- A draft may place the same experience in several paragraphs. Only its current
-- revision contributes, once per work, even when several slots match.
WITH page AS (
    SELECT e.*, requested.position
    FROM unnest($1::uuid[]) WITH ORDINALITY AS requested(id, position)
    JOIN linggan_creation_experience e ON e.experience_ref = requested.id
), usage_counts AS (
    SELECT slot->>'experienceRef' AS ref, count(DISTINCT w.work_ref) AS used_count
    FROM linggan_creation_work w
    JOIN linggan_creation_revision current ON current.revision_ref = w.current_revision_ref
    CROSS JOIN LATERAL jsonb_array_elements(
        COALESCE(current.document->'experienceSlots', '[]'::jsonb)
    ) slot
    WHERE slot->>'experienceRef' = ANY($1::uuid[]::text[])
    GROUP BY slot->>'experienceRef'
)
SELECT e.experience_ref, e.code, e.account_ref, e.state,
       COALESCE(p.subject_ref = e.subject_ref, false) AND latest.has_real_person IS TRUE AS current_person,
       COALESCE($2, e.current_revision) AS current_revision,
       COALESCE(u.used_count, 0) AS used_count,
       e.created_at::text AS created_at, e.withdrawn_at::text AS withdrawn_at,
       r.title, r.body, r.tags, r.origin,
       c.send_to_model, c.subject_account_ref, c.subject_role, c.confirmation_method,
       c.confirmed_at::text AS confirmed_at
FROM page e
LEFT JOIN linggan_creation_account_person p ON p.account_ref = e.account_ref
-- Each call reads either one experience or one account's page.
LEFT JOIN (
    SELECT account_ref, has_real_person FROM linggan_creation_account_identity
    WHERE account_ref = (SELECT DISTINCT account_ref FROM page)
    ORDER BY revision_number DESC LIMIT 1
) latest ON latest.account_ref = e.account_ref
LEFT JOIN linggan_creation_experience_revision r
    ON r.experience_ref = e.experience_ref AND r.revision = COALESCE($2, e.current_revision)
LEFT JOIN linggan_creation_experience_consent c
    ON c.experience_ref = r.experience_ref AND c.revision = r.revision
LEFT JOIN usage_counts u ON u.ref = e.experience_ref::text
ORDER BY e.position
