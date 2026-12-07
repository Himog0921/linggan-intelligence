-- The refresh writer replaces all rows in one transaction with a shared generation ID and time.
-- Mutable pick and owner state come from decisions; publication readings come from Ops.
CREATE TABLE linggan_opportunity_v2_snapshot (
    problem_ref uuid PRIMARY KEY REFERENCES linggan_comment_problem_definition(problem_ref),
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    snapshot_ref uuid NOT NULL,
    computed_at timestamptz NOT NULL,
    rank_position integer CHECK (rank_position > 0),
    total bigint CHECK (total >= 0),
    recent_new bigint CHECK (recent_new >= 0),
    works bigint CHECK (works >= 0),
    kind text CHECK (kind IN ('unanswered', 'weakly_answered', 'external_hit_adaptable', 'own_hit_reusable')),
    external_count bigint CHECK (external_count >= 0),
    external_top_likes bigint CHECK (external_top_likes >= 0),
    own_count bigint CHECK (own_count >= 0),
    own_top_reads bigint CHECK (own_top_reads >= 0),
    valid_angles integer CHECK (valid_angles >= 0),
    angles_pending boolean NOT NULL DEFAULT true,
    draft_status text NOT NULL DEFAULT 'not_generated'
        CHECK (draft_status IN ('passed', 'blocked', 'not_generated')),
    -- Ordered material observation references only. Read-time source qualification emits tombstones.
    voice_material_refs uuid[] NOT NULL DEFAULT '{}',
    CONSTRAINT opportunity_v2_snapshot_voice_refs CHECK (
        CASE WHEN coalesce(array_ndims(voice_material_refs), 1) = 1
             THEN cardinality(voice_material_refs) <= 3 AND array_position(voice_material_refs, NULL) IS NULL
             ELSE false END
    )
);

CREATE INDEX opportunity_v2_snapshot_domain_rank
    ON linggan_opportunity_v2_snapshot (domain_ref, rank_position, problem_ref);

