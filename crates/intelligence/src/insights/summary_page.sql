, limited AS MATERIALIZED (
 SELECT * FROM summary_filtered WHERE $8::uuid IS NULL OR
 (coalesce(position,'-Infinity'::numeric),profile_ref)<(coalesce($9::text::numeric,'-Infinity'::numeric),$8)
 ORDER BY position DESC NULLS LAST,profile_ref DESC LIMIT $10
)
