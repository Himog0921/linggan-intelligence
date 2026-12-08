-- A2 can verify unchanged content without republishing its generation or timestamp.
CREATE TABLE linggan_opportunity_v2_snapshot_validation (
    domain_ref uuid PRIMARY KEY REFERENCES observation_domain(domain_ref),
    snapshot_ref uuid,
    verified_at timestamptz,
    source_signature text,
    projection_pending boolean NOT NULL,
    CHECK ((snapshot_ref IS NULL) = (verified_at IS NULL)),
    CHECK ((snapshot_ref IS NULL) = (source_signature IS NULL)),
    CHECK (projection_pending OR verified_at IS NOT NULL)
);

-- A3 uses this same evidence watermark to notice results committed since validation.
CREATE VIEW linggan_opportunity_v2_current_problem AS
SELECT c.problem_ref, c.domain_ref, d.label
FROM linggan_comment_problem_current c
JOIN linggan_comment_problem_definition d USING (definition_ref)
WHERE c.state = 'formal' AND d.origin_invocation_ref IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source w WHERE w.problem_ref = c.problem_ref);

CREATE FUNCTION linggan_opportunity_v2_source_signature(target_domain uuid)
RETURNS text LANGUAGE sql STABLE AS $$
    SELECT encode(sha256(convert_to(jsonb_build_array(
        (SELECT jsonb_agg(jsonb_build_array(s.problem_ref, s.request_ref, s.signal_ordinal)
                          ORDER BY s.problem_ref, s.request_ref, s.signal_ordinal)
         FROM linggan_comment_problem_support s WHERE s.domain_ref = target_domain),
        (SELECT jsonb_agg(w.problem_ref ORDER BY w.problem_ref)
         FROM linggan_comment_problem_withdrawn_source w
         JOIN linggan_comment_problem_definition d USING (definition_ref)
         WHERE d.domain_ref = target_domain)
    )::text, 'UTF8')), 'hex')
$$;

-- The committed batch is the weekly receipt, including quota zero and all-ineligible weeks.
-- Its generation remains auditable after the current snapshot is replaced.
CREATE TABLE linggan_opportunity_v2_selection_week (
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    week date NOT NULL CHECK (isfinite(week) AND extract(isodow FROM week) = 1),
    snapshot_ref uuid NOT NULL,
    policy_version text NOT NULL,
    quota integer NOT NULL CHECK (quota >= 0),
    picked_at timestamptz NOT NULL,
    report jsonb NOT NULL CHECK (jsonb_typeof(report) = 'object'),
    PRIMARY KEY (domain_ref, week)
);
CREATE TRIGGER opportunity_v2_selection_week_immutable
    BEFORE UPDATE OR DELETE ON linggan_opportunity_v2_selection_week
    FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE TRIGGER opportunity_v2_selection_week_no_truncate
    BEFORE TRUNCATE ON linggan_opportunity_v2_selection_week
    FOR EACH STATEMENT EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
