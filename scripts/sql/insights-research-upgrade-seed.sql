-- Phase-one state in a synthetic 0300 database. No producers, model providers or shared databases.
DO $$
DECLARE root uuid := '00000000-0000-4000-8000-000000000001';
DECLARE another uuid := gen_random_uuid();
DECLARE a uuid := gen_random_uuid();
DECLARE b uuid := gen_random_uuid();
DECLARE task uuid := gen_random_uuid();
DECLARE attempt uuid := gen_random_uuid();
DECLARE comment_attempt uuid := gen_random_uuid();
DECLARE producer uuid := gen_random_uuid();
DECLARE package uuid := gen_random_uuid();
DECLARE comments uuid := gen_random_uuid();
DECLARE content uuid := gen_random_uuid();
DECLARE detail uuid := gen_random_uuid();
DECLARE publication uuid := gen_random_uuid();
DECLARE registration uuid := gen_random_uuid();
DECLARE plan uuid := gen_random_uuid();
DECLARE collection uuid := gen_random_uuid();
DECLARE main_profile uuid := gen_random_uuid();
DECLARE reference_profile uuid := gen_random_uuid();
DECLARE own_profile uuid := gen_random_uuid();
DECLARE older uuid := gen_random_uuid();
DECLARE current uuid := gen_random_uuid();
DECLARE other_evaluation uuid := gen_random_uuid();
DECLARE own_evaluation uuid := gen_random_uuid();
BEGIN
    INSERT INTO observation_domain(domain_ref,name,status) VALUES(another,'合成参照域','active');
    INSERT INTO linggan_ops_member(member_ref,display_name,email_normalized,state,role)
    VALUES (a,'合成成员甲','p10-a@example.invalid','invited','operator'),
           (b,'合成成员乙','p10-b@example.invalid','invited','operator');

    INSERT INTO linggan_runtime_task(task_id,task_spec_hash,task_spec,source,platform,page_type)
    VALUES (task,repeat('a',64),'{}','manual','xhs','content');
    INSERT INTO linggan_runtime_attempt(attempt_id,task_id,producer_instance_id)
    VALUES (attempt,task,producer),(comment_attempt,task,producer);
    INSERT INTO linggan_runtime_capture_package(package_ref,attempt_id,task_id,producer_instance_id,package_kind,
            platform,package_hash,observed_at,captured_at,coverage,payload)
    VALUES (package,attempt,task,producer,'content_detail','xhs',repeat('b',64),'2026-12-01T08:00:00Z',
            '2026-12-01T08:00:00Z','{}','{}'),
           (comments,comment_attempt,task,producer,'comments','xhs',repeat('c',64),'2026-12-01T09:00:00Z',
            '2026-12-01T09:00:00Z','{}','{}');
    INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason)
    VALUES (package,0,'accepted_for_library_content','proof'),
           (comments,0,'accepted_for_library_content','proof'),
           (comments,1,'accepted_for_library_content','proof');
    INSERT INTO linggan_runtime_submission_receipt(submission_id,task_id,attempt_id,producer_instance_id,
        package_hash,package_ref,receipt_ref,execution_effect,material_admission)
    VALUES (gen_random_uuid(),task,attempt,producer,repeat('b',64),package,gen_random_uuid(),'NOT_APPLICABLE','ACCEPTED'),
           (gen_random_uuid(),task,comment_attempt,producer,repeat('c',64),comments,gen_random_uuid(),'NOT_APPLICABLE','ACCEPTED');
    INSERT INTO linggan_material_content(platform,content_external_id,public_ref,first_package_ref)
    VALUES ('xhs','000000000000000000003001',content,package);
    INSERT INTO linggan_material_content_detail(material_ref,content_public_ref,package_ref,record_ordinal,observed_at,
        title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,
        published_at_source_text_state,searchable_text)
    VALUES (detail,content,package,0,'2026-12-01T08:00:00Z','合成原文标题','KNOWN','合成原文正文','KNOWN',
            '合成作者','KNOWN','UNKNOWN','合成原文标题 合成原文正文');
    INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal,observed_at,
        comment_external_id,root_comment_external_id,is_reply,body_text,body_state,author_external_id)
    VALUES (gen_random_uuid(),content,comments,0,'2026-12-01T09:00:00Z','root','root',false,'合成根评论','KNOWN','author-a'),
           (gen_random_uuid(),content,comments,1,'2026-12-01T09:00:00Z','reply','root',true,'合成同楼评论','KNOWN','author-b');
    INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
    VALUES (content,'reply','合成限制');
    INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref)
    VALUES (gen_random_uuid(),content,root,'primary','domain_research','legacy_domain_migration',package),
           (gen_random_uuid(),content,another,'reference','domain_research','legacy_domain_migration',package);
    INSERT INTO linggan_ops_publication(publication_ref,source_record_id,source_system,platform,publication_url,
        canonical_url,content_id_state,platform_content_id,published_date_state,entry_source,review_status,
        native_record_state,native_version,native_publisher_member_ref,native_registered_by_member_ref,
        native_business_domain_ref,native_published_on,native_published_precision)
    VALUES (publication,publication::text,'linggan_native','xhs','https://example.invalid/own',
        'https://example.invalid/own','parsed_publication_url','000000000000000000003002','as_recorded',
        'linggan_ops_manual','confirmed','active',1,a,a,root,'2026-12-01','day');
    INSERT INTO linggan_ops_native_write_request(request_ref,command_kind,actor_member_ref,payload_sha256,outcome,
        record_ref,resulting_version,outcome_code)
    VALUES (registration,'publication_create',a,decode(repeat('00',32),'hex'),'accepted',publication,1,'saved');
    INSERT INTO linggan_ops_publication_field_adoption(adoption_ref,publication_ref,publication_version,
        field_name,disposition,source_kind,source_request_ref,value_text,observed_at)
    VALUES (gen_random_uuid(),publication,1,'title','adopted','native_registration',registration,'合成我方发布','2026-12-01T08:00:00Z');

    INSERT INTO insights_note_semantic_profile(profile_ref,domain_ref,source_kind,subject_ref,visible,first_seen_at,
        event_at,last_material_change_at)
    VALUES (main_profile,root,'external_material',content,true,now(),now(),now()),
           (reference_profile,another,'external_material',content,true,now(),now(),now()),
           (own_profile,root,'own_publication',publication,true,now(),now(),now());
    INSERT INTO insights_semantic_evaluation(evaluation_ref,profile_ref,input_fingerprint,rule_version,facts,
        evaluated_business_date,previous_evaluation_ref,change_reason)
    VALUES (older,main_profile,'older','proof','{"external_tier":"pending"}',current_date,NULL,'first_seen'),
           (current,main_profile,'current','proof',jsonb_build_object('external_tier','excellent','detail_ref',detail),current_date,older,'requalified'),
           (other_evaluation,reference_profile,'reference','proof',jsonb_build_object('external_tier','excellent','detail_ref',detail),current_date,NULL,'first_seen'),
           (own_evaluation,own_profile,'own','proof','{"own_perf_tier":"pending"}',current_date,NULL,'first_seen');
    UPDATE insights_note_semantic_profile SET evaluation_ref = current WHERE profile_ref = main_profile;
    UPDATE insights_note_semantic_profile SET evaluation_ref = other_evaluation WHERE profile_ref = reference_profile;
    UPDATE insights_note_semantic_profile SET evaluation_ref = own_evaluation WHERE profile_ref = own_profile;

    INSERT INTO insights_member_bookmark(member_ref,source_kind,subject_ref)
    VALUES (a,'external_material',content),(b,'own_publication',publication);
    INSERT INTO insights_research_request(member_ref,profile_ref,evaluation_ref,note,status)
    VALUES (a,main_profile,current,'合成待办','pending'),(b,main_profile,older,'合成取消','cancelled'),
           (a,reference_profile,other_evaluation,'合成阻止','blocked');
    INSERT INTO collection_run(run_ref,idempotency_key,request_hash,domain_ref,source_kind,name,
        work_limit,comment_mode,control_intent,phase,ended_at)
    VALUES (collection,gen_random_uuid(),repeat('d',64),root,'selected_works','合成一期补采',1,'sample_30','stopped','ended',now());
    INSERT INTO insights_comment_plan(plan_ref,content_public_ref,domain_refs,execution_domain_ref,status,trigger_kind,
        signal_ref,first_seen_at,independent_comments,sample_before,hook_before,before_evaluation_ref,priority,target_new_count,due_at)
    VALUES (plan,content,ARRAY[root,another],root,'blocked','proof',current,now(),1,1,0,older,1,20,now());
    INSERT INTO insights_comment_plan_attempt(plan_ref,collection_run_ref,reused,trigger_kind,signal_ref,target_new_count,
        baseline_ids,ended_at,stop_reason,accepted_count,sample_before,hook_before,before_evaluation_ref,after_evaluation_ref)
    VALUES (plan,collection,true,'proof',current,20,ARRAY['root'],now(),'proof_finished',1,0,0,older,current);
END $$;
