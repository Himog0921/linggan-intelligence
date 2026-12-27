-- An optional slot demand has a stable profile identity. The resolver checks
-- eligible history by question, current material and source proofs.
SELECT EXISTS (
    SELECT FROM linggan_content_understanding_deep d
    JOIN linggan_content_understanding_deep_request q ON q.request_ref=d.analysis_ref
    JOIN linggan_content_understanding_request core ON core.request_ref=q.core_ref
    WHERE q.domain_ref=$1 AND core.work_ref=$2
      AND coalesce(q.base_mode,q.research_mode)='creation_method'
      AND d.method_version='content-understanding.l2.model.v2'
) OR EXISTS (
    SELECT FROM insights_research_brief_item WHERE profile_ref=$3 AND slot='expression'
)
