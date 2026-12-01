-- Only one in-flight assignment may change a domain's topic catalog.
AND NOT EXISTS (
 SELECT 1 FROM linggan_topic_research_stage current_stage
 JOIN linggan_topic_research_window current_window USING(window_ref)
 JOIN linggan_topic_research_run current_run USING(run_ref)
 JOIN linggan_topic_research_run other_run ON other_run.domain_ref=current_run.domain_ref
 JOIN linggan_topic_research_window other_window ON other_window.run_ref=other_run.run_ref
 JOIN linggan_topic_research_stage other_stage ON other_stage.window_ref=other_window.window_ref
 JOIN linggan_ai_batch_item_control other_control ON other_control.item_ref=other_stage.item_ref
 WHERE current_stage.item_ref=item.item_ref AND other_window.window_ref<>current_window.window_ref
   AND other_stage.stage_number=0 AND other_control.state='running'
)