-- Keep the original problem identity after a merge. Read current identities through
-- linggan_comment_problem_resolution without rewriting the ledger.
CREATE TABLE linggan_opportunity_v2_decision (
    decision_ref uuid PRIMARY KEY,
    request_ref uuid NOT NULL UNIQUE,
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    problem_ref uuid NOT NULL REFERENCES linggan_comment_problem_definition(problem_ref),
    week date NOT NULL CHECK (extract(isodow FROM week) = 1),
    decided_at timestamptz NOT NULL DEFAULT scope_001_now(),
    result text NOT NULL CHECK (result IN (
        'picked', 'queued', 'cooling_down', 'ineligible', 'withdrawn',
        'backfilled', 'claimed', 'corrected', 'undone', 'disputed'
    )),
    -- Event result and the API's pick lifecycle are independent.
    pick_status text CHECK (pick_status IN ('awaiting_claim', 'writing', 'published', 'hit', 'miss', 'withdrawn')),
    matched_rule text NOT NULL CHECK (btrim(matched_rule) <> ''),
    policy_version text NOT NULL CHECK (btrim(policy_version) <> ''),
    actor_type text NOT NULL CHECK (actor_type IN ('system', 'human')),
    actor_member_ref uuid REFERENCES linggan_ops_member(member_ref),
    creation_idea_ref uuid REFERENCES linggan_creation_idea_box(idea_ref),
    -- A pick or backfill's own decision_ref is its pickRef. Subsequent events can reference it.
    pick_ref uuid REFERENCES linggan_opportunity_v2_decision(decision_ref),
    related_decision_ref uuid REFERENCES linggan_opportunity_v2_decision(decision_ref),
    ineligible_reason text CHECK (ineligible_reason IN (
        'cooling_down', 'guardrail_blocked', 'no_valid_angle', 'no_live_voice', 'handed_to_reuse'
    )),
    ineligible_until date,
    correction_reason text CHECK (correction_reason IN (
        'wrong_merge', 'not_target_audience', 'angle_unfit', 'recently_done', 'other'
    )),
    dispute_kind text CHECK (dispute_kind IN ('not_answering_this_problem', 'wrong_answer_status')),
    disputed_work_ref uuid REFERENCES linggan_material_content(public_ref),
    note text,
    rank_position integer CHECK (rank_position > 0),
    works bigint CHECK (works >= 0),
    -- Freeze WhyFacts at selection for historical reads. A5 reads past weeks without a snapshot.
    why_facts jsonb CHECK (jsonb_typeof(why_facts) = 'object'),
    CONSTRAINT opportunity_v2_decision_actor CHECK ((actor_type = 'human') = (actor_member_ref IS NOT NULL)),
    CONSTRAINT opportunity_v2_decision_ineligibility CHECK (
        CASE result
            WHEN 'cooling_down' THEN ineligible_reason IS NOT DISTINCT FROM 'cooling_down'
            WHEN 'ineligible' THEN ineligible_reason IS NOT NULL
            WHEN 'withdrawn' THEN ineligible_reason IS NULL OR ineligible_reason = 'guardrail_blocked'
            ELSE ineligible_reason IS NULL
        END
        AND (ineligible_until IS NULL OR ineligible_reason IS NOT NULL)
    ),
    CONSTRAINT opportunity_v2_decision_correction CHECK (
        (result = 'corrected') = (correction_reason IS NOT NULL)
        AND (correction_reason IS DISTINCT FROM 'other'
             OR (note IS NOT NULL AND char_length(note) <= 200 AND note ~ '[^[:space:]]'
                 AND note !~ '[\r\n]'))
    ),
    CONSTRAINT opportunity_v2_decision_dispute CHECK (
        (result = 'disputed') = (dispute_kind IS NOT NULL)
        AND (result = 'disputed') = (disputed_work_ref IS NOT NULL)
    ),
    CONSTRAINT opportunity_v2_decision_pick_facts CHECK (
        result NOT IN ('picked', 'backfilled') OR (rank_position IS NOT NULL AND why_facts IS NOT NULL)
    )
);

CREATE INDEX opportunity_v2_decision_domain_week
    ON linggan_opportunity_v2_decision (domain_ref, week DESC, decided_at, decision_ref);
CREATE INDEX opportunity_v2_decision_problem_week
    ON linggan_opportunity_v2_decision (problem_ref, week DESC);
CREATE INDEX opportunity_v2_decision_pick
    ON linggan_opportunity_v2_decision (pick_ref, decided_at) WHERE pick_ref IS NOT NULL;

-- The source has a unique problem_ref. The guard validates the accompanying domain without
-- adding a composite key to the comment research table.
CREATE FUNCTION linggan_opportunity_v2_check_problem_domain() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM linggan_comment_problem_definition p
        WHERE p.problem_ref = NEW.problem_ref AND p.domain_ref <> NEW.domain_ref
    ) THEN
        RAISE EXCEPTION 'opportunity problem belongs to a different domain' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER opportunity_v2_snapshot_problem_domain
    BEFORE INSERT OR UPDATE OF problem_ref, domain_ref ON linggan_opportunity_v2_snapshot
    FOR EACH ROW EXECUTE FUNCTION linggan_opportunity_v2_check_problem_domain();
CREATE TRIGGER opportunity_v2_decision_problem_domain
    BEFORE INSERT ON linggan_opportunity_v2_decision
    FOR EACH ROW EXECUTE FUNCTION linggan_opportunity_v2_check_problem_domain();

CREATE TRIGGER opportunity_v2_decision_immutable
    BEFORE UPDATE OR DELETE ON linggan_opportunity_v2_decision
    FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE TRIGGER opportunity_v2_decision_no_truncate
    BEFORE TRUNCATE ON linggan_opportunity_v2_decision
    FOR EACH STATEMENT EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
