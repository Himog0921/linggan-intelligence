-- Explicit opt-in to consuming existing results only. 0301 still forbids dispatch.
ALTER TABLE insights_research_request
 DROP CONSTRAINT insights_research_request_status_check,
 ADD CHECK (status IN ('pending','cancelled','blocked','fulfilled')),
 ADD COLUMN historical boolean NOT NULL DEFAULT true;
ALTER TABLE insights_research_request ALTER COLUMN historical SET DEFAULT false;

CREATE TABLE insights_research_enabled_scope (
 domain_ref uuid PRIMARY KEY REFERENCES observation_domain,
 policy_revision integer NOT NULL,
 enabled boolean NOT NULL DEFAULT false,
 enabled_at timestamptz NOT NULL DEFAULT scope_001_now(),
 FOREIGN KEY(domain_ref,policy_revision) REFERENCES insights_research_policy_revision(domain_ref,revision)
);
CREATE VIEW insights_research_active_scope AS
 SELECT s.domain_ref,s.policy_revision,p.purpose,s.enabled_at
 FROM insights_research_enabled_scope s JOIN observation_domain d USING(domain_ref)
 JOIN insights_research_policy_revision p ON p.domain_ref=s.domain_ref AND p.revision=s.policy_revision
 WHERE s.enabled AND d.status='active' AND p.read_enabled AND p.purpose<>'disabled'
 AND NOT EXISTS(SELECT FROM insights_research_policy_revision n WHERE n.domain_ref=p.domain_ref AND n.revision>p.revision);

CREATE TABLE insights_research_change (
 change_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
 source_kind text NOT NULL, source_key text NOT NULL, event_version text NOT NULL,
 domain_ref uuid NOT NULL REFERENCES observation_domain,
 work_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
 profile_ref uuid REFERENCES insights_note_semantic_profile, target_key text NOT NULL DEFAULT '',
 received_at timestamptz NOT NULL DEFAULT scope_001_now(), occurred_at timestamptz,
 state text NOT NULL DEFAULT 'received' CHECK(state IN ('received','applied','retry','blocked')),
 reason text, attempts integer NOT NULL DEFAULT 0 CHECK(attempts>=0), next_check_at timestamptz,
 UNIQUE(source_kind,source_key,event_version,domain_ref,work_ref,target_key)
);
CREATE INDEX insights_research_changes_due ON insights_research_change(domain_ref,received_at,change_ref)
 WHERE state IN ('received','retry');
