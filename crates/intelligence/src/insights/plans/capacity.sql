-- The station has a single active slot. Run budgets follow the authorized
-- schedule, including attempts made before a station was replaced.
WITH station AS (
 SELECT station_ref FROM execution_station WHERE station_ref=$1 FOR UPDATE
)
SELECT EXISTS (SELECT 1 FROM insights_comment_plan_attempt a JOIN station USING(station_ref)
               WHERE a.ended_at IS NULL) AS busy,
 count(*) FILTER (WHERE r.domain_ref=$3 AND
     (a.started_at AT TIME ZONE 'Asia/Shanghai')::date =
     (scope_001_now() AT TIME ZONE 'Asia/Shanghai')::date) AS today,
 count(*) FILTER (WHERE r.authorization_ref=$2) AS all_runs
FROM insights_comment_plan_attempt a
JOIN collection_run r ON r.run_ref=a.collection_run_ref
WHERE NOT a.reused AND (r.authorization_ref=$2 OR r.domain_ref=$3)
