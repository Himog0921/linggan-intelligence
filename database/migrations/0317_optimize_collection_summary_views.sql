-- Wave 2 (PR-2A): Eliminate O(N) correlated SubPlan amplification and missing join indexes
-- in collection_run_summary and collection_user_summary.
--
-- Empirically verified on linggan_intelligence_dev (2026-12-30):
-- 1) linggan_runtime_capture_package (30,680 rows / 102 MB) lacked an index on (task_id),
--    linggan_runtime_submission_receipt lacked an index on (package_ref) WHERE material_admission='ACCEPTED',
--    and linggan_material_comment_first_admission lacked an index on (first_package_ref).
-- 2) collection_run_summary previously executed 14 correlated SubPlans per run (evaluating
--    collection_run_package 6x per run -> 1,615 ms / 568,572 buffer reads for 10 runs).
-- 3) collection_user_summary previously executed 5 correlated SubPlans per legacy group
--    (evaluating collection_user_order & collection_user_package per row -> 4,711 ms /
--    1,627,781 buffer reads for 50 rows; >30 s on 50-row filtered join).
-- 4) Decorrelating both views into grouped CTEs + adding the 3 missing join indexes preserves
--    100% row-for-row, byte-for-byte JSONB parity (0 diffs verified across all 10 live runs
--    and 50 live legacy groups) while cutting full-set execution from >30 s to ~287 ms even
--    before the new indexes take effect.

CREATE INDEX IF NOT EXISTS linggan_runtime_capture_package_task_id_idx
    ON linggan_runtime_capture_package (task_id)
    INCLUDE (package_ref, accepted_at, package_kind);

CREATE INDEX IF NOT EXISTS linggan_runtime_submission_receipt_accepted_package_idx
    ON linggan_runtime_submission_receipt (package_ref)
    WHERE material_admission = 'ACCEPTED';

CREATE INDEX IF NOT EXISTS linggan_material_comment_first_admission_package_idx
    ON linggan_material_comment_first_admission (first_package_ref);

CREATE INDEX IF NOT EXISTS collection_work_order_legacy_parent_idx
    ON collection_work_order (target_ref, (stop_conditions->>'collectionUserParentRef'))
    WHERE stop_conditions ? 'collectionUserParentRef';

-- Disjoint branches (legacy=false vs legacy=true) are unique by (work_order_ref, domain_ref),
-- so UNION ALL avoids a redundant global Sort+Unique on every reference.
CREATE OR REPLACE VIEW collection_user_order AS
 SELECT relation.run_ref, usage.domain_ref, relation.work_order_ref, false AS legacy
 FROM collection_run_order relation
 JOIN collection_work_order_domain_usage usage USING (work_order_ref)
 UNION ALL
 SELECT COALESCE(parent.work_order_ref, root.work_order_ref, w.work_order_ref) AS run_ref,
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

