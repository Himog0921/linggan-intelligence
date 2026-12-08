WITH clock AS (
    SELECT date_trunc('week', statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date AS current_week
), requested AS (
    SELECT current_week,
           CASE WHEN $1 = 'current' THEN current_week
                WHEN pg_input_is_valid($1,'date') THEN $1::date END AS week
    FROM clock
)
SELECT jsonb_build_object(
    'week', to_char(week, 'YYYY-MM-DD'), 'weekLabel', '第 ' || extract(week FROM week)::int || ' 周',
    'range', jsonb_build_object('start', to_char(week, 'YYYY-MM-DD'), 'end', to_char(week+6, 'YYYY-MM-DD')),
    'isCurrent', week=current_week, 'pickedAt', NULL,
    'nextPickAt', (to_jsonb(((current_week+7)::timestamp AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'UTC') #>> '{}') || 'Z')
FROM requested WHERE extract(isodow FROM week)=1