CREATE TABLE insights_research_checkpoint (
 source_kind text NOT NULL, scope_key text NOT NULL, position text, last_success timestamptz,
 gap text, PRIMARY KEY(source_kind,scope_key)
);
CREATE TABLE insights_research_need (
 need_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
 domain_ref uuid NOT NULL REFERENCES observation_domain,
 profile_ref uuid NOT NULL REFERENCES insights_note_semantic_profile,
 work_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
 lane text NOT NULL CHECK(lane IN ('A','B')),target_key text NOT NULL,
 question_key text NOT NULL,input_basis text NOT NULL,context_basis text NOT NULL DEFAULT '',
 policy_revision integer NOT NULL,compatibility text NOT NULL DEFAULT 'r2.1',
 state text NOT NULL DEFAULT 'pending' CHECK(state IN
 ('pending','reused','joined','queued','waiting','blocked','handed_off','running','available','partial','failed','superseded','cancelled')),
 reason text, supersedes uuid REFERENCES insights_research_need,
 last_change uuid REFERENCES insights_research_change,
 updated_at timestamptz NOT NULL DEFAULT scope_001_now(),
 detail jsonb NOT NULL DEFAULT '{}' CHECK(jsonb_typeof(detail)='object'),
 FOREIGN KEY(domain_ref,policy_revision) REFERENCES insights_research_policy_revision(domain_ref,revision),
 UNIQUE(domain_ref,profile_ref,work_ref,lane,target_key,question_key,input_basis,context_basis,policy_revision,compatibility)
);
CREATE INDEX insights_research_need_lookup ON insights_research_need(profile_ref,lane,target_key,question_key);
CREATE TABLE insights_research_demand (
 demand_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(), need_ref uuid NOT NULL REFERENCES insights_research_need,
 source_kind text NOT NULL, source_ref uuid NOT NULL,request_ref uuid REFERENCES insights_research_request,
 component_key text NOT NULL, required boolean NOT NULL DEFAULT true,
 contract_version text NOT NULL DEFAULT 'r2.1', state text NOT NULL DEFAULT 'active',
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),ended_at timestamptz,
 CHECK(source_kind<>'member' OR (request_ref IS NOT NULL AND source_ref=request_ref)),
 UNIQUE(source_kind,source_ref,need_ref,component_key)
);
CREATE INDEX insights_research_member_components ON insights_research_demand(request_ref,state);
CREATE INDEX insights_research_need_sources ON insights_research_demand(need_ref,state);
CREATE TABLE insights_research_binding (
 binding_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),need_ref uuid NOT NULL REFERENCES insights_research_need,
 producer_kind text NOT NULL, command_ref uuid,supplier_request_ref uuid,
 batch_ref uuid REFERENCES linggan_ai_batch,item_ref uuid REFERENCES linggan_ai_batch_item,
 method text NOT NULL,input_fingerprint text NOT NULL,disposition text NOT NULL,reason text,
 accepted_result_ref uuid,created_at timestamptz NOT NULL DEFAULT scope_001_now(),
 UNIQUE(need_ref,producer_kind,input_fingerprint)
);
CREATE INDEX insights_research_supplier ON insights_research_binding(supplier_request_ref);
CREATE TABLE insights_research_provenance (
 revision_ref uuid NOT NULL REFERENCES insights_research_revision,
 fragment_key text NOT NULL,binding_ref uuid NOT NULL REFERENCES insights_research_binding,
 result_ref uuid NOT NULL,invocation_ref uuid REFERENCES linggan_model_invocation,
 relation text NOT NULL,verified_at timestamptz NOT NULL DEFAULT scope_001_now(),
 PRIMARY KEY(revision_ref,fragment_key,binding_ref,result_ref)
);
CREATE INDEX insights_research_cost_trace ON insights_research_provenance(invocation_ref);
CREATE TRIGGER insights_research_provenance_history BEFORE UPDATE OR DELETE ON insights_research_provenance
 FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

