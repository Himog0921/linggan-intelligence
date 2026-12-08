INSERT INTO linggan_opportunity_v2_page_generation
VALUES ('00000000-0000-4000-8000-000000000001', md5('a5-merge-generation')::uuid, '2026-11-16T02:00:00Z');

INSERT INTO linggan_opportunity_v2_snapshot
    (problem_ref,domain_ref,snapshot_ref,computed_at,rank_position,total,recent_new,works)
VALUES (md5('v2-problem:4')::uuid, '00000000-0000-4000-8000-000000000001',
        md5('a5-merge-generation')::uuid, '2026-11-16T02:00:00Z', 1, 2, 1, 1);

INSERT INTO linggan_opportunity_v2_selection_week
VALUES ('00000000-0000-4000-8000-000000000001','2026-11-16',md5('a5-merge-generation')::uuid,
        'synthetic-policy',8,'2026-11-16T02:00:00Z','{"picked":2,"protection":{"state":"not_evaluable","reason":"no_published_data"}}');

INSERT INTO linggan_opportunity_v2_decision
    (decision_ref,request_ref,domain_ref,problem_ref,week,result,pick_status,matched_rule,
     policy_version,actor_type,rank_position,works,why_facts)
SELECT gen_random_uuid(),gen_random_uuid(),d.domain_ref,md5('v2-problem:' || v.problem)::uuid,
       '2026-11-16',d.result,d.pick_status,d.matched_rule,d.policy_version,d.actor_type,v.rank,d.works,
       jsonb_set(d.why_facts,'{rank,position}',to_jsonb(v.rank))
FROM linggan_opportunity_v2_decision d CROSS JOIN (VALUES (3,1),(4,2)) v(problem,rank)
WHERE d.week='2026-11-09' AND d.result='picked';

INSERT INTO linggan_comment_problem_redirect(redirect_ref,from_problem_ref,to_problem_ref,decision_invocation_ref)
VALUES(gen_random_uuid(),md5('v2-problem:3')::uuid,md5('v2-problem:4')::uuid,md5('v2-invocation')::uuid);

INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
SELECT m.content_public_ref,m.comment_external_id,'synthetic'
FROM linggan_comment_problem_definition p
JOIN linggan_comment_research_request r ON r.request_ref=p.source_request_ref
JOIN linggan_material_comment m ON m.material_ref=r.source_ref WHERE p.problem_ref=md5('v2-problem:3')::uuid;

INSERT INTO linggan_opportunity_v2_decision
    (decision_ref,request_ref,domain_ref,problem_ref,week,result,matched_rule,
     policy_version,actor_type,rank_position)
VALUES(gen_random_uuid(),gen_random_uuid(),'00000000-0000-4000-8000-000000000001',
       md5('v2-problem:3')::uuid,date_trunc('week',now() AT TIME ZONE 'Asia/Shanghai')::date,
       'queued','fixture','synthetic-policy','system',3);
