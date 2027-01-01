-- Retire legacy topics, topic_map, topic_workspace, topic_research legacy tables,
-- and operating_direction (51 tables + 2 views + 6 functions + all 0307 triggers).
-- Insights V2 (TaskKey::TopicResearch / Lane::CommentDiscovery, insights_topic_bookmark,
-- insights_topic_feedback, insights_reading_task_topic) stays active and intact.
-- Existing theme display names are preserved in insights_theme_directory for P14 topics/themes.sql.
-- No CASCADE. Unexpected consumers must stop the migration before commit.

-- 1. Retire direction_list_draft & direction_proposal AI tasks (keep topic_research active for Insights V2!)
UPDATE linggan_ai_task
SET lifecycle = 'retired'
WHERE task_key IN ('direction_list_draft', 'direction_proposal')
  AND lifecycle <> 'retired';

DO $$
DECLARE
    retired_task text;
    cmd_ref uuid;
BEGIN
    FOREACH retired_task IN ARRAY ARRAY['direction_list_draft', 'direction_proposal'] LOOP
        IF EXISTS (
            SELECT 1 FROM linggan_ai_control
            WHERE scope_key = 'task:' || retired_task AND enabled
        ) THEN
            cmd_ref := gen_random_uuid();
            INSERT INTO linggan_ai_command (command_ref, operation, payload, receipt)
            VALUES (
                cmd_ref,
                'task_retire',
                jsonb_build_object('taskKey', retired_task),
                jsonb_build_object('taskKey', retired_task, 'enabled', false)
            );
            UPDATE linggan_ai_control
            SET enabled = false,
                revision = revision + 1,
                actor_kind = 'system',
                reason = 'task_retired',
                command_ref = cmd_ref,
                updated_at = scope_001_now()
            WHERE scope_key = 'task:' || retired_task
              AND enabled;
        END IF;
    END LOOP;
END $$;

UPDATE linggan_ai_batch_item_control AS item_control
SET state = 'cancelled',
    usable = false,
    failure_code = 'task_retired',
    finished_at = scope_001_now()
FROM linggan_ai_batch_item AS item
JOIN linggan_ai_batch AS batch USING (batch_ref)
WHERE item_control.item_ref = item.item_ref
  AND batch.task_key IN ('direction_list_draft', 'direction_proposal')
  AND item_control.state = 'pending'
  AND (
      item_control.invocation_ref IS NULL
      OR NOT EXISTS (
          SELECT 1 FROM linggan_model_invocation AS invocation
          WHERE invocation.invocation_ref = item_control.invocation_ref
            AND (invocation.state = 'running' OR invocation.finished_at IS NULL)
      )
  );

UPDATE linggan_ai_batch_control AS batch_control
SET cancel_requested = true,
    revision = batch_control.revision + 1,
    stop_reason = COALESCE(batch_control.stop_reason, 'task_retired')
FROM linggan_ai_batch AS batch
WHERE batch_control.batch_ref = batch.batch_ref
  AND batch.task_key IN ('direction_list_draft', 'direction_proposal')
  AND batch_control.state = 'open'
  AND NOT batch_control.cancel_requested;

DO $$
DECLARE candidate uuid;
BEGIN
    FOR candidate IN
        SELECT control.batch_ref FROM linggan_ai_batch_control AS control
        JOIN linggan_ai_batch AS batch USING (batch_ref)
        WHERE batch.task_key IN ('direction_list_draft', 'direction_proposal')
          AND control.state = 'open'
    LOOP
        WHILE linggan_ai_evaluate_next_round(candidate) IS NOT NULL LOOP
            NULL;
        END LOOP;
    END LOOP;
END $$;

-- 2. Preserve reviewed theme display names for Insights P14 before dropping legacy topic tables
CREATE TABLE insights_theme_directory (
    topic_ref uuid NOT NULL,
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    display_name text NOT NULL,
    PRIMARY KEY (topic_ref, domain_ref)
);

INSERT INTO insights_theme_directory (topic_ref, domain_ref, display_name)
SELECT definition.topic_ref, binding.domain_ref, definition.display_name
FROM (
    SELECT DISTINCT ON (topic_ref) topic_ref, display_name
    FROM linggan_topic_definition
    ORDER BY topic_ref, version DESC
) definition
JOIN LATERAL (
    SELECT domain_ref
    FROM linggan_topic_map_binding
    WHERE topic_ref = definition.topic_ref
    ORDER BY version DESC
    LIMIT 1
) binding ON true
ON CONFLICT (topic_ref, domain_ref) DO NOTHING;

-- 3. Remove legacy linggan_topic_map_own_creator branch from insights_first_party_author view & trigger
CREATE OR REPLACE VIEW insights_first_party_author AS
SELECT platform, platform_user_id
FROM linggan_ops_account
WHERE nullif(btrim(platform_user_id), '') IS NOT NULL;