-- Column list and semantics stay identical to 0150_collection_run_comment_target.sql.
CREATE OR REPLACE VIEW collection_run_summary AS
 WITH run_pkg AS (
     SELECT DISTINCT relation.run_ref, package.package_ref, package.accepted_at, package.package_kind
     FROM collection_run_order relation
     JOIN collection_work_order_lease lease USING (work_order_ref)
     JOIN collection_work_order_lease_task task USING (lease_ref)
     JOIN linggan_runtime_capture_package package ON package.task_id = task.task_id
     JOIN linggan_runtime_submission_receipt receipt USING (package_ref)
     WHERE receipt.material_admission = 'ACCEPTED'
 ),
 order_stats AS (
     SELECT
         o.run_ref,
         count(DISTINCT o.work_order_ref) FILTER (WHERE w.queue_state = 'queued') AS queued_orders,
         count(DISTINCT l.lease_ref) FILTER (WHERE l.released_at IS NULL AND l.expires_at > scope_001_now()) AS live_leases,
         COALESCE(
             jsonb_agg(DISTINCT jsonb_build_object('stationRef', st.station_ref, 'name', st.display_name))
                 FILTER (WHERE st.station_ref IS NOT NULL),
             '[]'::jsonb
         ) AS stations
     FROM collection_run_order o
     LEFT JOIN collection_work_order w ON w.work_order_ref = o.work_order_ref
     LEFT JOIN collection_work_order_lease l ON l.work_order_ref = o.work_order_ref
     LEFT JOIN execution_station st ON st.station_ref = l.station_ref
     GROUP BY o.run_ref
 ),
 work_stats AS (
     SELECT
         w.run_ref,
         count(*) AS selected_works,
         count(*) FILTER (WHERE COALESCE((w.checkpoint->>'commentsComplete')::boolean, false)) AS completed_discussions,
         count(*) FILTER (WHERE w.gap_reason IS NOT NULL) AS gap_works,
         count(*) FILTER (WHERE w.reused_detail_package_ref IS NOT NULL) AS reused_details
     FROM collection_run_work w
     GROUP BY w.run_ref
 ),
 detail_works AS (
     SELECT DISTINCT p.run_ref, d.content_public_ref
     FROM run_pkg p
     JOIN linggan_material_content_detail d USING (package_ref)
 ),
 avail_stats AS (
     SELECT
         w.run_ref,
         count(*) FILTER (WHERE w.reused_detail_package_ref IS NOT NULL OR dw.content_public_ref IS NOT NULL) AS available_details
     FROM collection_run_work w
     LEFT JOIN detail_works dw ON dw.run_ref = w.run_ref AND dw.content_public_ref = w.content_public_ref
     GROUP BY w.run_ref
 ),
 pkg_stats AS (
     SELECT
         run_ref,
         max(accepted_at) AS latest_delivery_at,
         bool_or(package_kind IN ('content_detail', 'comments', 'replies')) AS has_result_package
     FROM run_pkg
     GROUP BY run_ref
 ),
 delivered_stats AS (
     SELECT
         p.run_ref,
         count(DISTINCT (c.content_public_ref, c.comment_external_id)) AS delivered_comments
     FROM run_pkg p
     JOIN linggan_material_comment c USING (package_ref)
     WHERE NOT EXISTS (
         SELECT 1 FROM linggan_material_comment_restriction r
         WHERE r.content_public_ref = c.content_public_ref AND r.comment_external_id = c.comment_external_id
     )
     GROUP BY p.run_ref
 ),
 new_c_stats AS (
     SELECT
         p.run_ref,
         count(*) AS new_comments
     FROM run_pkg p
     JOIN linggan_material_comment_first_admission first ON first.first_package_ref = p.package_ref
     WHERE NOT EXISTS (
         SELECT 1 FROM linggan_material_comment_restriction r
         WHERE r.content_public_ref = first.content_public_ref AND r.comment_external_id = first.comment_external_id
     )
     GROUP BY p.run_ref
 ),
 cum_c_stats AS (
     SELECT
         w.run_ref,
         count(DISTINCT (c.content_public_ref, c.comment_external_id)) AS cumulative_comments
     FROM collection_run_work w
     JOIN linggan_material_comment c ON c.content_public_ref = w.content_public_ref
     WHERE NOT EXISTS (
         SELECT 1 FROM linggan_material_comment_restriction r
         WHERE r.content_public_ref = c.content_public_ref AND r.comment_external_id = c.comment_external_id
     )
     GROUP BY w.run_ref
 ),
 recv_c_stats AS (
     SELECT
         p.run_ref,
         count(DISTINCT (rec.value->'sourceObject'->>'externalId', COALESCE(rec.value->'payload'->>'commentId', rec.value->'payload'->>'id'))) AS received_comments
     FROM run_pkg p
     JOIN linggan_runtime_capture_package raw USING (package_ref)
     CROSS JOIN LATERAL jsonb_array_elements(raw.payload->'records') rec(value)
     WHERE p.package_kind IN ('comments', 'replies')
       AND raw.package_kind IN ('comments', 'replies')
       AND COALESCE(rec.value->'payload'->>'commentId', rec.value->'payload'->>'id', '') <> ''
     GROUP BY p.run_ref
 )
 SELECT
     run.run_ref,run.idempotency_key,run.request_hash,run.domain_ref,run.source_kind,run.source_target_ref,
     run.execution_target_ref,run.parent_run_ref,run.name,run.search_query,run.ranking,run.work_limit,
     run.comment_mode,run.authorization_ref,run.control_intent,run.revision,run.phase,run.scope_frozen_at,
     run.discovery_reason,run.created_at,run.updated_at,run.ended_at,
     domain.name AS domain_name,domain.status AS domain_status,
     COALESCE(os.queued_orders, 0) AS queued_orders,
     COALESCE(os.live_leases, 0) AS live_leases,
     COALESCE(ws.selected_works, 0) AS selected_works,
     COALESCE(ws.completed_discussions, 0) AS completed_discussions,
     COALESCE(ws.gap_works, 0) AS gap_works,
     COALESCE(av.available_details, 0) AS available_details,
     COALESCE(ws.reused_details, 0) AS reused_details,
     COALESCE(dc.delivered_comments, 0) AS delivered_comments,
     COALESCE(nc.new_comments, 0) AS new_comments,
     COALESCE(cc.cumulative_comments, 0) AS cumulative_comments,
     COALESCE(rc.received_comments, 0) AS received_comments,
     ps.latest_delivery_at,
     COALESCE(os.stations, '[]'::jsonb) AS stations,
     (run.control_intent = 'stopped' OR run.phase = 'ended') AS ended,
     (run.phase = 'blocked' OR COALESCE(ws.gap_works, 0) > 0) AS needs_attention,
     (COALESCE(ws.selected_works, 0) > 0 AND (COALESCE(ws.reused_details, 0) > 0 OR COALESCE(ps.has_result_package, false))) AS has_results,
     run.comment_target
 FROM collection_run run
 JOIN observation_domain domain USING (domain_ref)
 LEFT JOIN order_stats os ON os.run_ref = run.run_ref
 LEFT JOIN work_stats ws ON ws.run_ref = run.run_ref
 LEFT JOIN avail_stats av ON av.run_ref = run.run_ref
 LEFT JOIN pkg_stats ps ON ps.run_ref = run.run_ref
 LEFT JOIN delivered_stats dc ON dc.run_ref = run.run_ref
 LEFT JOIN new_c_stats nc ON nc.run_ref = run.run_ref
 LEFT JOIN cum_c_stats cc ON cc.run_ref = run.run_ref
 LEFT JOIN recv_c_stats rc ON rc.run_ref = run.run_ref;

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
     WITH legacy_orders AS MATERIALIZED (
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
     legacy_pkgs AS MATERIALIZED (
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
             SELECT r.run_ref, r.domain_ref, w.content_public_ref
             FROM collection_run r JOIN collection_run_work w USING (run_ref)
             UNION
             SELECT lo.run_ref, lo.domain_ref, m.content_public_ref
             FROM legacy_orders lo JOIN collection_work_order_material_target m USING (work_order_ref)
             UNION
             SELECT p.run_ref, p.domain_ref, f.content_public_ref
             FROM legacy_pkgs p JOIN linggan_material_discovery_finding f USING (package_ref)
         ) all_members
         GROUP BY run_ref, domain_ref
     ),
     lease_agg AS (
         SELECT lo.run_ref, lo.domain_ref, count(*) AS live_leases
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
