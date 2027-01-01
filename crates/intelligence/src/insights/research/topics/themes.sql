-- P14 uses only an explicit reviewed link to the preserved theme directory.
-- A theme can contain several tasks and cannot add support to any task.
SELECT topic_ref, domain_ref, display_name
FROM insights_theme_directory
WHERE topic_ref = ANY($1)
  AND domain_ref = ANY($2)
