SELECT jsonb_build_object('profile_ref',c.profile_ref,'work_ref',c.work_ref,
 'change_ref',c.change_ref,'state',c.state,'reason',c.reason,'attempts',c.attempts,
 'components',coalesce((SELECT jsonb_agg(jsonb_build_object(
   'need_ref',n.need_ref,'component',n.question_key,'state',n.state,'reason',n.reason,
   'bindings',coalesce((SELECT jsonb_agg(jsonb_build_object(
      'binding_ref',b.binding_ref,'result_ref',b.accepted_result_ref,'disposition',b.disposition,
      'prior_failure',prior.proof)
      ORDER BY b.binding_ref)
     FROM insights_research_binding b
     LEFT JOIN LATERAL (
       SELECT jsonb_build_object('producer',b.producer_kind,'supplier_request_ref',b.supplier_request_ref,
         'item_ref',o.item_ref,'failure_code',o.failure_code,'finished_at',o.finished_at,
         'invocation_ref',o.invocation_ref) AS proof
       FROM linggan_ai_research_item_outcome o
       JOIN linggan_ai_batch_item i ON i.item_ref=o.item_ref AND i.batch_ref=b.batch_ref
       JOIN linggan_ai_batch a ON a.batch_ref=i.batch_ref
       LEFT JOIN linggan_model_invocation v ON v.invocation_ref=o.invocation_ref
       WHERE o.item_ref=b.item_ref AND o.state='failed' AND nullif(o.failure_code,'') IS NOT NULL
         AND a.created_at<c.received_at AND o.finished_at<c.received_at
         AND (o.invocation_ref IS NULL OR (v.created_at<c.received_at AND v.finished_at<c.received_at))
         AND n.last_change=c.change_ref AND n.state='failed'
         AND b.disposition='failed' AND b.accepted_result_ref IS NULL AND (
           (b.producer_kind='core' AND EXISTS (
             SELECT FROM linggan_content_understanding_request r
             WHERE r.request_ref=b.supplier_request_ref AND r.item_ref=i.item_ref
               AND r.batch_ref=i.batch_ref AND r.work_ref=c.work_ref))
           OR (b.producer_kind='deep' AND EXISTS (
             SELECT FROM linggan_content_understanding_deep_request d
             JOIN linggan_content_understanding_request r ON r.request_ref=d.core_ref
             WHERE d.request_ref=b.supplier_request_ref AND d.item_ref=i.item_ref
               AND d.batch_ref=i.batch_ref AND r.work_ref=c.work_ref))
         )
     ) prior ON true
     WHERE b.need_ref=n.need_ref),'[]'::jsonb))
   ORDER BY n.question_key)
  FROM insights_research_need n JOIN insights_research_demand d USING(need_ref)
  WHERE n.profile_ref=c.profile_ref AND n.domain_ref=c.domain_ref
    AND n.lane='A' AND n.question_key IN ('conclusion','construction')
    AND n.state NOT IN ('cancelled','superseded') AND d.source_kind='auto' AND d.state='active'),'[]'::jsonb))
FROM insights_research_change c
WHERE c.domain_ref=$1 AND c.source_kind='history_work' AND c.event_version=$2
ORDER BY c.profile_ref;
