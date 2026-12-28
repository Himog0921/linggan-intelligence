-- Retire legacy producers without deleting observations, selections or receipts.
-- The old switches confer no approval on the research dispatcher.
UPDATE linggan_comment_research_automation
 SET enabled=false,auto_submit=false,next_run_at=NULL,revision=revision+1 WHERE enabled;
UPDATE linggan_content_understanding_automation
 SET enabled=false,updated_at=scope_001_now(),revision=revision+1 WHERE enabled;
UPDATE linggan_topic_research_automation
 SET enabled=false,updated_at=scope_001_now(),revision=revision+1 WHERE enabled;
ALTER TABLE linggan_comment_research_automation ADD CONSTRAINT comment_automation_retired CHECK (NOT enabled);
ALTER TABLE linggan_content_understanding_automation ADD CONSTRAINT content_automation_retired CHECK (NOT enabled);
ALTER TABLE linggan_topic_research_automation ADD CONSTRAINT topic_automation_retired CHECK (NOT enabled);

UPDATE linggan_ai_task SET lifecycle='retired' WHERE task_key IN
 ('content_understanding','comment_problem_consolidation','topic_work_research_points','comment_embedding');
-- The method is frozen in the Insights packet. A fresh installation must not
-- require a retired prompt/skill binding. Prior configurations remain readable.
UPDATE linggan_ai_task SET label='原作成题',requires_skill=false WHERE task_key='content_understanding_deep';
UPDATE linggan_ai_task SET label='评论理解' WHERE task_key='comment_understanding';
UPDATE linggan_ai_task SET label='评论独立发现' WHERE task_key='topic_research';

-- Stop the superseded shadow queue at its three actual producers. Retain
-- the old queue, mappings, vectors and observations for historical reads.
DROP TRIGGER linggan_topic_g4_assignment_ready ON linggan_topic_research_result;
DROP TRIGGER linggan_topic_g4_definition_changed ON linggan_topic_definition;
DROP TRIGGER linggan_topic_g4_binding_changed ON linggan_topic_map_binding;
DROP FUNCTION linggan_topic_g4_enqueue_assignment();
DROP FUNCTION linggan_topic_g4_enqueue_definition();
DROP FUNCTION linggan_topic_g4_enqueue_binding();
DROP FUNCTION linggan_topic_g4_enqueue(uuid);

-- Scope belongs to each approved lane. Old bindings receive no new authority.
ALTER TABLE insights_research_dispatch_task
 ADD COLUMN history_refs uuid[] NOT NULL DEFAULT '{}' CHECK(array_position(history_refs,NULL::uuid) IS NULL),
 ADD COLUMN allow_new boolean NOT NULL DEFAULT false;

