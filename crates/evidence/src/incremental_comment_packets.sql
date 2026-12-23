-- A stored receipt can contain quarantined rows, belong to an expired lease,
-- or even describe a different target when zero rows were submitted. Preserve
-- those packets for accounting but never use them to prove traversal.
SELECT p.package_kind,p.coverage,
       (NOT $2 OR ((p.coverage->'target') @> (task.task_spec->'target')
        AND p.platform=task.task_spec->>'platform'
        AND task.task_spec->'capabilitiesRequested' ? p.package_kind
        AND (p.package_kind<>'comments' OR
             p.coverage#>>'{target,commentCollection,noteId}'=task.task_spec#>>'{target,contentExternalId}')
        AND (p.package_kind<>'content_detail' OR EXISTS(
             SELECT 1 FROM linggan_material_content_detail d WHERE d.package_ref=p.package_ref
             AND d.content_public_ref=o.content_public_ref))
        AND NOT EXISTS(SELECT 1 FROM linggan_runtime_record_disposition d
             WHERE d.package_ref=p.package_ref AND d.disposition<>'accepted_for_library_content')
       ) IS TRUE) AS usable
FROM collection_run_order o
JOIN collection_work_order_lease l USING(work_order_ref)
JOIN collection_work_order_lease_task t USING(lease_ref)
JOIN linggan_runtime_task task ON task.task_id=t.task_id
JOIN linggan_runtime_capture_package p ON p.task_id=t.task_id
JOIN linggan_runtime_submission_receipt r USING(package_ref)
WHERE o.work_order_ref=$1 AND r.material_admission='ACCEPTED'
 AND (NOT $2 OR r.execution_effect='COMPLETED_LIVE_STEP')
