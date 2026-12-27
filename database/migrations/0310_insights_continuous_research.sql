-- Explicit activation by a database operator acting on documented administrator approval.
-- This migration creates no authorizations and does not relax the historical policy constraint.
CREATE TABLE insights_research_dispatch_approval (
 approval_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
 domain_ref uuid NOT NULL REFERENCES observation_domain,
 policy_revision integer NOT NULL,
 work_refs uuid[] NOT NULL DEFAULT '{}' CHECK(array_position(work_refs,NULL::uuid) IS NULL),
 max_new_works integer NOT NULL DEFAULT 0 CHECK(max_new_works>=0),
 CHECK(cardinality(work_refs)>0 OR max_new_works>0),
 approved_by uuid NOT NULL REFERENCES linggan_ops_member,
 approved_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 starts_at timestamptz NOT NULL CHECK(isfinite(starts_at)),
 ends_at timestamptz NOT NULL CHECK(isfinite(ends_at) AND ends_at>starts_at AND ends_at>approved_at),
 max_pico_usd numeric(40,0) NOT NULL CHECK(max_pico_usd>0),
 reason text NOT NULL CHECK(btrim(reason)<>''),
 stopped_at timestamptz,
 stopped_by uuid REFERENCES linggan_ops_member,
 stop_reason text,
 FOREIGN KEY(domain_ref,policy_revision) REFERENCES insights_research_policy_revision(domain_ref,revision),
 CHECK((stopped_at IS NULL AND stopped_by IS NULL AND stop_reason IS NULL) OR
       (stopped_at IS NOT NULL AND stopped_at>=approved_at AND stopped_by IS NOT NULL
        AND stop_reason IS NOT NULL AND btrim(stop_reason)<>''))
);
CREATE UNIQUE INDEX research_dispatch_one_window_per_domain
 ON insights_research_dispatch_approval(domain_ref) WHERE stopped_at IS NULL;

CREATE FUNCTION insights_research_guard_dispatch_approval() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE actor uuid;
BEGIN
 IF TG_OP='DELETE' THEN RAISE EXCEPTION 'research_dispatch_approval_immutable'; END IF;
 IF TG_OP='INSERT' THEN
  NEW.approved_at:=clock_timestamp();
  actor:=NEW.approved_by;
  IF NEW.stopped_at IS NOT NULL OR NOT EXISTS(
    SELECT FROM insights_research_active_scope s
    WHERE (s.domain_ref,s.policy_revision)=(NEW.domain_ref,NEW.policy_revision) AND s.purpose='operating'
  ) OR EXISTS(
    SELECT FROM unnest(NEW.work_refs) w(ref) WHERE NOT EXISTS(
     SELECT FROM insights_external_scope xs WHERE xs.content_public_ref=w.ref
      AND xs.domain_ref=NEW.domain_ref AND xs.role='primary')
  ) THEN RAISE EXCEPTION 'research_dispatch_invalid_scope'; END IF;
 ELSE
  actor:=NEW.stopped_by;
  IF OLD.stopped_at IS NOT NULL OR NEW.stopped_at IS NULL OR
     (to_jsonb(NEW)-ARRAY['stopped_at','stopped_by','stop_reason']) IS DISTINCT FROM
     (to_jsonb(OLD)-ARRAY['stopped_at','stopped_by','stop_reason'])
  THEN RAISE EXCEPTION 'research_dispatch_approval_immutable'; END IF;
 END IF;
 IF NOT EXISTS(SELECT FROM linggan_ops_member m WHERE m.member_ref=actor AND m.state='active' AND m.role='admin')
 THEN RAISE EXCEPTION 'research_dispatch_admin_required'; END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER research_dispatch_approval_guard BEFORE INSERT OR UPDATE OR DELETE ON insights_research_dispatch_approval
 FOR EACH ROW EXECUTE FUNCTION insights_research_guard_dispatch_approval();

CREATE TABLE insights_research_dispatch_task (
 approval_ref uuid NOT NULL REFERENCES insights_research_dispatch_approval,
 lane text NOT NULL,
 method text NOT NULL CHECK(btrim(method)<>''),
 task_key text NOT NULL,
 task_config_ref uuid NOT NULL,
 model_config_ref uuid NOT NULL REFERENCES linggan_model_config,
 connection_version_ref uuid NOT NULL REFERENCES linggan_model_connection_version,
 price_ref uuid NOT NULL REFERENCES linggan_model_price,
 max_call_pico_usd numeric(40,0) NOT NULL CHECK(max_call_pico_usd>0),
 PRIMARY KEY(approval_ref,lane),
 FOREIGN KEY(task_config_ref,task_key) REFERENCES linggan_ai_task_config(task_config_ref,task_key),
 CHECK((lane,task_key) IN (('work_l2','content_understanding_deep'),
                          ('comment_unit','comment_understanding'),
                          ('comment_discovery','topic_research')))
);
CREATE FUNCTION insights_research_guard_dispatch_task() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF NEW.lane='comment_unit' AND EXISTS(
  SELECT FROM insights_research_dispatch_approval a
  JOIN linggan_comment_research_automation legacy USING(domain_ref)
  WHERE a.approval_ref=NEW.approval_ref AND legacy.enabled AND legacy.auto_submit
 ) THEN RAISE EXCEPTION 'research_dispatch_legacy_comment_auto_enabled'; END IF;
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
CREATE TRIGGER research_dispatch_task_approval_guard BEFORE INSERT ON insights_research_dispatch_task
 FOR EACH ROW EXECUTE FUNCTION insights_research_guard_dispatch_task();
