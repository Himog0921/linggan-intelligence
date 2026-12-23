WITH station AS (
 SELECT station_ref FROM execution_station WHERE station_ref=$1 FOR UPDATE
)
SELECT EXISTS (SELECT 1 FROM insights_comment_plan_attempt WHERE station_ref=$1 AND ended_at IS NULL) AS busy,
 count(*) FILTER (WHERE (a.started_at AT TIME ZONE 'Asia/Shanghai')::date =
                    (scope_001_now() AT TIME ZONE 'Asia/Shanghai')::date) AS today,
 count(*) FILTER (WHERE r.authorization_ref=$2) AS all_runs
FROM station s
JOIN insights_comment_plan_attempt a USING(station_ref)
JOIN collection_run r ON r.run_ref=a.collection_run_ref
