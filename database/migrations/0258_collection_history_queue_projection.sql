-- Archived orders remain readable. Only work in the dispatch queue keeps a historical group active.
-- A historical group's ended flag describes dispatch, without asserting that its capture was complete.
CREATE OR REPLACE VIEW collection_user_summary AS
 SELECT r.run_ref,r.domain_ref,r.created_at,r.name,r.ended,r.needs_attention,r.has_results,to_jsonb(r)||jsonb_build_object('legacy',false) AS body FROM collection_run_summary r
 UNION ALL
 SELECT grouped.run_ref,grouped.domain_ref,root.created_at,COALESCE(t.display_name,t.identity_key),grouped.ended,false,
   EXISTS(SELECT 1 FROM collection_user_package p WHERE p.run_ref=grouped.run_ref AND p.domain_ref=grouped.domain_ref AND p.package_kind IN('content_detail','comments','replies')),
   jsonb_build_object('run_ref',grouped.run_ref,'domain_ref',grouped.domain_ref,'domain_name',d.name,'name',COALESCE(t.display_name,t.identity_key),
    'source_kind',CASE WHEN root.lane='patrol' THEN 'patrol' WHEN EXISTS(SELECT 1 FROM collection_work_order_material_target m WHERE m.work_order_ref=root.work_order_ref) THEN 'supplement' ELSE 'archive' END,
    'comment_mode',NULL,'work_limit',root.max_works,'scope_frozen_at',NULL,'legacy',true,'revision',NULL,'control_intent',NULL,
    'phase',CASE WHEN grouped.ended THEN 'ended' ELSE 'discovery' END,'ended',grouped.ended,'created_at',root.created_at,'updated_at',COALESCE((SELECT max(p.accepted_at) FROM collection_user_package p WHERE p.run_ref=grouped.run_ref AND p.domain_ref=grouped.domain_ref),root.created_at),
    'selected_works',(SELECT count(*) FROM collection_user_member m WHERE m.run_ref=grouped.run_ref AND m.domain_ref=grouped.domain_ref),
    'available_details',(SELECT count(DISTINCT detail.content_public_ref) FROM linggan_material_content_detail detail JOIN collection_user_package p USING(package_ref) WHERE p.run_ref=grouped.run_ref AND p.domain_ref=grouped.domain_ref),
    'reused_details',NULL,'new_comments',NULL,'discovery_reason','历史参数按原执行记录核对',
    'live_leases',CASE WHEN grouped.has_leased_order THEN (
        SELECT count(*)
        FROM collection_user_order member
        JOIN collection_work_order active_order USING(work_order_ref)
        JOIN collection_work_order_lease lease USING(work_order_ref)
        WHERE member.run_ref=grouped.run_ref AND member.domain_ref=grouped.domain_ref
          AND member.legacy AND active_order.queue_state='leased'
          AND lease.released_at IS NULL AND lease.expires_at>scope_001_now()
    ) ELSE 0 END,
    'delivered_comments',(SELECT count(DISTINCT (c.content_public_ref,c.comment_external_id)) FROM linggan_material_comment c JOIN collection_user_package p USING(package_ref) WHERE p.run_ref=grouped.run_ref AND p.domain_ref=grouped.domain_ref AND NOT EXISTS(SELECT 1 FROM linggan_material_comment_restriction r WHERE r.content_public_ref=c.content_public_ref AND r.comment_external_id=c.comment_external_id)))
 FROM (
    SELECT relation.run_ref,relation.domain_ref,
           NOT bool_or(
               w.queue_state='leased'
               OR (w.queue_state='queued' AND (w.expires_at IS NULL OR w.expires_at>scope_001_now()))
           ) AS ended,
           bool_or(w.queue_state='leased') AS has_leased_order
    FROM collection_user_order relation JOIN collection_work_order w USING(work_order_ref)
    WHERE relation.legacy
    GROUP BY relation.run_ref,relation.domain_ref
 ) grouped
 JOIN collection_work_order root ON root.work_order_ref=grouped.run_ref
 JOIN collection_observation_target t ON t.target_ref=root.target_ref JOIN observation_domain d ON d.domain_ref=grouped.domain_ref;