CREATE TRIGGER research_dispatch_task_immutable BEFORE UPDATE OR DELETE ON insights_research_dispatch_task
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

-- Enrollment freezes the admitted new objects even if a profile is later withdrawn.
CREATE TABLE insights_research_dispatch_enrollment (
 approval_ref uuid NOT NULL REFERENCES insights_research_dispatch_approval,
 work_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
 enrolled_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 PRIMARY KEY(approval_ref,work_ref)
);
CREATE TRIGGER research_dispatch_enrollment_immutable BEFORE UPDATE OR DELETE ON insights_research_dispatch_enrollment
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

CREATE VIEW insights_research_dispatch_active_scope AS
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
   AND (p.subject_ref=ANY(a.work_refs) OR enrolled.work_ref IS NOT NULL OR (
     p.first_seen_at>=a.approved_at AND a.max_new_works>(
       SELECT count(*) FROM insights_research_dispatch_enrollment n WHERE n.approval_ref=a.approval_ref)))
   AND s.purpose='operating' AND xs.role='primary'
   AND NOT (t.lane='comment_unit' AND EXISTS(
     SELECT FROM linggan_comment_research_automation legacy
     WHERE legacy.domain_ref=a.domain_ref AND legacy.enabled AND legacy.auto_submit
   ));

CREATE TABLE insights_research_dispatch_job (
 job_ref uuid PRIMARY KEY,
 approval_ref uuid NOT NULL,
 lane text NOT NULL,
 domain_ref uuid NOT NULL,
 work_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
 policy_revision integer NOT NULL,
 method text NOT NULL,
 input_fingerprint text NOT NULL CHECK(btrim(input_fingerprint)<>''),
 request_digest text NOT NULL CHECK(request_digest ~ '^[0-9a-f]{64}$'),
 system_prompt text NOT NULL,
 user_prompt text NOT NULL,
 response_schema jsonb NOT NULL CHECK(jsonb_typeof(response_schema)='object'),
 evidence jsonb NOT NULL CHECK(jsonb_typeof(evidence)='object'),
 batch_ref uuid NOT NULL UNIQUE REFERENCES linggan_ai_batch,
 item_ref uuid NOT NULL UNIQUE REFERENCES linggan_ai_batch_item,
 queued_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 UNIQUE(job_ref,item_ref),
 FOREIGN KEY(approval_ref,lane) REFERENCES insights_research_dispatch_task,
 FOREIGN KEY(domain_ref,policy_revision) REFERENCES insights_research_policy_revision(domain_ref,revision)
);
CREATE INDEX research_dispatch_job_by_window ON insights_research_dispatch_job(approval_ref);
CREATE TRIGGER research_dispatch_job_immutable BEFORE UPDATE OR DELETE ON insights_research_dispatch_job
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

CREATE TABLE insights_research_dispatch_reservation (
 invocation_ref uuid PRIMARY KEY REFERENCES linggan_model_invocation,
 job_ref uuid NOT NULL UNIQUE REFERENCES insights_research_dispatch_job,
 egress_event_refs uuid[] NOT NULL CHECK(cardinality(egress_event_refs)>0),
 reserved_pico_usd numeric(40,0) NOT NULL CHECK(reserved_pico_usd>=0),
 UNIQUE(job_ref,invocation_ref)
);
CREATE TRIGGER research_dispatch_reservation_immutable BEFORE UPDATE OR DELETE ON insights_research_dispatch_reservation
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

CREATE TABLE insights_research_dispatch_receipt (
 job_ref uuid PRIMARY KEY,
 invocation_ref uuid NOT NULL UNIQUE,
 state text NOT NULL CHECK(state IN('returned','failed','dispatch_unknown','withheld')),
 reason text,
 output jsonb,
 recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 FOREIGN KEY(job_ref,invocation_ref) REFERENCES insights_research_dispatch_reservation(job_ref,invocation_ref),
 CHECK((state='returned')=(output IS NOT NULL))
);
CREATE TRIGGER research_dispatch_receipt_immutable BEFORE UPDATE OR DELETE ON insights_research_dispatch_receipt
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

INSERT INTO linggan_ai_failure_code VALUES
 ('research_dispatch_scope_closed',false,false,'研究试点授权窗口已关闭，未派发','executor_v1'),
 ('insights_research_withheld',true,false,'研究授权已变化，回执隔离','executor_v1'),
 ('insights_research_truncated',true,true,'模型回包截断，保留原始调用回执','executor_v1');

