SELECT jsonb_build_object('profile_ref',p.profile_ref,'work_ref',p.subject_ref,
 'changes',coalesce((SELECT jsonb_agg(jsonb_build_object('ref',c.change_ref,'kind',c.source_kind,
     'state',c.state,'reason',c.reason,'target',c.target_key) ORDER BY c.source_kind,c.target_key)
     FROM insights_research_change c WHERE c.domain_ref=$1 AND c.profile_ref=p.profile_ref
       AND (c.event_version=$3 OR starts_with(c.event_version,$3||':'))),'[]'::jsonb),
 'needs',coalesce((SELECT jsonb_agg(jsonb_build_object('ref',n.need_ref,'lane',n.lane,'question',n.question_key,
     'target',n.target_key,'state',n.state,'reason',n.reason,'disposition',
     CASE
      WHEN n.state IN ('reused','available') THEN 'existing'
      WHEN n.state IN ('joined','running','queued') OR n.reason IN
           ('joined','legacy_in_flight','ai_prior_dispatch_unresolved','legacy_dispatch_unknown') THEN 'in_flight'
      WHEN n.reason IN ('missing_material','missing_image','comment_context_missing','comment_context_undetermined',
           'comment_source_missing','comment_body_unknown','comment_text_unverifiable','legacy_needs_context') THEN 'missing_material'
      WHEN n.reason IN ('source_unavailable','usage_not_permitted','comment_restricted','scope_unavailable') THEN 'permission_lost'
      WHEN n.reason IN ('comment_excluded_by_cleaner','creator_voice','own_comment','work_author_unknown',
           'stable_comment_key_missing') THEN 'excluded'
      ELSE 'research_needed' END,
     'detail',CASE WHEN n.lane='A' THEN n.detail ELSE jsonb_build_object('source_ref',n.detail->'source_ref',
          'parent_key',n.detail->'parent_key','relation_state',n.detail->'relation_state') END,
     'bindings',coalesce((SELECT jsonb_agg(jsonb_build_object('ref',b.binding_ref,'disposition',b.disposition,
               'supplier_request_ref',b.supplier_request_ref,'accepted_result_ref',b.accepted_result_ref,'method',b.method)
               ORDER BY b.binding_ref) FROM insights_research_binding b WHERE b.need_ref=n.need_ref),'[]'::jsonb))
          ORDER BY n.lane,n.question_key,n.target_key)
     FROM insights_research_need n WHERE n.profile_ref=p.profile_ref AND n.state NOT IN ('cancelled','superseded')),'[]'::jsonb),
 'published',coalesce((SELECT jsonb_agg(jsonb_build_object('slot',b.slot,'object_ref',b.object_ref,
      'revision_ref',b.revision_ref,'state',r.state,
      'provenance',coalesce((SELECT jsonb_agg(jsonb_build_object('binding_ref',v.binding_ref,
          'result_ref',v.result_ref,'invocation_ref',v.invocation_ref) ORDER BY v.fragment_key,v.binding_ref)
          FROM insights_research_provenance v WHERE v.revision_ref=b.revision_ref),'[]'::jsonb))
      ORDER BY b.slot,b.object_ref) FROM insights_research_brief_item b
      JOIN insights_research_revision r USING(revision_ref,object_ref) WHERE b.profile_ref=p.profile_ref),'[]'::jsonb))
FROM insights_note_semantic_profile p
WHERE p.domain_ref=$1 AND p.profile_ref=ANY($2)
ORDER BY p.profile_ref;
