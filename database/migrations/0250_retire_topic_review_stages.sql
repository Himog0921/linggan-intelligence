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
