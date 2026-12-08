-- Applied to an automatic stage-zero item. A retired configuration is recoverable
-- only before dispatch. A dispatch is recoverable only after its catalog race settles.
SELECT i.item_ref,
 CASE WHEN c.failure_code='task_retired' THEN 'task_retired' ELSE 'topic_catalog_changed' END AS reason
FROM linggan_ai_batch_item i
JOIN linggan_ai_batch b USING(batch_ref)
JOIN linggan_ai_batch_item_control c USING(item_ref)
LEFT JOIN linggan_topic_research_stage_result receipt USING(item_ref)
WHERE b.kind='automatic' AND b.task_key='topic_research' AND (
 (c.state='skipped' AND c.failure_code='task_retired' AND c.attempt_count=0
  AND c.invocation_ref IS NULL AND receipt.item_ref IS NULL
  AND NOT EXISTS(SELECT FROM linggan_ai_execution_attempt a WHERE a.item_ref=i.item_ref)
  AND NOT EXISTS(SELECT FROM linggan_topic_research_dispatch d WHERE d.item_ref=i.item_ref)
  AND NOT EXISTS(SELECT FROM linggan_ai_returned_response saved WHERE saved.item_ref=i.item_ref)
  AND EXISTS(SELECT FROM linggan_ai_task_setting s
      JOIN linggan_ai_task_config current ON current.task_config_ref=s.current_config_ref
      JOIN linggan_ai_selectable_prompt_version p ON p.version_ref=current.prompt_version_ref AND p.task_key=s.task_key
      JOIN linggan_ai_task_config frozen ON frozen.task_config_ref=b.task_config_ref
      WHERE s.task_key=b.task_key AND frozen.task_key=b.task_key AND frozen.task_config_ref<>s.current_config_ref
        AND NOT EXISTS(SELECT FROM linggan_ai_selectable_prompt_version old WHERE old.version_ref=frozen.prompt_version_ref)
        AND NOT EXISTS(SELECT FROM linggan_topic_research_v2_config old WHERE old.task_config_ref=frozen.task_config_ref)))
 OR
 (c.state='skipped' AND c.failure_code='topic_catalog_changed' AND c.attempt_count=0
  AND i.input_ref->>'kind'='topic_assignment_unit'
  AND c.invocation_ref IS NULL AND receipt.item_ref IS NULL
  AND NOT EXISTS(SELECT FROM linggan_ai_execution_attempt a WHERE a.item_ref=i.item_ref))
 OR
 (c.state='failed' AND c.invocation_ref=receipt.invocation_ref AND receipt.failure_code='topic_catalog_changed'
  AND EXISTS(SELECT FROM linggan_model_invocation inv WHERE inv.invocation_ref=c.invocation_ref
      AND inv.state='failed' AND inv.failure_code=c.failure_code AND
      ((c.failure_code='topic_catalog_changed' AND inv.dispatch_state='started')
       OR (c.failure_code='ai_dispatch_unknown' AND EXISTS(
         SELECT FROM linggan_ai_returned_response saved WHERE saved.item_ref=i.item_ref
          AND saved.invocation_ref=c.invocation_ref AND saved.local_state='failed'
          AND saved.local_failure_code=receipt.failure_code AND saved.reconciled_at IS NOT NULL)))))
)
