CREATE TABLE insights_domain_thresholds(
 domain_ref uuid NOT NULL REFERENCES observation_domain,platform text NOT NULL DEFAULT 'xhs' CHECK(platform='xhs'),
 rule_version text NOT NULL, config jsonb NOT NULL, lexicon_version text NOT NULL,
 effective_from timestamptz NOT NULL DEFAULT scope_001_now(),effective_to timestamptz,
 actor_ref uuid,reason text NOT NULL CHECK(btrim(reason)<>''),
 PRIMARY KEY(domain_ref,platform,rule_version)
);
CREATE UNIQUE INDEX insights_current_rule ON insights_domain_thresholds(domain_ref,platform) WHERE effective_to IS NULL;
CREATE FUNCTION insights_freeze_rule() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP='UPDATE' AND OLD.effective_to IS NULL AND NEW.effective_to>=OLD.effective_from
 AND to_jsonb(NEW)-'effective_to'=to_jsonb(OLD)-'effective_to' THEN RETURN NEW; END IF;
 RAISE EXCEPTION 'Insights threshold history is immutable';
END $$;
CREATE TRIGGER insights_rule_history BEFORE UPDATE OR DELETE ON insights_domain_thresholds FOR EACH ROW EXECUTE FUNCTION insights_freeze_rule();

CREATE TABLE insights_note_semantic_profile(
 profile_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),domain_ref uuid NOT NULL REFERENCES observation_domain,
 platform text NOT NULL DEFAULT 'xhs' CHECK(platform='xhs'),
 source_kind text NOT NULL CHECK(source_kind IN ('external_material','own_publication')),
 subject_ref uuid NOT NULL,evaluation_ref uuid,visible boolean NOT NULL DEFAULT false,
 first_seen_at timestamptz NOT NULL, first_qualified_observed_at timestamptz,
 event_at timestamptz NOT NULL,event_kind text NOT NULL DEFAULT 'first_seen',
 last_material_change_at timestamptz NOT NULL,
 UNIQUE(domain_ref,source_kind,subject_ref)
);
CREATE INDEX insights_discovery ON insights_note_semantic_profile(domain_ref,source_kind,event_at DESC,profile_ref DESC) WHERE visible;
CREATE INDEX insights_subject ON insights_note_semantic_profile(subject_ref);
CREATE TABLE insights_semantic_evaluation(
 evaluation_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(), profile_ref uuid NOT NULL REFERENCES insights_note_semantic_profile,
 input_fingerprint text NOT NULL,rule_version text NOT NULL, facts jsonb NOT NULL,
 computed_at timestamptz NOT NULL DEFAULT scope_001_now(),evaluated_business_date date NOT NULL,
 previous_evaluation_ref uuid REFERENCES insights_semantic_evaluation,change_reason text NOT NULL,
 CHECK((facts->>'external_tier' IS NULL)<>(facts->>'own_perf_tier' IS NULL)),
 CHECK(facts->>'identity_state'<>'own' OR NOT ((facts->>'channel_a_eligible')::boolean OR
 (facts->>'channel_b_eligible')::boolean OR (facts->>'comment_plan_eligible')::boolean))
);
ALTER TABLE insights_note_semantic_profile ADD FOREIGN KEY(evaluation_ref) REFERENCES insights_semantic_evaluation;
CREATE INDEX insights_history ON insights_semantic_evaluation(profile_ref,computed_at DESC);
CREATE TABLE insights_member_bookmark(
 member_ref uuid NOT NULL REFERENCES linggan_ops_member,source_kind text NOT NULL,subject_ref uuid NOT NULL,
 bookmarked_at timestamptz NOT NULL DEFAULT scope_001_now(),removed_at timestamptz,
 PRIMARY KEY(member_ref,source_kind,subject_ref)
);
CREATE TABLE insights_research_request(
 request_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),member_ref uuid NOT NULL REFERENCES linggan_ops_member,
 profile_ref uuid NOT NULL REFERENCES insights_note_semantic_profile,evaluation_ref uuid NOT NULL REFERENCES insights_semantic_evaluation,
 note text,status text NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','cancelled','blocked')),
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),ended_at timestamptz,reason text
);
CREATE UNIQUE INDEX insights_pending_request ON insights_research_request(profile_ref,member_ref) WHERE status='pending';
CREATE TABLE insights_projection_run(
 run_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),domain_ref uuid REFERENCES observation_domain,
 mode text NOT NULL CHECK(mode IN ('full','incremental','preview')),stage text NOT NULL DEFAULT 'queued',
 cutoff timestamptz NOT NULL DEFAULT scope_001_now(),finished_at timestamptz,actor_ref uuid,
 total bigint NOT NULL DEFAULT 0,processed bigint NOT NULL DEFAULT 0,reused bigint NOT NULL DEFAULT 0,
 excluded bigint NOT NULL DEFAULT 0,failed bigint NOT NULL DEFAULT 0,cursor_ref uuid,
 distribution jsonb NOT NULL DEFAULT '{}',rule_version text,config jsonb,error_code text
);
CREATE TABLE insights_dirty(
 source_kind text NOT NULL,subject_ref uuid NOT NULL,changed_at timestamptz NOT NULL DEFAULT scope_001_now(),
 PRIMARY KEY(source_kind,subject_ref)
);
CREATE TABLE insights_run_item(
 run_ref uuid NOT NULL REFERENCES insights_projection_run,subject_ref uuid NOT NULL,source_kind text NOT NULL,
 PRIMARY KEY(run_ref,subject_ref,source_kind)
);
