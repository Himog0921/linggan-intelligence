FROM unnest($1::int[], $2::uuid[], $3::text[]) AS s(n,work_ref,cutoff)
JOIN linggan_content_understanding_saved_core core ON core.work_ref=s.work_ref
JOIN linggan_content_understanding_request request USING(request_ref)
WHERE core.method_version=$4 AND core.result IS NOT NULL AND core.created_at<=s.cutoff::timestamptz
ORDER BY s.n,core.work_ref,core.created_at DESC,core.request_ref DESC