CREATE OR REPLACE FUNCTION insights_research_guard_dispatch_task() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF NOT EXISTS(
  SELECT FROM insights_research_dispatch_approval a
  WHERE a.approval_ref=NEW.approval_ref
    AND NEW.history_refs <@ a.work_refs
    AND (cardinality(NEW.history_refs)>0 OR NEW.allow_new)
    AND (NOT NEW.allow_new OR a.max_new_works>0)
    AND NOT EXISTS (
     SELECT FROM unnest(NEW.history_refs) h(work_ref)
     WHERE NOT EXISTS (
       SELECT FROM insights_note_semantic_profile p
       WHERE p.domain_ref=a.domain_ref AND p.subject_ref=h.work_ref
         AND p.source_kind='external_material' AND p.visible
         AND p.first_seen_at>=a.starts_at AND p.first_seen_at<a.ends_at
     )
    )
 ) THEN RAISE EXCEPTION 'research_dispatch_lane_scope_required'; END IF;
 IF EXISTS (
  SELECT FROM insights_research_dispatch_approval a
  JOIN insights_research_dispatch_cost prior ON prior.domain_ref=a.domain_ref
  WHERE a.approval_ref=NEW.approval_ref AND prior.approval_ref<>a.approval_ref
    AND (prior.state='running' OR prior.quote_pico_usd IS NULL)
 ) THEN RAISE EXCEPTION 'research_dispatch_prior_cost_unsettled'; END IF;
 IF NOT EXISTS(
  SELECT FROM insights_research_dispatch_approval a
  JOIN linggan_ai_task_setting setting ON setting.task_key=NEW.task_key
  JOIN linggan_ai_task_config cfg ON cfg.task_config_ref=setting.current_config_ref
  JOIN linggan_model_config model ON model.config_ref=cfg.model_config_ref
  JOIN linggan_model_capability cap ON cap.capability_ref=model.capability_ref
  JOIN linggan_ai_model_identity identity ON identity.identity_ref=cap.identity_ref
  JOIN linggan_ai_connection_endpoint route ON route.endpoint_ref=cap.endpoint_ref
    AND route.connection_ref=identity.connection_ref AND route.version_ref=NEW.connection_version_ref
  JOIN linggan_model_price price ON price.price_ref=NEW.price_ref AND price.identity_ref=identity.identity_ref
    AND price.endpoint_ref=route.endpoint_ref
  WHERE a.approval_ref=NEW.approval_ref AND a.stopped_at IS NULL AND clock_timestamp()<a.ends_at
    AND NEW.max_call_pico_usd<=a.max_pico_usd
    AND cfg.task_config_ref=NEW.task_config_ref AND model.config_ref=NEW.model_config_ref
    AND model.max_attempts=1 AND (NEW.lane<>'work_l2' OR model.thinking_level='high')
    AND route.version_ref=(SELECT v.version_ref FROM linggan_model_connection_version v
      WHERE v.connection_ref=identity.connection_ref ORDER BY revision DESC LIMIT 1)
    AND price.price_ref=(SELECT p.price_ref FROM linggan_model_price p
      WHERE p.identity_ref=identity.identity_ref AND p.endpoint_ref=route.endpoint_ref ORDER BY revision_sequence DESC LIMIT 1)
    AND price.input_micro_usd_per_million IS NOT NULL AND price.output_micro_usd_per_million IS NOT NULL
    AND price.cached_read_micro_usd_per_million IS NOT NULL AND price.cached_write_micro_usd_per_million IS NOT NULL
 ) THEN RAISE EXCEPTION 'research_dispatch_config_or_price_unqualified'; END IF;
 RETURN NEW;
END $$;

CREATE OR REPLACE VIEW insights_research_dispatch_active_scope AS
 SELECT a.approval_ref,a.domain_ref,p.subject_ref AS work_ref,a.policy_revision,
        t.lane,t.method,t.task_key,t.task_config_ref,t.model_config_ref,t.connection_version_ref,
        t.price_ref,t.max_call_pico_usd,a.max_pico_usd,model.capability_ref,cfg.skill_version_ref,cfg.prompt_version_ref
 FROM insights_research_dispatch_approval a
 JOIN insights_research_dispatch_task t USING(approval_ref)
 JOIN insights_research_active_scope s USING(domain_ref,policy_revision)
 JOIN linggan_ops_member admin ON admin.member_ref=a.approved_by AND admin.state='active' AND admin.role='admin'
 JOIN insights_external_scope xs ON xs.domain_ref=a.domain_ref
 JOIN insights_note_semantic_profile p ON p.domain_ref=a.domain_ref AND p.subject_ref=xs.content_public_ref
   AND p.source_kind='external_material' AND p.visible AND p.first_seen_at>=a.starts_at AND p.first_seen_at<a.ends_at
 LEFT JOIN insights_research_dispatch_enrollment enrolled ON enrolled.approval_ref=a.approval_ref
   AND enrolled.work_ref=p.subject_ref
 JOIN insights_semantic_evaluation e ON e.evaluation_ref=p.evaluation_ref AND e.facts->>'identity_state'='external'
 JOIN linggan_ai_task_setting setting ON setting.task_key=t.task_key AND setting.current_config_ref=t.task_config_ref
 JOIN linggan_ai_task_config cfg ON cfg.task_config_ref=t.task_config_ref AND cfg.model_config_ref=t.model_config_ref
 JOIN linggan_model_config model ON model.config_ref=t.model_config_ref AND model.max_attempts=1
 WHERE a.stopped_at IS NULL AND a.approved_at<=clock_timestamp()
   AND clock_timestamp()>=a.starts_at AND clock_timestamp()<a.ends_at
   AND s.purpose='operating' AND xs.role='primary'
   AND (p.subject_ref=ANY(t.history_refs) OR (
     t.allow_new AND NOT (p.subject_ref=ANY(a.work_refs)) AND p.first_seen_at>=a.approved_at
     AND (enrolled.work_ref IS NOT NULL OR a.max_new_works>(
       SELECT count(*) FROM insights_research_dispatch_enrollment n WHERE n.approval_ref=a.approval_ref))
   ));
