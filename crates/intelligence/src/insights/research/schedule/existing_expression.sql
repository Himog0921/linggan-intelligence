-- Existing producer or artifact as an optional expression consumer. The
-- supply resolver still confirms questions, current material and evidence.
SELECT d.analysis_ref
FROM linggan_content_understanding_deep d
JOIN linggan_content_understanding_deep_request q ON q.request_ref=d.analysis_ref
JOIN linggan_content_understanding_request core ON core.request_ref=q.core_ref
WHERE q.domain_ref=$1 AND core.work_ref=$2
  AND coalesce(q.base_mode,q.research_mode)='creation_method'
ORDER BY d.created_at DESC,d.analysis_ref DESC LIMIT 1
