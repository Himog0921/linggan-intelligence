WITH observed_stages AS (
 SELECT w.run_ref,s.window_ref,s.item_ref,s.stage_number,r.domain_ref,
        COALESCE(own.state,original.state) AS state,
        CASE WHEN own.window_ref IS NOT NULL THEN own.failure_code ELSE original.failure_code END AS failure_code,
        original.wait_reason
 FROM linggan_topic_research_stage s
 JOIN linggan_topic_research_window w USING(window_ref)
 JOIN linggan_topic_research_run r USING(run_ref)
 JOIN linggan_ai_research_item_outcome original USING(item_ref)
 LEFT JOIN linggan_topic_assignment_unit_window membership USING(window_ref)
 LEFT JOIN linggan_topic_research_window_outcome own ON own.window_ref=membership.window_ref
 WHERE r.domain_ref=$1
)
