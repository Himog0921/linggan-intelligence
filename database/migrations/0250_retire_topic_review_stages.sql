-- Preserve settled history and its frozen configurations. An outstanding old
-- dispatch must settle on the installed version before its worker is retired.
DO $migration$
BEGIN
 IF EXISTS (
  SELECT 1 FROM linggan_topic_research_window w
  JOIN linggan_topic_research_stage s USING(window_ref)
  JOIN linggan_ai_research_item_outcome c USING(item_ref)
  WHERE (w.input_refs->>'executionMode' IS DISTINCT FROM 'single_pass' OR s.stage_number<>0)
  AND (c.state IN ('pending','running') OR c.failure_code='ai_dispatch_unknown')
 ) THEN
  RAISE EXCEPTION 'Unsettled four-stage topic research windows require reconciliation before retirement';
 END IF;
 UPDATE linggan_ai_task SET lifecycle='retired' WHERE task_key IN
 ('topic_research_extract_review','topic_research_resolve','topic_research_resolve_review');
END
$migration$;

-- The immutable seed from 0207 identifies the first compatible version even
-- when an installation had its own earlier prompt revisions.
CREATE VIEW linggan_ai_selectable_prompt_version AS
 SELECT p.* FROM linggan_ai_prompt_version p WHERE p.task_key<>'topic_research'
 OR p.version_no >= (
  SELECT min(seed.version_no) FROM linggan_ai_prompt_version seed
  JOIN linggan_ai_task_config cfg ON cfg.prompt_version_ref=seed.version_ref
  WHERE seed.task_key='topic_research' AND cfg.origin='seed'
  AND seed.instruction_text LIKE '按 packet.contract=topic-map.single-pass.v1 与 outputSchema 输出%'
 );

-- An old method may have been reactivated after 0207. Preserve the selected
-- model, skill and quota when moving that pointer back to the compatible seed.
DO $cutover$
DECLARE config linggan_ai_task_config%ROWTYPE; seed uuid; replacement uuid := gen_random_uuid();
BEGIN
 SELECT c.* INTO STRICT config FROM linggan_ai_task_setting s JOIN linggan_ai_task_config c
 ON c.task_config_ref=s.current_config_ref WHERE s.task_key='topic_research' FOR UPDATE OF s;
 SELECT version_ref INTO STRICT seed FROM linggan_ai_selectable_prompt_version
 WHERE task_key='topic_research' ORDER BY version_no LIMIT 1;
 IF NOT EXISTS (SELECT FROM linggan_ai_selectable_prompt_version WHERE version_ref=config.prompt_version_ref) THEN
  INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,skill_version_ref,
   execution_contract,material_columns,budget_mode,daily_token_limit,allowed_tools,origin,prompt_version_ref)
  VALUES(replacement,config.task_key,config.model_config_ref,config.skill_version_ref,config.execution_contract,
   config.material_columns,config.budget_mode,config.daily_token_limit,config.allowed_tools,'seed',seed);
  UPDATE linggan_ai_task_setting SET current_config_ref=replacement,revision=revision+1,updated_at=scope_001_now()
  WHERE task_key=config.task_key;
 END IF;
END
$cutover$;
