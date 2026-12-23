-- No grants, queues or browser actions are created by this migration.
-- An operator binds a specific, expiring, batch material grant to its domain,
-- station and finite Shanghai-day run limit. NULL/absent authority never falls back
-- to a manual single-run permission.
CREATE TABLE collection_comment_schedule (
    domain_ref uuid PRIMARY KEY REFERENCES observation_domain,
    authorization_ref uuid UNIQUE NOT NULL REFERENCES collection_acquisition_authorization,
    station_ref uuid NOT NULL REFERENCES execution_station,
    daily_run_limit integer NOT NULL CHECK (daily_run_limit > 0),
    only_content_ref uuid REFERENCES linggan_material_content(public_ref),
    max_new_per_run integer NOT NULL DEFAULT 100 CHECK(max_new_per_run BETWEEN 1 AND 100),
    total_run_limit integer CHECK(total_run_limit > 0),
    enabled boolean NOT NULL DEFAULT false
);

CREATE TABLE insights_comment_plan (
    plan_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    platform text NOT NULL DEFAULT 'xhs' CHECK (platform='xhs'),
    content_public_ref uuid NOT NULL UNIQUE REFERENCES linggan_material_content(public_ref),
    domain_refs uuid[] NOT NULL,
    execution_domain_ref uuid REFERENCES observation_domain,
    status text NOT NULL CHECK (status IN ('scheduled','blocked','queued','running','satisfied',
                                          'exhausted','partial','retry_wait','failed','cancelled')),
    trigger_kind text NOT NULL,
    signal_ref uuid NOT NULL,
    observed_at timestamptz,
    first_seen_at timestamptz NOT NULL,
    observed_total bigint,
    detail_total bigint,
    discovery_total bigint,
    independent_comments bigint NOT NULL,
    sample_before bigint NOT NULL,
    hook_before bigint NOT NULL,
    before_evaluation_ref uuid NOT NULL REFERENCES insights_semantic_evaluation,
    priority integer NOT NULL,
    target_new_count integer NOT NULL CHECK (target_new_count BETWEEN 1 AND 1000),
    due_at timestamptz NOT NULL,
    next_attempt_at timestamptz,
    blocked_reason text,
    retry_count integer NOT NULL DEFAULT 0,
    last_checked_at timestamptz,
    collection_run_ref uuid REFERENCES collection_run,
    first_collected_count bigint,
    updated_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX insights_plan_due ON insights_comment_plan (status, next_attempt_at, priority, due_at);
CREATE INDEX insights_plan_scope ON insights_comment_plan USING gin(domain_refs);

CREATE TABLE insights_comment_plan_attempt (
    attempt_ref uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    plan_ref uuid NOT NULL REFERENCES insights_comment_plan,
    collection_run_ref uuid NOT NULL REFERENCES collection_run,
    station_ref uuid REFERENCES execution_station,
    reused boolean NOT NULL,
    trigger_kind text NOT NULL,
    signal_ref uuid NOT NULL,
    target_new_count integer NOT NULL,
    baseline_ids text[] NOT NULL,
    last_checked_at timestamptz,
    started_at timestamptz NOT NULL DEFAULT scope_001_now(),
    ended_at timestamptz,
    stop_reason text,
    receipt_refs uuid[],
    submitted_count bigint,
    accepted_count bigint,
    duplicate_count bigint,
    first_collected_count bigint,
    newly_published_count bigint,
    unknown_time_count bigint,
    revised_count bigint,
    sample_before bigint NOT NULL,
    hook_before bigint NOT NULL,
    sample_after bigint,
    hook_after bigint,
    before_evaluation_ref uuid NOT NULL REFERENCES insights_semantic_evaluation,
    after_evaluation_ref uuid REFERENCES insights_semantic_evaluation,
    changed_fields text[],
    UNIQUE (plan_ref, collection_run_ref)
);
CREATE UNIQUE INDEX insights_active_attempt ON insights_comment_plan_attempt(plan_ref) WHERE ended_at IS NULL;
CREATE INDEX insights_attempt_run ON insights_comment_plan_attempt(collection_run_ref);
CREATE INDEX insights_attempt_station ON insights_comment_plan_attempt(station_ref, started_at);

-- Re-read the original grant, current ownership, role and domain before each
-- additional segment and at dispatch/probe. No stale profile can grant access.
CREATE VIEW collection_comment_active_grant AS
SELECT s.domain_ref,s.station_ref,s.daily_run_limit,s.authorization_ref,s.only_content_ref,s.max_new_per_run,s.total_run_limit
FROM collection_comment_schedule s
JOIN collection_acquisition_authorization a USING(authorization_ref)
JOIN observation_domain d USING(domain_ref)
WHERE s.enabled AND d.status='active' AND a.platform='xhs' AND a.target_kind='keyword'
  AND a.lane='deep_archive' AND a.purpose='insights_comments:' || s.domain_ref::text
  AND a.revoked_at IS NULL AND a.expires_at>scope_001_now()
  AND 'material_deepening'=ANY(a.allowed_task_templates)
  AND 'batch'=ANY(a.allowed_dispatch_lanes) AND a.max_work_units>=1;

CREATE FUNCTION collection_comment_run_allowed(p_run uuid,p_installation uuid)
RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT EXISTS (
   SELECT 1 FROM collection_run r
   JOIN collection_run_work w USING(run_ref)
   JOIN collection_comment_active_grant g USING(domain_ref,authorization_ref)
   JOIN insights_comment_plan_attempt t ON t.collection_run_ref=r.run_ref AND t.ended_at IS NULL
     AND NOT t.reused AND t.station_ref=g.station_ref
   JOIN insights_external_scope e ON e.content_public_ref=w.content_public_ref AND e.domain_ref=r.domain_ref
   JOIN observation_domain_target u ON u.target_ref=r.execution_target_ref AND u.domain_ref=r.domain_ref AND u.role=e.role
   WHERE r.run_ref=p_run AND r.control_intent='running' AND r.phase='materials'
     AND (g.only_content_ref IS NULL OR g.only_content_ref=w.content_public_ref)
     AND r.comment_target<=g.max_new_per_run
     AND (p_installation IS NULL OR EXISTS (
       SELECT 1 FROM plugin_installation i WHERE i.installation_ref=p_installation
         AND i.station_ref=g.station_ref AND i.superseded_at IS NULL))
 )
$$;

ALTER TABLE collection_observation_target DROP CONSTRAINT collection_observation_target_source_check;
ALTER TABLE collection_observation_target ADD CONSTRAINT collection_observation_target_source_check
 CHECK(source IN ('manual','plugin_push') OR (source='scheduled' AND purpose_kind='single_run'));
