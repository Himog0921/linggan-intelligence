-- Topic identity is a stable projection across multiple independently versioned tasks.
CREATE TABLE insights_topic_bookmark (
    member_ref uuid NOT NULL REFERENCES linggan_ops_member,
    topic_ref uuid NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now(),
    PRIMARY KEY(member_ref, topic_ref)
);

CREATE TABLE insights_topic_feedback (
    feedback_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    member_ref uuid NOT NULL REFERENCES linggan_ops_member,
    topic_ref uuid NOT NULL,
    topic_revision text NOT NULL,
    kind text NOT NULL CHECK(kind IN ('misassigned','mixed_people','not_transferable')),
    reason text NOT NULL CHECK(btrim(reason) <> ''),
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX insights_topic_feedback_target ON insights_topic_feedback(topic_ref,topic_revision);

-- Members propose questions. Only adjudications can publish into the P10 judgment ledger.
CREATE TABLE insights_review_question (
    question_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    member_ref uuid NOT NULL REFERENCES linggan_ops_member,
    domain_ref uuid NOT NULL REFERENCES observation_domain,
    topic_ref uuid NOT NULL,
    evidence_ref uuid NOT NULL REFERENCES insights_research_source_version,
    proposal jsonb NOT NULL CHECK(jsonb_typeof(proposal)='object'),
    as_of timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX insights_review_by_topic ON insights_review_question(topic_ref);
CREATE TABLE insights_review_observation (
    question_ref uuid NOT NULL REFERENCES insights_review_question,
    topic_ref uuid NOT NULL,
    member_ref uuid NOT NULL REFERENCES linggan_ops_member,
    evidence_ref uuid NOT NULL REFERENCES insights_research_source_version,
    role text NOT NULL CHECK(role IN ('support','limit','counter','context')),
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now(),
    PRIMARY KEY(question_ref,evidence_ref)
);
CREATE INDEX insights_review_observed ON insights_review_observation(topic_ref,question_ref);
CREATE TABLE insights_review_decision (
    decision_ref bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    question_ref uuid NOT NULL REFERENCES insights_review_question,
    member_ref uuid NOT NULL REFERENCES linggan_ops_member,
    action text NOT NULL CHECK(action IN ('keep','amend','withdraw','pending')),
    reason text NOT NULL CHECK(btrim(reason) <> ''),
    revision_ref uuid REFERENCES insights_research_revision,
    reviewed_refs uuid[] NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX insights_review_history ON insights_review_decision(question_ref,decision_ref);

-- Topic identity is derived from the four facets of a reader's accepted task.
-- The directory keeps organizing subjects separately from topic identity.
CREATE FUNCTION insights_reading_task_topic(domain uuid, payload jsonb) RETURNS uuid
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT CASE WHEN count(field) = 4 AND bool_and(length(field) BETWEEN 1 AND 500)
        THEN substr(encode(sha256(convert_to(jsonb_build_array(
                  'insights.topic.v1', domain, jsonb_agg(field ORDER BY ordinal)
             )::text, 'UTF8')), 'hex'), 1, 32)::uuid
        END
    FROM unnest(ARRAY[payload->>'reader', payload->>'scene', payload->>'decision', payload->>'answer_scope'])
             WITH ORDINALITY raw(value, ordinal)
    CROSS JOIN LATERAL (SELECT btrim(regexp_replace(normalize(value, NFKC), '[[:space:]]+', ' ', 'g')) AS field) normalized
$$;

CREATE INDEX insights_task_revision_topic_candidates ON insights_research_revision(object_ref, revision DESC)
    WHERE payload ?& ARRAY['reader', 'scene', 'decision', 'answer_scope'];

-- A member's selection is versioned independently of the shared research.
CREATE TABLE insights_material_selection (
    member_ref uuid NOT NULL REFERENCES linggan_ops_member,
    topic_ref uuid NOT NULL,
    version integer NOT NULL DEFAULT 0 CHECK (version >= 0),
    PRIMARY KEY (member_ref,topic_ref)
);
CREATE TABLE insights_material_selection_revision (
    member_ref uuid NOT NULL,
    topic_ref uuid NOT NULL,
    version integer NOT NULL CHECK (version > 0),
    items jsonb NOT NULL CHECK (jsonb_typeof(items)='array'),
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now(),
    PRIMARY KEY (member_ref,topic_ref,version),
    FOREIGN KEY (member_ref,topic_ref) REFERENCES insights_material_selection
);
CREATE TRIGGER insights_material_selection_revision_immutable
    BEFORE UPDATE OR DELETE ON insights_material_selection_revision
    FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

-- A gap points to the existing member intent; supply is still shared by P11.
CREATE TABLE insights_material_selection_research (
    member_ref uuid NOT NULL REFERENCES linggan_ops_member,
    topic_ref uuid NOT NULL,
    gap_key text NOT NULL,
    request_ref uuid NOT NULL REFERENCES insights_research_request,
    PRIMARY KEY (member_ref,topic_ref,gap_key,request_ref)
);

ALTER TABLE insights_research_request ADD COLUMN requested_component text
    CHECK (requested_component IN ('conclusion','construction','expression'));

CREATE FUNCTION insights_selection_request_expanded() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref)
    SELECT 'request',NEW.request_ref::text,txid_current()::text,p.domain_ref,p.subject_ref,p.profile_ref
    FROM insights_note_semantic_profile p JOIN insights_research_active_scope s USING(domain_ref)
    WHERE p.profile_ref=NEW.profile_ref AND p.source_kind='external_material'
    ON CONFLICT DO NOTHING;
    RETURN NULL;
END $$;
CREATE TRIGGER insights_selection_request_expanded AFTER UPDATE OF requested_component ON insights_research_request
    FOR EACH ROW WHEN (OLD.requested_component IS DISTINCT FROM NEW.requested_component)
    EXECUTE FUNCTION insights_selection_request_expanded();