-- A successful source transaction leaves a lightweight key. The existing dirty
-- queue remains single-consumer. Never pull remote data or run AI in a trigger.
CREATE FUNCTION insights_research_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE kind text := TG_ARGV[0]; work uuid; profile uuid; source text; target text:='';
BEGIN
 IF NOT EXISTS(SELECT FROM insights_research_enabled_scope WHERE enabled) THEN RETURN NULL; END IF;
 IF kind='profile' THEN
  IF NEW.source_kind<>'external_material' OR
    (TG_OP='UPDATE' AND (NEW.evaluation_ref,NEW.visible) IS NOT DISTINCT FROM (OLD.evaluation_ref,OLD.visible)) THEN RETURN NULL; END IF;
  profile:=NEW.profile_ref; source:=profile::text;
 ELSIF kind='request' THEN
  IF TG_OP='UPDATE' AND NEW.status=OLD.status THEN RETURN NULL; END IF;
  profile:=NEW.profile_ref;source:=NEW.request_ref::text;
 ELSIF kind='media' THEN
  SELECT o.content_public_ref INTO work FROM linggan_media_download_attempt a
  JOIN linggan_material_media_origin o ON o.observation_ref=a.media_observation_ref
  WHERE a.download_attempt_ref=NEW.download_attempt_ref;
  source:=NEW.materialization_ref::text;
 ELSIF kind='deep' THEN
  SELECT work_ref INTO work FROM linggan_content_understanding_request WHERE request_ref=NEW.core_ref;
  IF TG_TABLE_NAME='linggan_content_understanding_deep_request' THEN source:=NEW.request_ref::text;
  ELSE source:=NEW.analysis_ref::text; END IF;
 ELSIF kind='core' THEN
  IF TG_TABLE_NAME='linggan_content_understanding_core_revision' THEN
   SELECT work_ref INTO work FROM linggan_content_understanding_request WHERE request_ref=NEW.base_request_ref;
   source:=NEW.revision_ref::text;
  ELSE work:=NEW.work_ref; source:=NEW.request_ref::text; END IF;
 ELSIF kind='comment_result' THEN
  SELECT r.work_ref,coalesce(c.comment_external_id,'') INTO work,target FROM linggan_comment_research_request r JOIN linggan_material_comment c ON c.material_ref=r.source_ref WHERE r.request_ref=NEW.request_ref;
  source:=NEW.request_ref::text;
 ELSIF kind='policy' THEN
  INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
   SELECT DISTINCT kind,NEW.domain_ref::text,NEW.revision::text,domain_ref,work_ref,profile_ref
   FROM insights_research_need WHERE domain_ref=NEW.domain_ref AND state NOT IN ('superseded','cancelled')
   ON CONFLICT DO NOTHING;
  RETURN NULL;
 ELSE
  work:=coalesce(NEW.content_public_ref,OLD.content_public_ref);
  IF kind IN ('comment','restriction') THEN target:=coalesce(NEW.comment_external_id,OLD.comment_external_id,''); END IF;
  source:=work::text;
 END IF;
 IF kind IN ('comment','restriction') THEN
  INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,target_key)
  SELECT DISTINCT kind,source,txid_current()::text,s.domain_ref,work,target
  FROM insights_research_active_scope s JOIN linggan_material_domain_usage u USING(domain_ref)
  WHERE u.content_public_ref=work AND u.use_kind='domain_research'
   AND NOT EXISTS(SELECT FROM insights_note_semantic_profile p WHERE p.subject_ref=work
     AND p.domain_ref=s.domain_ref AND p.source_kind='external_material')
  ON CONFLICT DO NOTHING;
 END IF;
 INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref,target_key)
 SELECT kind,source,txid_current()::text,p.domain_ref,p.subject_ref,p.profile_ref,target
 FROM insights_note_semantic_profile p JOIN insights_research_active_scope s USING(domain_ref)
 WHERE p.source_kind='external_material' AND
 ((profile IS NOT NULL AND p.profile_ref=profile) OR (work IS NOT NULL AND p.subject_ref=work))
 ON CONFLICT DO NOTHING;
 RETURN NULL;
