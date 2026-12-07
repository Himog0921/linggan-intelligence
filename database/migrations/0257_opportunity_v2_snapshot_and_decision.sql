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

-- A picked card's historical facts must remain readable after the current snapshot is replaced.
-- Strict mode and IS TRUE reject absent fields as well as incorrectly typed values.
CREATE FUNCTION linggan_opportunity_v2_valid_why_facts(facts jsonb) RETURNS boolean
LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT jsonb_path_match(facts, $path$
        strict
        $.type() == "object" &&
        $.demand.type() == "object" &&
        ($.demand.recentNew.type() == "number" || $.demand.recentNew.type() == "null") &&
        ($.demand.total.type() == "number" || $.demand.total.type() == "null") &&
        $.gap.type() == "object" &&
        ($.gap.kind.type() == "null" || $.gap.kind == "unanswered" || $.gap.kind == "weakly_answered" ||
         $.gap.kind == "external_hit_adaptable" || $.gap.kind == "own_hit_reusable") &&
        ($.gap.externalCount.type() == "number" || $.gap.externalCount.type() == "null") &&
        ($.gap.externalTopLikes.type() == "number" || $.gap.externalTopLikes.type() == "null") &&
        ($.gap.ownCount.type() == "number" || $.gap.ownCount.type() == "null") &&
        ($.gap.ownTopReads.type() == "number" || $.gap.ownTopReads.type() == "null") &&
        $.feasible.type() == "object" &&
        ($.feasible.validAngles.type() == "number" || $.feasible.validAngles.type() == "null") &&
        $.feasible.anglesPending.type() == "boolean" &&
        ($.feasible.draft == "passed" || $.feasible.draft == "blocked" ||
         $.feasible.draft == "not_generated") &&
        $.rank.type() == "object" && $.rank.position.type() == "number" &&
        $.rank.quota.type() == "number" && $.rank.inQueue.type() == "boolean" &&
        ($.backfill.type() == "null" ||
         ($.backfill.type() == "object" &&
          $.backfill.replacedPickRef.type() == "string" && $.backfill.replacedProblem.type() == "string" &&
          $.backfill.replacedRank.type() == "number" &&
          ($.backfill.cause == "marked_wrong" || $.backfill.cause == "guardrail_blocked") &&
          ($.backfill.reason.type() == "null" || $.backfill.reason == "wrong_merge" ||
           $.backfill.reason == "not_target_audience" || $.backfill.reason == "angle_unfit" ||
           $.backfill.reason == "recently_done" || $.backfill.reason == "other") &&
          ($.backfill.note.type() == "string" || $.backfill.note.type() == "null")))
    $path$, '{}'::jsonb, true) IS TRUE
$$;

-- Keep the original problem identity after a merge. Read current identities through
-- linggan_comment_problem_resolution without rewriting the ledger.
CREATE TABLE linggan_opportunity_v2_decision (
    decision_ref uuid PRIMARY KEY,
    request_ref uuid NOT NULL UNIQUE,
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    problem_ref uuid NOT NULL REFERENCES linggan_comment_problem_definition(problem_ref),
    week date NOT NULL CHECK (isfinite(week) AND extract(isodow FROM week) = 1),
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
    pick_ref uuid,
    related_decision_ref uuid,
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
    why_facts jsonb,
    UNIQUE (domain_ref, decision_ref),
    CONSTRAINT opportunity_v2_decision_pick_domain_fk
        FOREIGN KEY (domain_ref, pick_ref) REFERENCES linggan_opportunity_v2_decision(domain_ref, decision_ref),
    CONSTRAINT opportunity_v2_decision_related_domain_fk
        FOREIGN KEY (domain_ref, related_decision_ref) REFERENCES linggan_opportunity_v2_decision(domain_ref, decision_ref),
    CONSTRAINT opportunity_v2_decision_why_facts CHECK (
        why_facts IS NULL OR linggan_opportunity_v2_valid_why_facts(why_facts)
    ),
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
        result NOT IN ('picked', 'backfilled') OR (
            rank_position IS NOT NULL AND why_facts IS NOT NULL
            AND why_facts #> '{rank,position}' = to_jsonb(rank_position)
        )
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
CREATE FUNCTION linggan_opportunity_v2_check_domain_refs() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM linggan_comment_problem_definition p
        WHERE p.problem_ref = NEW.problem_ref AND p.domain_ref <> NEW.domain_ref
    ) THEN
        RAISE EXCEPTION 'opportunity problem belongs to a different domain' USING ERRCODE = '23514';
    END IF;
    IF TG_TABLE_NAME = 'linggan_opportunity_v2_decision' THEN
        IF EXISTS (
            SELECT 1 FROM linggan_creation_idea_box i
            WHERE i.idea_ref = NEW.creation_idea_ref AND i.domain_ref <> NEW.domain_ref
        ) THEN
            RAISE EXCEPTION 'opportunity creation idea belongs to a different domain' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER opportunity_v2_snapshot_problem_domain
    BEFORE INSERT OR UPDATE OF problem_ref, domain_ref ON linggan_opportunity_v2_snapshot
    FOR EACH ROW EXECUTE FUNCTION linggan_opportunity_v2_check_domain_refs();
CREATE TRIGGER opportunity_v2_decision_problem_domain
    BEFORE INSERT ON linggan_opportunity_v2_decision
    FOR EACH ROW EXECUTE FUNCTION linggan_opportunity_v2_check_domain_refs();

CREATE TRIGGER opportunity_v2_decision_immutable
    BEFORE UPDATE OR DELETE ON linggan_opportunity_v2_decision
    FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE TRIGGER opportunity_v2_decision_no_truncate
    BEFORE TRUNCATE ON linggan_opportunity_v2_decision
    FOR EACH STATEMENT EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
