SELECT jsonb_build_object('profile_ref',c.profile_ref,'work_ref',c.work_ref,
 'change_ref',c.change_ref,'state',c.state,'reason',c.reason,'attempts',c.attempts,
 'components',coalesce((SELECT jsonb_agg(jsonb_build_object(
   'need_ref',n.need_ref,'component',n.question_key,'state',n.state,'reason',n.reason,
   'bindings',coalesce((SELECT jsonb_agg(jsonb_build_object(
      'binding_ref',b.binding_ref,'result_ref',b.accepted_result_ref,'disposition',b.disposition)
      ORDER BY b.binding_ref) FROM insights_research_binding b WHERE b.need_ref=n.need_ref),'[]'::jsonb))
   ORDER BY n.question_key)
  FROM insights_research_need n JOIN insights_research_demand d USING(need_ref)
  WHERE n.profile_ref=c.profile_ref AND n.domain_ref=c.domain_ref
    AND n.lane='A' AND n.question_key IN ('conclusion','construction')
    AND n.state NOT IN ('cancelled','superseded') AND d.source_kind='auto' AND d.state='active'),'[]'::jsonb))
FROM insights_research_change c
WHERE c.domain_ref=$1 AND c.source_kind='history_work' AND c.event_version=$2
ORDER BY c.profile_ref;
