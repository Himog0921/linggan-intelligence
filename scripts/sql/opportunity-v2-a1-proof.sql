-- Runs after the full migration chain, in the owned runtime-schema proof database.
BEGIN;
DO $proof$
DECLARE
    domain_id constant uuid := '00000000-0000-4000-8000-000000000001';
    other_domain constant uuid := '00000000-0000-4000-8000-000000000002';
    old_problem constant uuid := gen_random_uuid();
    new_problem constant uuid := gen_random_uuid();
    invocation_id constant uuid := gen_random_uuid();
    pick_id constant uuid := gen_random_uuid();
    request_id constant uuid := gen_random_uuid();
    generation_id constant uuid := gen_random_uuid();
    shanghai_week constant date := (timestamptz '2026-12-06 16:00:00+00' AT TIME ZONE 'Asia/Shanghai')::date;
    historical_why constant jsonb := '{
      "demand":{"recentNew":null,"total":2},
      "gap":{"kind":null,"externalCount":null,"externalTopLikes":null,"ownCount":null,"ownTopReads":null},
      "feasible":{"validAngles":null,"anglesPending":true,"draft":"not_generated"},
      "rank":{"position":1,"quota":8,"inQueue":false},"backfill":null
    }';
    failed_constraint text;
BEGIN
    -- Only the synthetic upstream definition and invocation skip unrelated model/request FKs.
    -- Restore normal trigger semantics before all opportunity writes and the real merge insert.
    SET LOCAL session_replication_role = replica;
    INSERT INTO linggan_model_invocation (
        invocation_ref, connection_version_ref, model_ref, operation, request_hash, state,
        reserved_tokens, charged_tokens, task_key, task_config_ref, budget_day, usage_state,
        dispatch_state, finished_at
    )
    SELECT invocation_id, gen_random_uuid(), gen_random_uuid(), 'analyze', repeat('a', 64),
           'succeeded', 1, 1, 'comment_understanding', current_config_ref, shanghai_week,
           'unknown_reserved', 'started', scope_001_now()
    FROM linggan_ai_task_setting WHERE task_key = 'comment_understanding';
    INSERT INTO linggan_comment_problem_definition (
        definition_ref, problem_ref, domain_ref, label, goal, barrier, source_request_ref,
        source_signal_ordinal, origin_invocation_ref
    )
    SELECT gen_random_uuid(), seed.problem_id, domain_id, 'Synthetic problem', 'Goal', 'Barrier',
           gen_random_uuid(), 0, invocation_id
    FROM (VALUES (old_problem), (new_problem)) seed(problem_id);
    SET LOCAL session_replication_role = origin;

    INSERT INTO linggan_opportunity_v2_snapshot
        (problem_ref, domain_ref, snapshot_ref, computed_at, rank_position, total, works)
    VALUES (old_problem, domain_id, generation_id, scope_001_now(), 1, 2, 0);
    INSERT INTO linggan_opportunity_v2_decision (
        decision_ref, request_ref, domain_ref, problem_ref, week, result, pick_status,
        matched_rule, policy_version, actor_type, rank_position, works, why_facts
    )
    VALUES (
        pick_id, request_id, domain_id, old_problem, shanghai_week, 'picked', 'awaiting_claim',
        'synthetic-rule', 'synthetic-v1', 'system', 1, 0, historical_why
    );
    IF NOT EXISTS (
        SELECT 1 FROM linggan_opportunity_v2_snapshot
        WHERE problem_ref = old_problem AND recent_new IS NULL AND external_count IS NULL
          AND own_top_reads IS NULL AND works = 0 AND valid_angles IS NULL AND angles_pending
    ) THEN RAISE EXCEPTION 'snapshot must distinguish unknown and known zero'; END IF;
    RAISE NOTICE 'ok - snapshot preserves NULL versus known zero';

    BEGIN
        UPDATE linggan_opportunity_v2_decision SET note = 'changed' WHERE decision_ref = pick_id;
        RAISE EXCEPTION 'decision UPDATE unexpectedly succeeded';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM <> 'Linggan Browser Producer Runtime facts are append-only' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'ok - decision UPDATE is rejected';
    BEGIN
        DELETE FROM linggan_opportunity_v2_decision WHERE decision_ref = pick_id;
        RAISE EXCEPTION 'decision DELETE unexpectedly succeeded';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM <> 'Linggan Browser Producer Runtime facts are append-only' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'ok - decision DELETE is rejected';
    BEGIN
        TRUNCATE linggan_opportunity_v2_decision;
        RAISE EXCEPTION 'decision TRUNCATE unexpectedly succeeded';
    EXCEPTION WHEN raise_exception THEN
        IF SQLERRM <> 'Linggan Browser Producer Runtime facts are append-only' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'ok - decision TRUNCATE is rejected';
    BEGIN
        INSERT INTO linggan_opportunity_v2_decision (
            decision_ref, request_ref, domain_ref, problem_ref, week, result,
            matched_rule, policy_version, actor_type
        )
        VALUES (gen_random_uuid(), request_id, domain_id, new_problem, shanghai_week,
                'queued', 'synthetic-rule', 'synthetic-v1', 'system');
        RAISE EXCEPTION 'duplicate request_ref unexpectedly succeeded';
    EXCEPTION WHEN unique_violation THEN
        GET STACKED DIAGNOSTICS failed_constraint = CONSTRAINT_NAME;
        IF failed_constraint <> 'linggan_opportunity_v2_decision_request_ref_key' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'ok - duplicate request_ref is rejected across distinct decisions';
    BEGIN
        INSERT INTO linggan_opportunity_v2_decision (
            decision_ref, request_ref, domain_ref, problem_ref, week, result,
            matched_rule, policy_version, actor_type
        )
        VALUES (gen_random_uuid(), gen_random_uuid(), domain_id, old_problem, shanghai_week + 1,
                'queued', 'synthetic-rule', 'synthetic-v1', 'system');
        RAISE EXCEPTION 'non-Monday decision unexpectedly succeeded';
    EXCEPTION WHEN check_violation THEN
        GET STACKED DIAGNOSTICS failed_constraint = CONSTRAINT_NAME;
        IF failed_constraint <> 'linggan_opportunity_v2_decision_week_check' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'ok - Shanghai Monday accepted and Tuesday rejected';
    BEGIN
        INSERT INTO linggan_opportunity_v2_decision (
            decision_ref, request_ref, domain_ref, problem_ref, week, result,
            matched_rule, policy_version, actor_type
        )
        VALUES (gen_random_uuid(), gen_random_uuid(), domain_id, old_problem, shanghai_week,
                'claimed', 'synthetic-rule', 'synthetic-v1', 'human');
        RAISE EXCEPTION 'human actor without member ID unexpectedly succeeded';
    EXCEPTION WHEN check_violation THEN
        GET STACKED DIAGNOSTICS failed_constraint = CONSTRAINT_NAME;
        IF failed_constraint <> 'opportunity_v2_decision_actor' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'ok - human actor requires an Ops member ID';
    BEGIN
        INSERT INTO linggan_opportunity_v2_snapshot (problem_ref, domain_ref, snapshot_ref, computed_at)
        VALUES (gen_random_uuid(), domain_id, generation_id, scope_001_now());
        RAISE EXCEPTION 'unregistered problem unexpectedly succeeded';
    EXCEPTION WHEN foreign_key_violation THEN
        GET STACKED DIAGNOSTICS failed_constraint = CONSTRAINT_NAME;
        IF failed_constraint <> 'linggan_opportunity_v2_snapshot_problem_ref_fkey' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'ok - snapshot requires an existing comment research problem';
    BEGIN
        INSERT INTO linggan_opportunity_v2_snapshot (problem_ref, domain_ref, snapshot_ref, computed_at)
        VALUES (new_problem, other_domain, generation_id, scope_001_now());
        RAISE EXCEPTION 'cross-domain snapshot unexpectedly succeeded';
    EXCEPTION WHEN check_violation THEN
        IF SQLERRM <> 'opportunity problem belongs to a different domain' THEN RAISE; END IF;
    END;
    RAISE NOTICE 'ok - snapshot rejects a problem from another domain';

    INSERT INTO linggan_comment_problem_redirect (redirect_ref, from_problem_ref, to_problem_ref, decision_invocation_ref)
    VALUES (gen_random_uuid(), old_problem, new_problem, invocation_id);
    DELETE FROM linggan_opportunity_v2_snapshot;
    INSERT INTO linggan_opportunity_v2_snapshot (problem_ref, domain_ref, snapshot_ref, computed_at)
    VALUES (new_problem, domain_id, gen_random_uuid(), scope_001_now());
    IF NOT EXISTS (
        SELECT 1 FROM linggan_opportunity_v2_decision d
        JOIN linggan_comment_problem_resolution r ON r.problem_ref = d.problem_ref
        JOIN linggan_opportunity_v2_snapshot s ON s.problem_ref = r.current_ref AND s.domain_ref = d.domain_ref
        WHERE d.decision_ref = pick_id AND d.problem_ref = old_problem AND d.why_facts = historical_why
          AND d.works = 0 AND s.problem_ref = new_problem AND s.snapshot_ref <> generation_id
    ) OR EXISTS (SELECT 1 FROM linggan_opportunity_v2_snapshot WHERE problem_ref = old_problem)
      OR EXISTS (SELECT 1 FROM linggan_opportunity_problem WHERE problem_ref IN (old_problem, new_problem))
    THEN RAISE EXCEPTION 'merge and snapshot replacement must preserve the original decision'; END IF;
    RAISE NOTICE 'ok - real merge view resolves an old decision into the replaced snapshot without v1 registration';
END
$proof$;
ROLLBACK;
