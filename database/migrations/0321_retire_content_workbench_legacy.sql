-- Retire legacy content_workbench AI writing, creative monthly budget, frozen exports,
-- uploaded assets, desk positions, and dead persona_facts (20 tables).
-- Active V13 WritingPage & WritingAssetsPage tables (linggan_creation_work/revision/request,
-- publication_link, and 17 asset-library tables) remain intact.
-- No CASCADE. Unexpected consumers must stop the migration before commit.

UPDATE linggan_ai_task
SET lifecycle = 'retired'
WHERE task_key IN ('writing_legacy', 'creation_title')
  AND lifecycle <> 'retired';

DO $$
DECLARE
    retired_task text;
    cmd_ref uuid;
BEGIN
    FOREACH retired_task IN ARRAY ARRAY['writing_legacy', 'creation_title'] LOOP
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
  AND batch.task_key IN ('writing_legacy', 'creation_title')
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
  AND batch.task_key IN ('writing_legacy', 'creation_title')
  AND batch_control.state = 'open'
  AND NOT batch_control.cancel_requested;

DO $$
DECLARE candidate uuid;
BEGIN
    FOR candidate IN
        SELECT control.batch_ref FROM linggan_ai_batch_control AS control
        JOIN linggan_ai_batch AS batch USING (batch_ref)
        WHERE batch.task_key IN ('writing_legacy', 'creation_title')
          AND control.state = 'open'
    LOOP
        WHILE linggan_ai_evaluate_next_round(candidate) IS NOT NULL LOOP
            NULL;
        END LOOP;
    END LOOP;
END $$;

-- 1. Legacy creative AI monthly budget (3 tables + reserve function)
DROP FUNCTION linggan_creation_ai_reserve(uuid, uuid, bigint, timestamptz);
DROP TABLE linggan_creation_ai_budget_reservation;
DROP TABLE linggan_creation_ai_budget_change;
DROP TABLE linggan_creation_ai_budget;

-- 2. Legacy AI writing & qualification (7 tables + trigger & functions)
DROP TRIGGER ai_writing_item_terminal ON linggan_ai_batch_item_control;
DROP FUNCTION linggan_settle_ai_writing_item();
DROP TABLE linggan_creation_ai_experience_material;
DROP TABLE linggan_creation_ai_adoption_request;
DROP TABLE linggan_creation_adoption;
DROP TABLE linggan_creation_ai_suggestion;
DROP TABLE linggan_creation_ai_request;
DROP FUNCTION linggan_guard_ai_writing_request();
DROP TABLE linggan_creation_ai_preview;
DROP TABLE linggan_creation_writing_qualification;

-- 3. Legacy workbench exports & uploaded image assets (4 tables + 2 trigger functions)
DROP TABLE linggan_creation_export_page;
DROP TABLE linggan_creation_export_request;
DROP TABLE linggan_creation_export;
DROP TABLE linggan_creation_asset;
DROP FUNCTION linggan_creation_export_page_guard();
DROP FUNCTION linggan_creation_export_guard();

-- 4. Legacy whiteboard desk positions (2 tables)
DROP TABLE linggan_creation_desk_card_position;
DROP TABLE linggan_creation_desk_position;

-- 5. Dead persona facts (4 tables)
DROP TABLE linggan_creation_persona_fact_request_cancel;
DROP TABLE linggan_creation_persona_fact_request;
DROP TABLE linggan_creation_persona_fact_revision;
DROP TABLE linggan_creation_persona_fact;
