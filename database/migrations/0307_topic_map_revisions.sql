-- Invalidate derived topic pages in the same transaction as their sources.
-- The time-sensitive disposition ledger remains a live read.
CREATE TABLE linggan_topic_page_generation (
    source oid NOT NULL,
    writer integer NOT NULL,
    generation xid8 NOT NULL,
    PRIMARY KEY (source, writer)
);

-- Only the precomputed default-domain landing page. Never an authority.
CREATE UNLOGGED TABLE linggan_topic_landing (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    domain_ref uuid NOT NULL,
    built_at timestamptz NOT NULL,
    revision jsonb NOT NULL,
    qualified bytea NOT NULL,
    body bytea NOT NULL
);

-- A PostgreSQL backend runs one transaction at a time. Distinct backends
-- write independent keys, including when transactions commit in reverse order.
CREATE FUNCTION linggan_mark_topic_revision() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $mark$
BEGIN
    EXECUTE format('INSERT INTO %I.linggan_topic_page_generation AS g
        VALUES ($1, pg_backend_pid(), pg_current_xact_id())
        ON CONFLICT (source, writer) DO UPDATE SET generation = excluded.generation
        WHERE g.generation <> excluded.generation', TG_TABLE_SCHEMA)
    USING TG_RELID;
    RETURN NULL;
END
$mark$;
REVOKE ALL ON FUNCTION linggan_mark_topic_revision() FROM PUBLIC;

DO $install$
DECLARE
    source_name text;
BEGIN
    -- All SOURCE_TABLES except the time-dependent disposition ledger.
    FOREACH source_name IN ARRAY ARRAY[
        'observation_domain',
        'observation_domain_target',
        'collection_monitor_rule',
        'collection_monitor_rule_revision',
        'collection_observation_target',
        'collection_work_order',
        'collection_work_order_domain_usage',
        'collection_work_order_lease',
        'collection_work_order_lease_task',
        'collection_acquisition_request',
        'collection_admission_decision',
        'plugin_installation',
        'linggan_ai_task_config',
        'linggan_creator_account_research_request',
        'linggan_creator_account_research_result',
        'linggan_creator_author_override',
        'linggan_creator_discovery_threshold',
        'linggan_creator_research_request',
        'linggan_creator_research_result',
        'linggan_creator_work_override',
        'linggan_model_workspace',
        'linggan_model_config',
        'linggan_historical_image_inventory',
        'linggan_material_content',
        'linggan_material_content_detail',
        'linggan_material_discovery_finding',
        'linggan_material_author_profile',
        'linggan_material_comment',
        'linggan_material_comment_engagement',
        'linggan_material_comment_platform_time',
        'linggan_material_comment_restriction',
        'linggan_material_comment_first_admission',
        'linggan_material_domain_usage',
        'linggan_material_lane_observation',
        'linggan_material_content_hashtag',
        'linggan_material_hashtag_projection',
        'linggan_material_derived_text',
        'linggan_material_media_candidate',
        'linggan_material_media_origin',
        'linggan_material_unit',
        'linggan_material_reading',
        'linggan_material_reading_selection',
        'linggan_media_acquisition_work',
        'linggan_media_blob',
        'linggan_media_derivative',
        'linggan_media_download_attempt',
        'linggan_media_materialization',
        'linggan_media_observation',
        'linggan_media_ocr_retirement',
        'linggan_media_processing_job',
        'linggan_media_processing_job_event',
        'linggan_media_processing_work',
        'linggan_media_resource_relation',
        'linggan_media_slot',
        'linggan_runtime_attempt',
        'linggan_runtime_task',
        'linggan_runtime_capture_package',
        'linggan_runtime_submission_receipt',
        'linggan_runtime_record_disposition',
        'linggan_content_understanding_request',
        'linggan_content_understanding_result',
        'linggan_content_understanding_offline_recovery',
        'linggan_comment_research_request',
        'linggan_comment_research_result',
        'linggan_ops_account',
        'linggan_ops_publication',
        'linggan_ops_publication_material_projection',
        'linggan_ops_view_report',
        'linggan_topic_classification_run',
        'linggan_topic_definition',
        'linggan_topic_map_alternative',
        'linggan_topic_map_alternative_evidence',
        'linggan_topic_map_binding',
        'linggan_topic_map_breakout',
        'linggan_topic_map_concept_relation',
        'linggan_topic_map_concept_rule',
        'linggan_topic_map_discussion_unit',
        'linggan_topic_map_membership',
        'linggan_topic_map_own_creator',
        'linggan_topic_map_performance_rule',
        'linggan_topic_map_structure_source',
        'linggan_topic_map_unit_assignment',
        'linggan_topic_map_unit_resolution',
        'linggan_topic_map_viewed',
        'linggan_topic_map_work_annotation',
        'linggan_topic_material_member',
        'linggan_topic_assignment_unit',
        'linggan_topic_assignment_unit_window',
        'linggan_topic_assignment_window_failure',
        'linggan_topic_research_dispatch',
        'linggan_topic_research_result',
        'linggan_topic_work_research_points_request',
        'linggan_topic_work_research_points_result',
        'linggan_content_understanding_core_revision',
        'linggan_topic_research_run',
        'linggan_topic_research_window',
        'linggan_topic_workspace'
    ] LOOP
        EXECUTE format('CREATE TRIGGER lgi_topic_map_mark_v1
            AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE ON %I.%I
            FOR EACH STATEMENT EXECUTE FUNCTION linggan_mark_topic_revision()',
            current_schema(), source_name);
        EXECUTE format('ALTER TABLE %I.%I ENABLE ALWAYS TRIGGER lgi_topic_map_mark_v1',
            current_schema(), source_name);
    END LOOP;
END
$install$;