END $$;
CREATE TRIGGER research_profile AFTER INSERT OR UPDATE OF evaluation_ref,visible ON insights_note_semantic_profile
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('profile');
CREATE TRIGGER research_request AFTER INSERT OR UPDATE OF status ON insights_research_request
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('request');
CREATE TRIGGER research_policy AFTER INSERT ON insights_research_policy_revision
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('policy');
CREATE TRIGGER research_media AFTER INSERT ON linggan_media_materialization
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('media');
CREATE TRIGGER research_core_queue AFTER INSERT ON linggan_content_understanding_request
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('core');
CREATE TRIGGER research_deep_queue AFTER INSERT ON linggan_content_understanding_deep_request
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('deep');
CREATE TRIGGER research_core AFTER INSERT ON linggan_content_understanding_result
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('core');
CREATE TRIGGER research_review AFTER INSERT ON linggan_content_understanding_core_revision
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('core');
CREATE TRIGGER research_recover AFTER INSERT ON linggan_content_understanding_offline_recovery
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('core');
CREATE TRIGGER research_deep AFTER INSERT ON linggan_content_understanding_deep
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('deep');
CREATE TRIGGER research_comment_queue AFTER INSERT ON linggan_comment_research_request
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('comment_result');
CREATE TRIGGER research_comment_result AFTER INSERT ON linggan_comment_research_result
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('comment_result');
CREATE TRIGGER research_comments AFTER INSERT OR UPDATE OR DELETE ON linggan_material_comment
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('comment');
CREATE TRIGGER research_restriction AFTER INSERT OR UPDATE OR DELETE ON linggan_material_comment_restriction
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('restriction');
CREATE TRIGGER research_details AFTER INSERT OR UPDATE OR DELETE ON linggan_material_content_detail
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('material');
CREATE TRIGGER research_usage AFTER INSERT OR UPDATE OR DELETE ON linggan_material_domain_usage
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('usage');
CREATE TRIGGER research_retirement AFTER INSERT OR UPDATE OR DELETE ON collection_material_retirement
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('retirement');
CREATE TRIGGER research_comment_plan AFTER INSERT OR UPDATE OF status ON insights_comment_plan
 FOR EACH ROW EXECUTE FUNCTION insights_research_changed('plan');

-- Record actual origin for the shared L2 producer, with all other permissions unchanged.
ALTER TABLE linggan_ai_batch DROP CONSTRAINT ai_batch_task_kind_valid;
ALTER TABLE linggan_ai_batch ADD CONSTRAINT ai_batch_task_kind_valid CHECK(
 (task_key='model_probe' AND kind='probe')
 OR (task_key IN('writing_legacy','creation_title','writing_assistant','direction_list_draft','direction_proposal') AND kind IN('interactive','trial'))
 OR (task_key IN('note_interpretation','author_org_identity','ocr_quality_audit','ocr_recognition') AND kind<>'probe')
 OR (task_key IN('content_understanding','content_understanding_deep','topic_work_research_points') AND kind IN('interactive','automatic'))
 OR (task_key IN('ops_title_label','work_comparison','creator_research','creator_account_research','comment_study','comment_problem_resolution','comment_problem_pair_review') AND kind='interactive')
 OR (task_key IN('comment_understanding','comment_problem_consolidation','topic_research','topic_research_extract_review','topic_research_resolve','topic_research_resolve_review') AND kind IN('interactive','automatic')));

ALTER TABLE insights_research_event ADD COLUMN change_ref uuid REFERENCES insights_research_change;

-- Re-evaluate only the affected member's unfinished requests. Other members'
-- demands survive, and the change is consumed after the grant commits.
CREATE FUNCTION insights_research_member_change() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE selected_domain uuid;
BEGIN
 IF TG_TABLE_NAME='linggan_cli_research' THEN selected_domain:=NEW.domain_ref; END IF;
 INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
 SELECT 'request',q.request_ref::text,txid_current()::text,p.domain_ref,p.subject_ref,p.profile_ref
 FROM insights_research_request q
 JOIN insights_note_semantic_profile p USING(profile_ref)
 JOIN insights_research_active_scope s USING(domain_ref)
 WHERE q.member_ref=NEW.member_ref AND q.status='pending' AND NOT q.historical
   AND q.created_at>=s.enabled_at AND p.source_kind='external_material'
   AND (selected_domain IS NULL OR p.domain_ref=selected_domain)
 ON CONFLICT DO NOTHING;
 RETURN NULL;
END $$;
CREATE TRIGGER research_member_after AFTER UPDATE OF state,role ON linggan_ops_member
 FOR EACH ROW WHEN (NEW.state IS DISTINCT FROM OLD.state OR NEW.role IS DISTINCT FROM OLD.role)
 EXECUTE FUNCTION insights_research_member_change();
CREATE TRIGGER research_grant_after AFTER INSERT OR UPDATE OF revoked_at ON linggan_cli_research
 FOR EACH ROW EXECUTE FUNCTION insights_research_member_change();
