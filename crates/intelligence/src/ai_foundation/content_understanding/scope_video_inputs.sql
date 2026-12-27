SELECT s.n, s.work_ref, p.payload->'records'->d.record_ordinal->'payload' AS payload
FROM unnest($1::int[], $2::uuid[], $3::text[]) AS s(n,work_ref,cutoff)
JOIN linggan_material_content_detail d ON d.content_public_ref=s.work_ref
JOIN linggan_runtime_capture_package p USING(package_ref)
JOIN linggan_runtime_submission_receipt r ON r.attempt_id=p.attempt_id
JOIN linggan_runtime_record_disposition x ON x.package_ref=d.package_ref AND x.record_ordinal=d.record_ordinal
WHERE d.created_at<=s.cutoff::timestamptz AND p.accepted_at<=s.cutoff::timestamptz
  AND r.material_admission='ACCEPTED' AND x.disposition<>'quarantined'