DROP TRIGGER insights_creator_change ON linggan_topic_map_own_creator;

-- 4. Drop all remaining 0307 lgi_topic_map_mark_v1 triggers across the current schema + trigger function
DO $$
DECLARE
    tbl text;
BEGIN
    FOR tbl IN
        SELECT c.relname
        FROM pg_trigger t
        JOIN pg_class c ON c.oid = t.tgrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = current_schema()
          AND t.tgname = 'lgi_topic_map_mark_v1'
          AND NOT t.tgisinternal
        ORDER BY c.relname
    LOOP
        EXECUTE format('DROP TRIGGER lgi_topic_map_mark_v1 ON %I.%I', current_schema(), tbl);
    END LOOP;
END $$;

DROP FUNCTION linggan_mark_topic_revision();

-- 5. Sever 0119 temporary search round FK/constraints/triggers on collection tables
DROP TRIGGER topic_map_temporary_target_no_monitor ON collection_observation_target;
DROP TRIGGER topic_map_temporary_target_identity_immutable ON collection_observation_target;
DROP TRIGGER topic_map_temporary_target_no_rule ON collection_monitor_rule_revision;
DROP FUNCTION topic_map_temporary_target_no_monitor();
DROP FUNCTION topic_map_temporary_target_identity_immutable();
DROP FUNCTION topic_map_temporary_target_no_rule();

ALTER TABLE collection_observation_target DROP CONSTRAINT topic_map_temporary_target_round;
ALTER TABLE collection_observation_target DROP COLUMN purpose_round_ref;

-- 6. Drop legacy topic views
DROP VIEW linggan_topic_research_window_outcome;
DROP VIEW linggan_topic_research_v2_config;

-- 7. Drop all 51 legacy topic & operating_direction tables in strict topological order (NO CASCADE)
DROP TABLE linggan_operating_direction_revision;
DROP TABLE linggan_operating_direction_run;
DROP TABLE linggan_topic_angle_handoff;
DROP TABLE linggan_topic_assignment_window_failure;
DROP TABLE linggan_topic_collection_command;
DROP TABLE linggan_topic_collection_policy;
DROP TABLE linggan_topic_g4_definition_vector;
DROP TABLE linggan_topic_g4_shadow_result;
DROP TABLE linggan_topic_g4_work_queue;
DROP TABLE linggan_topic_import_receipt;
DROP TABLE linggan_topic_landing;
DROP TABLE linggan_topic_map_alternative_evidence;
DROP TABLE linggan_topic_map_binding;
DROP TABLE linggan_topic_map_breakout;
DROP TABLE linggan_topic_map_collection_slot;
DROP TABLE linggan_topic_map_comment_budget;
DROP TABLE linggan_topic_map_concept_relation;
DROP TABLE linggan_topic_map_concept_rule;
DROP TABLE linggan_topic_map_membership;
DROP TABLE linggan_topic_map_own_creator;
DROP TABLE linggan_topic_map_performance_rule;
DROP TABLE linggan_topic_map_search_freeze;
DROP TABLE linggan_topic_map_search_target;
DROP TABLE linggan_topic_map_structure_destination;
DROP TABLE linggan_topic_map_structure_source;
DROP TABLE linggan_topic_map_unit_assignment;
DROP TABLE linggan_topic_map_viewed;
DROP TABLE linggan_topic_map_work_annotation;
DROP TABLE linggan_topic_material_member;
DROP TABLE linggan_topic_page_generation;
DROP TABLE linggan_topic_research_automation;
DROP TABLE linggan_topic_research_dispatch;
DROP TABLE linggan_topic_research_stage;
DROP TABLE linggan_topic_research_stage_result;
DROP TABLE linggan_topic_work_research_points_result;
DROP TABLE linggan_topic_assignment_unit_window;
DROP TABLE linggan_topic_map_alternative;
DROP TABLE linggan_topic_map_collection_round;
DROP TABLE linggan_topic_map_structure_receipt;
DROP TABLE linggan_topic_map_unit_resolution;
DROP TABLE linggan_topic_material_pack;
DROP TABLE linggan_topic_research_result;
DROP TABLE linggan_topic_work_research_points_request;
DROP TABLE linggan_topic_assignment_unit;
DROP TABLE linggan_topic_classification_run;
DROP TABLE linggan_topic_map_discussion_unit;
DROP TABLE linggan_topic_map_receipt;
DROP TABLE linggan_topic_research_window;
DROP TABLE linggan_topic_definition;
DROP TABLE linggan_topic_research_run;
DROP TABLE linggan_topic_workspace;

-- 8. Drop remaining 0119 table-local trigger functions
DROP FUNCTION topic_map_collection_slot_bound();
DROP FUNCTION topic_map_search_target_bound();
