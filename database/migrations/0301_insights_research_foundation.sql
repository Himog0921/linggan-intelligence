-- P10 research records. Existing profiles, observations, requests and model receipts remain authoritative.

CREATE TABLE insights_research_policy_revision (
    policy_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    domain_ref uuid NOT NULL REFERENCES observation_domain,
    revision integer NOT NULL CHECK (revision > 0),
    purpose text NOT NULL CHECK (purpose IN ('operating','expression','disabled')),
    read_enabled boolean NOT NULL DEFAULT false,
    dispatch_enabled boolean NOT NULL DEFAULT false CHECK (NOT dispatch_enabled),
    actor_ref uuid NOT NULL REFERENCES linggan_ops_member,
    reason text NOT NULL CHECK (btrim(reason) <> ''),
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now(),
    UNIQUE (domain_ref, revision),
    CHECK (purpose <> 'disabled' OR NOT read_enabled)
);

CREATE TABLE insights_research_source_version (
    evidence_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source_domain_ref uuid NOT NULL REFERENCES observation_domain,
    content_public_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
    kind text NOT NULL CHECK (kind IN ('title','body','image','comment')),
    stable_key text NOT NULL CHECK (btrim(stable_key) <> ''),
    source_ref uuid NOT NULL,
    source_version text NOT NULL CHECK (btrim(source_version) <> ''),
    raw_digest text NOT NULL CHECK (btrim(raw_digest) <> ''),
    semantic_digest text,
    locator jsonb NOT NULL CHECK (jsonb_typeof(locator) = 'object'),
    locator_digest text NOT NULL CHECK (btrim(locator_digest) <> ''),
    observed_at timestamptz NOT NULL,
    occurred_at timestamptz,
    UNIQUE (source_domain_ref, content_public_ref, kind, stable_key, source_version, locator_digest)
);
CREATE INDEX insights_research_source_lookup
    ON insights_research_source_version (content_public_ref, stable_key);

CREATE TABLE insights_research_object (
    object_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    domain_ref uuid NOT NULL REFERENCES observation_domain,
    kind text NOT NULL CHECK (kind IN ('block','task','material','proposal','judgment')),
    business_key text NOT NULL CHECK (btrim(business_key) <> ''),
    created_at timestamptz NOT NULL DEFAULT scope_001_now(),
    UNIQUE (domain_ref, kind, business_key)
);

CREATE TABLE insights_research_revision (
    revision_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    object_ref uuid NOT NULL REFERENCES insights_research_object,
    revision integer NOT NULL CHECK (revision > 0),
    previous_revision_ref uuid,
    input_key text NOT NULL CHECK (btrim(input_key) <> ''),
    method_version text NOT NULL CHECK (btrim(method_version) <> ''),
    schema_version text NOT NULL CHECK (btrim(schema_version) <> ''),
    state text NOT NULL CHECK (state IN ('not_run','queued','running','waiting','ready','partial','no_signal','failed','stale','unavailable')),
    reason_code text,
    payload jsonb NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
    origin text NOT NULL CHECK (origin IN ('imported','computed','reviewed','fixture')),
    actor_ref uuid REFERENCES linggan_ops_member,
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now(),
    UNIQUE (object_ref, revision),
    UNIQUE (object_ref, input_key),
    UNIQUE (revision_ref, object_ref),
    FOREIGN KEY (previous_revision_ref, object_ref) REFERENCES insights_research_revision(revision_ref, object_ref),
    CHECK ((previous_revision_ref IS NULL) = (revision = 1)),
    CHECK (previous_revision_ref IS DISTINCT FROM revision_ref)
);

CREATE TABLE insights_research_dependency (
    edge_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    revision_ref uuid NOT NULL REFERENCES insights_research_revision,
    fragment_key text NOT NULL CHECK (btrim(fragment_key) <> ''),
    group_key text NOT NULL CHECK (btrim(group_key) <> ''),
    evidence_ref uuid REFERENCES insights_research_source_version,
    upstream_revision_ref uuid REFERENCES insights_research_revision,
    role text NOT NULL CHECK (role IN ('support','limit','counter','context','expression')),
    use_kind text NOT NULL CHECK (btrim(use_kind) <> ''),
    CHECK ((evidence_ref IS NULL) <> (upstream_revision_ref IS NULL)),
    CHECK (upstream_revision_ref IS DISTINCT FROM revision_ref)
);
CREATE UNIQUE INDEX insights_research_dependency_evidence
    ON insights_research_dependency (revision_ref, fragment_key, group_key, evidence_ref, role, use_kind)
    WHERE evidence_ref IS NOT NULL;
