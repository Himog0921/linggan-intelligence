WITH active_declared AS (
    SELECT pi.station_ref, jsonb_array_elements_text(pi.capabilities) AS capability
    FROM plugin_installation pi
    WHERE pi.station_ref = ANY($1::uuid[]) AND pi.superseded_at IS NULL
), successes AS (
    SELECT pi.station_ref, p.package_kind AS capability,
           count(*) AS successes, max(p.accepted_at) AS last_success_at
    FROM linggan_runtime_capture_package p
    JOIN plugin_installation pi ON pi.install_key = p.producer_instance_id::text
    WHERE pi.station_ref = ANY($1::uuid[])
      AND p.accepted_at > scope_001_now() - make_interval(days => $2)
    GROUP BY 1, 2
), failures AS (
    SELECT pi.station_ref, tk.task_spec->'capabilitiesRequested'->>0 AS capability,
           count(*) FILTER (WHERE f.failure_code = 'capability_not_executable_here') AS capability_failures,
           count(*) FILTER (WHERE f.failure_code <> 'capability_not_executable_here') AS execution_failures,
           max(f.occurred_at) AS last_failure_at
    FROM collection_work_order_lease_task_dispatch_failure f
    JOIN plugin_installation pi ON pi.installation_ref = f.installation_ref
    JOIN linggan_runtime_task tk ON tk.task_id = f.task_id
    WHERE pi.station_ref = ANY($1::uuid[])
      AND f.occurred_at > scope_001_now() - make_interval(days => $2)
    GROUP BY 1, 2
)
SELECT station_ref, capability, d.capability IS NOT NULL AS declared,
       COALESCE(s.successes, 0) AS successes,
       linggan_human_moment(s.last_success_at) AS last_success_at,
       COALESCE(fl.capability_failures, 0) AS capability_failures,
       COALESCE(fl.execution_failures, 0) AS execution_failures,
       linggan_human_moment(fl.last_failure_at) AS last_failure_at
FROM active_declared d
FULL JOIN successes s USING (station_ref, capability)
FULL JOIN failures fl USING (station_ref, capability)
ORDER BY station_ref, capability
