-- Retire creator_research and creator_account_research (0 live rows, superseded by unified observation & insights).
-- No CASCADE. Unexpected consumers must stop the migration before commit.
UPDATE linggan_ai_task
SET lifecycle = 'retired'
WHERE task_key IN ('creator_research', 'creator_account_research')
  AND lifecycle <> 'retired';

DO $$
DECLARE
    retired_task text;
    cmd_ref uuid;
BEGIN
    FOREACH retired_task IN ARRAY ARRAY['creator_research', 'creator_account_research'] LOOP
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
  AND batch.task_key IN ('creator_research', 'creator_account_research')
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
  AND batch.task_key IN ('creator_research', 'creator_account_research')
  AND batch_control.state = 'open'
  AND NOT batch_control.cancel_requested;

DO $$
DECLARE candidate uuid;
BEGIN
    FOR candidate IN
        SELECT control.batch_ref FROM linggan_ai_batch_control AS control
        JOIN linggan_ai_batch AS batch USING (batch_ref)
        WHERE batch.task_key IN ('creator_research', 'creator_account_research')
          AND control.state = 'open'
    LOOP
        WHILE linggan_ai_evaluate_next_round(candidate) IS NOT NULL LOOP
            NULL;
        END LOOP;
    END LOOP;
END $$;

-- Drop 0307 revision triggers on the four creator-research tables before dropping the tables.
DROP TRIGGER IF EXISTS lgi_topic_map_mark_v1 ON linggan_creator_research_result;
DROP TRIGGER IF EXISTS lgi_topic_map_mark_v1 ON linggan_creator_research_request;
DROP TRIGGER IF EXISTS lgi_topic_map_mark_v1 ON linggan_creator_account_research_result;
DROP TRIGGER IF EXISTS lgi_topic_map_mark_v1 ON linggan_creator_account_research_request;

DROP TABLE linggan_creator_research_result;
DROP TABLE linggan_creator_research_request;
DROP TABLE linggan_creator_account_research_result;
DROP TABLE linggan_creator_account_research_request;
