-- Preserve the first registration and any dispatch receipts. A source has one replacement slot.
ALTER TABLE linggan_comment_problem_consolidation_batch
 DROP CONSTRAINT linggan_comment_problem_consolidation_ba_research_batch_ref_key,
 ADD COLUMN registration_no smallint NOT NULL DEFAULT 1,
 ADD CONSTRAINT comment_consolidation_registration_valid
   CHECK (registration_no=1 OR (registration_no=2 AND research_batch_ref IS NOT NULL)),
 ADD CONSTRAINT comment_consolidation_source_registration_key UNIQUE (research_batch_ref,registration_no);

-- An unknown provider dispatch cannot be treated as a safely cancelled call.
CREATE FUNCTION linggan_comment_consolidation_replacement_ready(batch uuid, replacement uuid)
RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT EXISTS (
   SELECT 1 FROM linggan_comment_problem_consolidation_batch prior
   JOIN linggan_ai_batch frozen USING(batch_ref)
   JOIN linggan_ai_task_setting setting USING(task_key)
   WHERE prior.batch_ref=batch AND prior.research_batch_ref IS NOT NULL AND prior.registration_no=1
     AND setting.current_config_ref=replacement AND frozen.task_config_ref<>replacement
     AND NOT EXISTS (
       SELECT 1 FROM linggan_model_invocation invocation
       WHERE invocation.batch_ref=batch AND invocation.dispatch_state<>'not_dispatched'
     )
 )
$$;

-- The producer rechecks under the existing research batch lock before inserting.
-- Normal manual cancellation never authorizes automatic re-registration.
CREATE FUNCTION linggan_comment_consolidation_next_registration(origin uuid) RETURNS smallint
LANGUAGE sql STABLE AS $$
 SELECT CASE
   WHEN count(*)=0 THEN 1::smallint
   WHEN count(*)=1 AND bool_and(
     control.state='cancelled' AND EXISTS (
       SELECT 1 FROM linggan_ai_command cancellation
       WHERE cancellation.operation='batch_cancel'
         AND cancellation.payload->>'batchRef'=prior.batch_ref::text
         AND cancellation.receipt->>'state'='cancelled'
         AND linggan_comment_consolidation_replacement_ready(
           prior.batch_ref,(cancellation.payload->>'replacementTaskConfigRef')::uuid
         )
     )
   ) THEN 2::smallint
 END
 FROM linggan_comment_problem_consolidation_batch prior
 JOIN linggan_ai_batch_control control USING(batch_ref)
 WHERE prior.research_batch_ref=origin
$$;