CREATE UNIQUE INDEX insights_research_dependency_upstream
    ON insights_research_dependency (revision_ref, fragment_key, group_key, upstream_revision_ref, role, use_kind)
    WHERE upstream_revision_ref IS NOT NULL;
CREATE INDEX insights_research_dependency_from_evidence
    ON insights_research_dependency (evidence_ref, revision_ref) WHERE evidence_ref IS NOT NULL;
CREATE INDEX insights_research_dependency_from_upstream
    ON insights_research_dependency (upstream_revision_ref, revision_ref) WHERE upstream_revision_ref IS NOT NULL;

CREATE TABLE insights_research_brief_item (
    profile_ref uuid NOT NULL REFERENCES insights_note_semantic_profile,
    slot text NOT NULL CHECK (slot IN ('conclusion','construction','readers','expression','task','judgment')),
    object_ref uuid NOT NULL REFERENCES insights_research_object,
    revision_ref uuid NOT NULL,
    ordinal integer NOT NULL CHECK (ordinal >= 0),
    updated_at timestamptz NOT NULL DEFAULT scope_001_now(),
    PRIMARY KEY (profile_ref, slot, object_ref),
    FOREIGN KEY (revision_ref, object_ref) REFERENCES insights_research_revision(revision_ref, object_ref)
);
CREATE UNIQUE INDEX insights_research_brief_block_slot
    ON insights_research_brief_item (profile_ref, slot) WHERE slot IN ('conclusion','construction','readers','expression');
CREATE INDEX insights_research_brief_order ON insights_research_brief_item (profile_ref, slot, ordinal);
CREATE INDEX insights_research_brief_version ON insights_research_brief_item (revision_ref);

CREATE TABLE insights_research_fulfillment (
    request_ref uuid NOT NULL REFERENCES insights_research_request,
    component_key text NOT NULL CHECK (btrim(component_key) <> ''),
    revision_ref uuid NOT NULL REFERENCES insights_research_revision,
    invocation_ref uuid REFERENCES linggan_model_invocation,
    basis text NOT NULL CHECK (basis IN ('existing','shared','produced')),
    linked_at timestamptz NOT NULL DEFAULT scope_001_now(),
    PRIMARY KEY (request_ref, component_key, revision_ref),
    CHECK (basis <> 'produced' OR invocation_ref IS NOT NULL)
);

CREATE TABLE insights_research_event (
    event_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    event_key text NOT NULL UNIQUE CHECK (btrim(event_key) <> ''),
    event_kind text NOT NULL CHECK (btrim(event_kind) <> ''),
    event_digest text NOT NULL DEFAULT '',
    domain_ref uuid NOT NULL REFERENCES observation_domain,
    profile_ref uuid REFERENCES insights_note_semantic_profile,
    target_ref uuid NOT NULL,
    before_ref uuid,
    after_ref uuid,
    actor_ref uuid REFERENCES linggan_ops_member,
    reason_code text NOT NULL CHECK (btrim(reason_code) <> ''),
    received_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX insights_research_event_target ON insights_research_event (target_ref, event_kind, received_at);
CREATE INDEX insights_research_event_domain ON insights_research_event (domain_ref, received_at);
CREATE INDEX insights_research_event_restoration
    ON insights_research_event (before_ref) WHERE event_kind = 'source_restored';

DO $$
DECLARE relation text;
BEGIN
    FOREACH relation IN ARRAY ARRAY[
        'policy_revision', 'source_version', 'object', 'revision', 'dependency', 'fulfillment', 'event'
    ] LOOP
        EXECUTE format(
            'CREATE TRIGGER %I BEFORE UPDATE OR DELETE ON %I FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation()',
            'insights_research_' || relation || '_immutable', 'insights_research_' || relation
        );
    END LOOP;
END $$;