-- Quote only from the frozen price and effective measurements. The original
-- quote remains immutable; late measured usage can produce a reconciled quote.
CREATE VIEW insights_research_dispatch_cost AS
 SELECT j.approval_ref,j.domain_ref,j.job_ref,r.invocation_ref,r.reserved_pico_usd,i.state,
   COALESCE(i.cost_pico_usd,CASE
     WHEN u.quota_reconciled AND u.cached_input_tokens IS NOT NULL AND u.cached_write_tokens IS NOT NULL THEN
       (u.input_tokens::numeric-u.cached_input_tokens-u.cached_write_tokens)*p.input_micro_usd_per_million
       +u.output_tokens::numeric*p.output_micro_usd_per_million
       +u.cached_input_tokens::numeric*p.cached_read_micro_usd_per_million
       +u.cached_write_tokens::numeric*p.cached_write_micro_usd_per_million
   END) AS quote_pico_usd
 FROM insights_research_dispatch_reservation r
 JOIN insights_research_dispatch_job j USING(job_ref)
 JOIN linggan_model_invocation i USING(invocation_ref)
 JOIN linggan_ai_budget_usage u USING(invocation_ref)
 JOIN linggan_model_price p ON p.price_ref=i.price_ref;

ALTER TABLE insights_comment_b_unit
 DROP CONSTRAINT insights_comment_b_unit_origin_check,
 ADD CONSTRAINT insights_comment_b_unit_origin_check
  CHECK(origin IN ('legacy','synthetic','pending','codex_session','production'));

ALTER TABLE insights_comment_b_unit_target
 ADD COLUMN parent_source_ref uuid REFERENCES linggan_material_comment(material_ref);

-- A new observation of the same text, speaker, and relation is a recapture.
-- Keep the original model receipt and source citation for unchanged material.
CREATE FUNCTION insights_comment_b_same_source(first_ref uuid, second_ref uuid)
RETURNS boolean LANGUAGE sql STABLE STRICT AS $$
 SELECT first_ref=second_ref OR EXISTS(
   SELECT FROM linggan_material_comment first
   JOIN linggan_material_comment second ON second.material_ref=second_ref
   WHERE first.material_ref=first_ref
     AND first.content_public_ref=second.content_public_ref
     AND first.comment_external_id=second.comment_external_id
     AND first.body_state='KNOWN' AND second.body_state='KNOWN'
     AND first.body_text=second.body_text
     AND nullif(btrim(first.author_external_id),'') IS NOT DISTINCT FROM nullif(btrim(second.author_external_id),'')
     AND first.root_comment_external_id=second.root_comment_external_id
     AND first.is_reply=second.is_reply
     AND first.parent_comment_external_id IS NOT DISTINCT FROM second.parent_comment_external_id
     AND first.parent_identity_source_field IS NOT DISTINCT FROM second.parent_identity_source_field
 );
$$;

-- Work reader-task synthesis consumes a current automatic P11 demand.
CREATE VIEW insights_research_work_task_scope AS
SELECT n.need_ref,n.domain_ref,n.profile_ref,n.work_ref,n.policy_revision,n.last_change
FROM insights_research_need n
JOIN insights_research_active_scope a USING(domain_ref,policy_revision)
JOIN insights_note_semantic_profile p USING(profile_ref)
JOIN insights_semantic_evaluation e USING(evaluation_ref)
JOIN insights_external_scope s ON s.domain_ref=n.domain_ref AND s.content_public_ref=n.work_ref
WHERE a.purpose='operating' AND s.role='primary'
  AND n.lane='A' AND n.question_key='conclusion' AND n.last_change IS NOT NULL
  AND n.state NOT IN ('superseded','cancelled','blocked')
  AND p.domain_ref=n.domain_ref AND p.subject_ref=n.work_ref
  AND p.source_kind='external_material' AND p.visible
  AND e.facts->'channel_a_auto'='true'::jsonb
  AND EXISTS (SELECT FROM insights_research_demand d
    WHERE d.need_ref=n.need_ref AND d.source_kind='auto' AND d.state='active'
      AND d.source_ref=n.profile_ref AND d.component_key='conclusion');

CREATE TABLE insights_research_work_task_job (
    job_ref uuid PRIMARY KEY REFERENCES insights_research_dispatch_job,
    need_ref uuid NOT NULL REFERENCES insights_research_need,
    fingerprint text NOT NULL CHECK(fingerprint<>''),
    source_basis jsonb NOT NULL CHECK(jsonb_typeof(source_basis)='array'),
    research_context jsonb NOT NULL CHECK(jsonb_typeof(research_context)='array'),
    available_topics jsonb NOT NULL CHECK(jsonb_typeof(available_topics)='array'),
    UNIQUE(need_ref,fingerprint)
);
CREATE TABLE insights_research_work_task_check (
    need_ref uuid PRIMARY KEY REFERENCES insights_research_need,
    change_ref uuid NOT NULL REFERENCES insights_research_change,
    job_ref uuid REFERENCES insights_research_work_task_job,
    state text NOT NULL CHECK(state IN ('waiting','published','partial','no_new','held','failed','withheld')),
    reason text NOT NULL,
    next_check_at timestamptz,
    checked_at timestamptz NOT NULL DEFAULT scope_001_now()
);
