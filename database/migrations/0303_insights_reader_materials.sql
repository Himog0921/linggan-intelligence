-- Channel B units record the physical run boundary; per-target acceptance is separate.
-- Only historical reuse carries references to the already existing billable invocation.
CREATE TABLE insights_comment_b_unit (
 unit_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
 domain_ref uuid NOT NULL REFERENCES observation_domain,
 work_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
 stage text NOT NULL CHECK(stage IN ('comment','discovery')),
 origin text NOT NULL CHECK(origin IN ('legacy','synthetic','pending')),
 method text NOT NULL,
 input_fingerprint text NOT NULL,
 state text NOT NULL CHECK(state IN ('planned','running','succeeded','partial','failed','dispatch_unknown')),
 reason text,
 created_at timestamptz NOT NULL DEFAULT scope_001_now(),
 finished_at timestamptz,
 CHECK(origin<>'legacy' OR stage='comment')
);
CREATE TABLE insights_comment_b_unit_target (
 unit_ref uuid NOT NULL REFERENCES insights_comment_b_unit,
 need_ref uuid NOT NULL REFERENCES insights_research_need,
 source_ref uuid NOT NULL REFERENCES linggan_material_comment(material_ref),
 position int NOT NULL CHECK(position BETWEEN 1 AND 20),
 state text NOT NULL CHECK(state IN ('planned','running','accepted','needs_context','failed','dispatch_unknown','withheld')),
 reason text,
 result jsonb,
 binding_ref uuid REFERENCES insights_research_binding,
 result_ref uuid REFERENCES linggan_comment_research_result(request_ref),
 invocation_ref uuid REFERENCES linggan_model_invocation,
 PRIMARY KEY(unit_ref,need_ref),
 UNIQUE(unit_ref,position),
 CHECK((state IN ('accepted','needs_context'))=(result IS NOT NULL)),
 CHECK(result IS NULL OR jsonb_typeof(result)='object'),
 CHECK((binding_ref IS NULL)=(result_ref IS NULL) AND (result_ref IS NULL)=(invocation_ref IS NULL))
);
CREATE INDEX insights_comment_b_target_need ON insights_comment_b_unit_target(need_ref,source_ref,unit_ref);

-- A saved quotation belongs to the member, independent of work bookmarks.
CREATE TABLE insights_reader_bookmark (
 member_ref uuid NOT NULL REFERENCES linggan_ops_member,
 object_ref uuid NOT NULL,
 revision_ref uuid NOT NULL,
 bookmarked_at timestamptz NOT NULL DEFAULT scope_001_now(),
 removed_at timestamptz,
 PRIMARY KEY(member_ref,object_ref),
 FOREIGN KEY(revision_ref,object_ref) REFERENCES insights_research_revision(revision_ref,object_ref)
);
CREATE INDEX insights_reader_accepted ON insights_research_event(after_ref, profile_ref)
 WHERE event_kind IN ('revision_accepted','projection_rechecked');
CREATE INDEX insights_reader_latest ON insights_research_revision(recorded_at DESC,revision_ref DESC)
 WHERE schema_version='insights-reader-material.v1';
CREATE INDEX insights_reader_uses ON insights_research_revision((payload->>'material_ref'))
 WHERE schema_version='insights-reader-task.v1';
