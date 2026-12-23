-- Post-cutover proof for both the fresh schema and populated upgrade.
DO $$
BEGIN
 IF EXISTS (SELECT 1 FROM pg_class WHERE relnamespace=current_schema::regnamespace
            AND relname ~ 'opportunity|linggan_topic_pool_')
 OR EXISTS (SELECT 1 FROM pg_proc WHERE pronamespace=current_schema::regnamespace
            AND (proname ~ 'opportunity|linggan_topic_pool_' OR prosrc ~ 'linggan_opportunity_|linggan_topic_pool_'))
 OR EXISTS (SELECT 1 FROM pg_trigger t JOIN pg_class c ON c.oid=t.tgrelid
            WHERE c.relnamespace=current_schema::regnamespace AND t.tgname ~ 'opportunity|topic_pool_') THEN
   RAISE EXCEPTION 'Legacy weekly selection objects still exist';
 END IF;
 IF linggan_material_observed_at('bad-time') IS NOT NULL
 OR linggan_material_observed_at(NULL) IS NOT NULL
 OR linggan_material_observed_at('2026-12-01 08:00+08') IS DISTINCT FROM '2026-12-01 00:00Z'::timestamptz
 OR linggan_material_observed_at('2026-12-01 00:00Z') IS DISTINCT FROM '2026-12-01 00:00Z'::timestamptz
 OR linggan_material_observed_at('2026-12-01 08:00') IS DISTINCT FROM '2026-12-01 00:00Z'::timestamptz THEN
   RAISE EXCEPTION 'Shared observation time regression';
 END IF;
 PERFORM * FROM linggan_material_content_author_at(gen_random_uuid(), now());
 PERFORM * FROM linggan_material_comment_current LIMIT 1;
 PERFORM * FROM linggan_material_comment_platform_time_current LIMIT 1;
 PERFORM * FROM linggan_creation_source_withdrawal LIMIT 1;
 PERFORM * FROM insights_note_semantic_profile LIMIT 1;
 PERFORM * FROM insights_comment_plan LIMIT 1;
END $$;
