-- P14 uses only an explicit reviewed link to the existing theme directory.
-- A theme can contain several tasks and cannot add support to any task.
SELECT definition.topic_ref, binding.domain_ref, definition.display_name
FROM (
    SELECT DISTINCT ON(topic_ref) topic_ref,display_name
    FROM linggan_topic_definition WHERE topic_ref=ANY($1)
    ORDER BY topic_ref,version DESC
) definition
JOIN LATERAL (
    SELECT domain_ref FROM linggan_topic_map_binding
    WHERE topic_ref=definition.topic_ref ORDER BY version DESC LIMIT 1
) binding ON true
WHERE binding.domain_ref=ANY($2)
