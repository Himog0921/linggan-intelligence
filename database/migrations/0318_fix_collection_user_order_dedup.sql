-- 0318_fix_collection_user_order_dedup.sql
--
-- Fixes three post-audit defects found in 0317_optimize_collection_summary_views.sql:
-- 1. collection_work_order_domain_usage has PK (work_order_ref, request_ref), not UNIQUE (work_order_ref, domain_ref),
--    so same-domain merged requests produced duplicate (run_ref, domain_ref, work_order_ref, legacy) rows under
--    UNION ALL and multiplied live_leases in collection_user_summary. Deduplicate per branch with SELECT DISTINCT
--    while retaining UNION ALL between the disjoint legacy=false and legacy=true branches, and use
--    count(DISTINCT lease.lease_ref) in lease_agg.
-- 2. Remove the dead non-legacy collection_run JOIN collection_run_work branch from collection_user_summary's
--    legacy member_agg, and drop the AS MATERIALIZED fences on legacy_orders/legacy_pkgs so selective single-run
--    and domain-scoped queries can push predicates down cleanly.
-- 3. Drop the unused collection_work_order_legacy_parent_idx added in 0317.

DROP INDEX IF EXISTS collection_work_order_legacy_parent_idx;

CREATE OR REPLACE VIEW collection_user_order AS
 SELECT DISTINCT relation.run_ref, usage.domain_ref, relation.work_order_ref, false AS legacy
 FROM collection_run_order relation
 JOIN collection_work_order_domain_usage usage USING (work_order_ref)
 UNION ALL
 SELECT DISTINCT COALESCE(parent.work_order_ref, root.work_order_ref, w.work_order_ref) AS run_ref,
        usage.domain_ref,
        w.work_order_ref,
        true AS legacy
 FROM collection_work_order w
 JOIN collection_work_order_domain_usage usage USING (work_order_ref)
 LEFT JOIN collection_work_order root
   ON root.work_order_ref::text = (w.stop_conditions #>> '{progressiveArchive,rootWorkOrderRef}')
  AND root.target_ref = w.target_ref
  AND (root.stop_conditions #>> '{progressiveArchive,rootWorkOrderRef}') = root.work_order_ref::text
  AND EXISTS (
      SELECT 1 FROM collection_work_order_domain_usage u
      WHERE u.work_order_ref = root.work_order_ref AND u.domain_ref = usage.domain_ref
  )
 LEFT JOIN collection_work_order parent
   ON parent.work_order_ref::text = (w.stop_conditions ->> 'collectionUserParentRef')
  AND parent.target_ref = w.target_ref
  AND parent.lane IN ('patrol', 'deep_archive')
  AND EXISTS (
      SELECT 1 FROM collection_work_order_domain_usage u
      WHERE u.work_order_ref = parent.work_order_ref AND u.domain_ref = usage.domain_ref
  )
  AND EXISTS (
      SELECT 1
      FROM jsonb_array_elements(COALESCE(w.stop_conditions -> 'collectionUserOrigins', '[]'::jsonb)) origin(value)
      WHERE (origin.value ->> 'workOrderRef') = parent.work_order_ref::text
  )
 WHERE NOT EXISTS (
     SELECT 1 FROM collection_run_order r WHERE r.work_order_ref = w.work_order_ref
 );

-- Column list and JSONB body stay identical to 0259_collection_history_queue_projection.sql.
CREATE OR REPLACE VIEW collection_user_summary AS
 SELECT r.run_ref, r.domain_ref, r.created_at, r.name, r.ended, r.needs_attention, r.has_results,
        to_jsonb(r) || jsonb_build_object('legacy', false) AS body
 FROM collection_run_summary r
 UNION ALL
 SELECT
     legacy_rows.run_ref,
     legacy_rows.domain_ref,
     root.created_at,
     COALESCE(t.display_name, t.identity_key),
     legacy_rows.ended,
     false,
     COALESCE(legacy_rows.has_results, false),
     jsonb_build_object(
         'run_ref', legacy_rows.run_ref,
         'domain_ref', legacy_rows.domain_ref,
         'domain_name', d.name,
         'name', COALESCE(t.display_name, t.identity_key),
         'source_kind', CASE WHEN root.lane = 'patrol' THEN 'patrol' WHEN legacy_rows.root_has_mat_ref IS NOT NULL THEN 'supplement' ELSE 'archive' END,
         'comment_mode', NULL,
         'work_limit', root.max_works,
         'scope_frozen_at', NULL,
         'legacy', true,
         'revision', NULL,
         'control_intent', NULL,
         'phase', CASE WHEN legacy_rows.ended THEN 'ended' ELSE 'discovery' END,
         'ended', legacy_rows.ended,
         'created_at', root.created_at,
         'updated_at', COALESCE(legacy_rows.latest_accepted_at, root.created_at),
         'selected_works', COALESCE(legacy_rows.selected_works, 0),
         'available_details', COALESCE(legacy_rows.available_details, 0),
         'reused_details', NULL,
         'new_comments', NULL,
         'discovery_reason', '历史参数按原执行记录核对',
         'live_leases', CASE WHEN legacy_rows.has_leased_order THEN COALESCE(legacy_rows.live_leases, 0) ELSE 0 END,
         'delivered_comments', COALESCE(legacy_rows.delivered_comments, 0)
     )
 FROM (
     WITH legacy_orders AS (
         SELECT
             relation.run_ref,
             relation.domain_ref,
             relation.work_order_ref,
             w.queue_state,
             w.expires_at
         FROM collection_user_order relation
         JOIN collection_work_order w USING (work_order_ref)
         WHERE relation.legacy
     ),
     grouped AS (
         SELECT
             run_ref,
             domain_ref,
             NOT bool_or(
                 queue_state = 'leased'
                 OR (queue_state = 'queued' AND (expires_at IS NULL OR expires_at > scope_001_now()))
             ) AS ended,
             bool_or(queue_state = 'leased') AS has_leased_order
         FROM legacy_orders
         GROUP BY run_ref, domain_ref
     ),
     legacy_pkgs AS (
         SELECT DISTINCT lo.run_ref, lo.domain_ref, pkg.package_ref, pkg.accepted_at, pkg.package_kind
         FROM legacy_orders lo
         JOIN collection_work_order_lease lease USING (work_order_ref)
         JOIN collection_work_order_lease_task task USING (lease_ref)
         JOIN linggan_runtime_capture_package pkg ON pkg.task_id = task.task_id
         JOIN linggan_runtime_submission_receipt receipt USING (package_ref)
         WHERE receipt.material_admission = 'ACCEPTED'
     ),
     pkg_agg AS (
         SELECT
             run_ref,
             domain_ref,
             max(accepted_at) AS latest_accepted_at,
             bool_or(package_kind IN ('content_detail', 'comments', 'replies')) AS has_results
         FROM legacy_pkgs
         GROUP BY run_ref, domain_ref
     ),
     detail_agg AS (
         SELECT
             p.run_ref,
             p.domain_ref,
             count(DISTINCT detail.content_public_ref) AS available_details
         FROM legacy_pkgs p
         JOIN linggan_material_content_detail detail USING (package_ref)
         GROUP BY p.run_ref, p.domain_ref
     ),
     comment_agg AS (
         SELECT
             p.run_ref,
             p.domain_ref,
             count(DISTINCT (c.content_public_ref, c.comment_external_id)) AS delivered_comments
         FROM legacy_pkgs p
         JOIN linggan_material_comment c USING (package_ref)
         WHERE NOT EXISTS (
             SELECT 1 FROM linggan_material_comment_restriction r
             WHERE r.content_public_ref = c.content_public_ref AND r.comment_external_id = c.comment_external_id
         )
         GROUP BY p.run_ref, p.domain_ref
     ),
     member_agg AS (
         SELECT run_ref, domain_ref, count(*) AS selected_works
         FROM (
             SELECT lo.run_ref, lo.domain_ref, m.content_public_ref
             FROM legacy_orders lo JOIN collection_work_order_material_target m USING (work_order_ref)
             UNION
             SELECT p.run_ref, p.domain_ref, f.content_public_ref
             FROM legacy_pkgs p JOIN linggan_material_discovery_finding f USING (package_ref)
         ) all_members
         GROUP BY run_ref, domain_ref
     ),
     lease_agg AS (
         SELECT lo.run_ref, lo.domain_ref, count(DISTINCT lease.lease_ref) AS live_leases
         FROM legacy_orders lo
         JOIN collection_work_order_lease lease USING (work_order_ref)
         WHERE lo.queue_state = 'leased'
           AND lease.released_at IS NULL
           AND lease.expires_at > scope_001_now()
         GROUP BY lo.run_ref, lo.domain_ref
     ),
     root_has_mat AS (
         SELECT DISTINCT work_order_ref FROM collection_work_order_material_target
     )
     SELECT
         grouped.run_ref,
         grouped.domain_ref,
         grouped.ended,
         grouped.has_leased_order,
         pa.latest_accepted_at,
         pa.has_results,
         da.available_details,
         ca.delivered_comments,
         ma.selected_works,
         la.live_leases,
         rhm.work_order_ref AS root_has_mat_ref
     FROM grouped
     LEFT JOIN pkg_agg pa ON pa.run_ref = grouped.run_ref AND pa.domain_ref = grouped.domain_ref
     LEFT JOIN detail_agg da ON da.run_ref = grouped.run_ref AND da.domain_ref = grouped.domain_ref
     LEFT JOIN comment_agg ca ON ca.run_ref = grouped.run_ref AND ca.domain_ref = grouped.domain_ref
     LEFT JOIN member_agg ma ON ma.run_ref = grouped.run_ref AND ma.domain_ref = grouped.domain_ref
     LEFT JOIN lease_agg la ON la.run_ref = grouped.run_ref AND la.domain_ref = grouped.domain_ref
     LEFT JOIN root_has_mat rhm ON rhm.work_order_ref = grouped.run_ref
 ) legacy_rows
 JOIN collection_work_order root ON root.work_order_ref = legacy_rows.run_ref
 JOIN collection_observation_target t ON t.target_ref = root.target_ref
 JOIN observation_domain d ON d.domain_ref = legacy_rows.domain_ref;
