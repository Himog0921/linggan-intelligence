-- Synthetic populated upgrade, in the owned runtime-schema container only.
DO $$
DECLARE
 d uuid := '00000000-0000-4000-8000-000000000001';
 actor uuid := gen_random_uuid(); work uuid := gen_random_uuid(); rev uuid := gen_random_uuid();
 idea uuid := gen_random_uuid(); seed uuid := gen_random_uuid(); pick uuid := gen_random_uuid();
BEGIN
 INSERT INTO linggan_ops_member(member_ref,display_name,email_normalized,state,role)
 VALUES(actor,'合成成员','upgrade@example.invalid','invited','operator');
 INSERT INTO linggan_creation_work(work_ref,domain_ref,saved_by,created_by_member_ref)
 VALUES(work,d,'local_machine',actor);
 INSERT INTO linggan_creation_idea_box(idea_ref,domain_ref,anchor_work_ref) VALUES(idea,d,work);
 INSERT INTO linggan_creation_revision(revision_ref,work_ref,revision_number,document,document_sha256)
 VALUES(rev,work,1,jsonb_build_object('ideaRef',idea,'title','保留草稿'),repeat('a',64));
 UPDATE linggan_creation_work SET current_revision_ref=rev WHERE work_ref=work;
 INSERT INTO linggan_topic_pool_manual_seed(seed_ref,domain_ref,title,created_by_member_ref)
 VALUES(seed,d,'合成来源',actor);
 INSERT INTO linggan_opportunity_v2_decision(decision_ref,request_ref,domain_ref,source_kind,source_ref,
   week,result,pick_status,matched_rule,policy_version,actor_type,creation_idea_ref,rank_position,why_facts)
 VALUES(pick,gen_random_uuid(),d,'manual_seed',seed,'2026-12-07','picked','awaiting_claim',
   'proof','1','system',idea,1,'{
   "demand":{"recentNew":null,"total":null},
   "gap":{"kind":null,"externalCount":null,"externalTopLikes":null,"ownCount":null,"ownTopReads":null},
   "feasible":{"validAngles":null,"anglesPending":true,"draft":"not_generated"},
   "rank":{"position":1,"quota":1,"inQueue":false},"backfill":null}');
 INSERT INTO linggan_opportunity_v2_decision(decision_ref,request_ref,domain_ref,source_kind,source_ref,
   week,result,pick_status,matched_rule,policy_version,actor_type,pick_ref)
 VALUES(gen_random_uuid(),gen_random_uuid(),d,'manual_seed',seed,'2026-12-07','withdrawn',
   'withdrawn','proof','1','system',pick);
 INSERT INTO linggan_automation_readiness_transition(signal_key,signal_revision,to_state,summary,evidence,evaluator)
 VALUES('opportunity_card_queue',1,'alert','Synthetic queue alert','{}','proof');
 IF NOT EXISTS (SELECT FROM linggan_opportunity_v2_pick_state WHERE creation_idea_ref=idea AND status='withdrawn')
 THEN RAISE EXCEPTION 'Synthetic withdrawal did not take effect'; END IF;
END $$;
