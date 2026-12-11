-- WP-2B: Unified multi-source topic pool tables (manual seeds, per-domain versioned policy,
-- and materialized multi-source candidate pool refreshed atomically per domain).

-- Admin-injected manual topic seeds. Append-only; withdrawal is recorded in a companion table.
CREATE TABLE linggan_topic_pool_manual_seed (
    seed_ref uuid PRIMARY KEY,
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    title text NOT NULL CHECK (char_length(btrim(title)) BETWEEN 1 AND 200),
    angle text CHECK (angle IS NULL OR char_length(btrim(angle)) BETWEEN 1 AND 500),
    reference_url text CHECK (reference_url IS NULL OR char_length(btrim(reference_url)) BETWEEN 1 AND 2048),
    note text CHECK (note IS NULL OR char_length(btrim(note)) BETWEEN 1 AND 1000),
    priority_week date CHECK (
        priority_week IS NULL OR (isfinite(priority_week) AND extract(isodow FROM priority_week) = 1)
    ),
    created_by_member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    created_at timestamptz NOT NULL DEFAULT scope_001_now()
);

CREATE INDEX topic_pool_manual_seed_domain_idx
    ON linggan_topic_pool_manual_seed (domain_ref, priority_week NULLS LAST, created_at, seed_ref);

CREATE TRIGGER topic_pool_manual_seed_immutable
    BEFORE UPDATE OR DELETE ON linggan_topic_pool_manual_seed
    FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE TRIGGER topic_pool_manual_seed_no_truncate
    BEFORE TRUNCATE ON linggan_topic_pool_manual_seed
    FOR EACH STATEMENT EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

CREATE TABLE linggan_topic_pool_manual_seed_withdrawal (
    seed_ref uuid PRIMARY KEY REFERENCES linggan_topic_pool_manual_seed(seed_ref),
    withdrawn_by_member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    withdrawn_at timestamptz NOT NULL DEFAULT scope_001_now(),
    reason text CHECK (reason IS NULL OR char_length(btrim(reason)) BETWEEN 1 AND 500)
);

CREATE TRIGGER topic_pool_manual_seed_withdrawal_immutable
    BEFORE UPDATE OR DELETE ON linggan_topic_pool_manual_seed_withdrawal
    FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE TRIGGER topic_pool_manual_seed_withdrawal_no_truncate
    BEFORE TRUNCATE ON linggan_topic_pool_manual_seed_withdrawal
    FOR EACH STATEMENT EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

-- Per-domain versioned topic pool selection policy (append-only; highest version is active).
-- When a domain has no row, runtime defaults apply (20/week, 50/30/20, >=5000 views, >=200 likes, 4w cooldown).
CREATE TABLE linggan_topic_pool_policy (
    policy_ref uuid PRIMARY KEY,
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    version integer NOT NULL CHECK (version > 0),
    weekly_quota integer NOT NULL CHECK (weekly_quota BETWEEN 1 AND 100),
    own_hit_pct integer NOT NULL CHECK (own_hit_pct BETWEEN 0 AND 100),
    external_hit_pct integer NOT NULL CHECK (external_hit_pct BETWEEN 0 AND 100),
    comment_problem_pct integer NOT NULL CHECK (comment_problem_pct BETWEEN 0 AND 100),
    own_hit_min_views bigint NOT NULL CHECK (own_hit_min_views >= 0),
    external_hit_min_likes bigint NOT NULL CHECK (external_hit_min_likes >= 0),
    cooldown_weeks integer NOT NULL CHECK (cooldown_weeks BETWEEN 1 AND 52),
    fallback_order text[] NOT NULL,
    updated_by_member_ref uuid REFERENCES linggan_ops_member(member_ref),
    created_at timestamptz NOT NULL DEFAULT scope_001_now(),
    UNIQUE (domain_ref, version),
    CONSTRAINT topic_pool_policy_pct_sum CHECK (
        own_hit_pct + external_hit_pct + comment_problem_pct = 100
    ),
    CONSTRAINT topic_pool_policy_fallback_order CHECK (
        array_ndims(fallback_order) = 1
        AND cardinality(fallback_order) = 3
        AND fallback_order @> ARRAY['own_hit', 'external_hit', 'comment_problem']::text[]
        AND fallback_order <@ ARRAY['own_hit', 'external_hit', 'comment_problem']::text[]
        AND array_position(fallback_order, NULL) IS NULL
    )
);

CREATE INDEX topic_pool_policy_domain_latest_idx
    ON linggan_topic_pool_policy (domain_ref, version DESC);

CREATE TRIGGER topic_pool_policy_immutable
    BEFORE UPDATE OR DELETE ON linggan_topic_pool_policy
    FOR EACH ROW EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();
CREATE TRIGGER topic_pool_policy_no_truncate
    BEFORE TRUNCATE ON linggan_topic_pool_policy
    FOR EACH STATEMENT EXECUTE FUNCTION linggan_plugin_runtime_forbid_mutation();

-- Materialized multi-source candidate pool refreshed atomically per domain.
-- Comment problem labels are revocable comment evidence and are never copied into this table.
CREATE TABLE linggan_topic_pool_candidate (
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    source_kind text NOT NULL CHECK (
        source_kind IN ('own_hit', 'external_hit', 'comment_problem', 'manual_seed')
    ),
    source_ref uuid NOT NULL,
    snapshot_ref uuid NOT NULL,
    computed_at timestamptz NOT NULL,
    bucket_rank integer CHECK (bucket_rank > 0),
    display_title text CHECK (display_title IS NULL OR btrim(display_title) <> ''),
    summary text,
    eligible boolean NOT NULL,
    ineligible_reason text CHECK (
        ineligible_reason IS NULL
        OR ineligible_reason IN ('no_live_voice', 'below_threshold', 'no_readable_material')
    ),
    metrics jsonb NOT NULL CHECK (jsonb_typeof(metrics) = 'object'),
    PRIMARY KEY (domain_ref, source_kind, source_ref),
    CONSTRAINT topic_pool_candidate_no_comment_label CHECK (
        source_kind <> 'comment_problem' OR (display_title IS NULL AND summary IS NULL)
    ),
    CONSTRAINT topic_pool_candidate_eligibility CHECK (
        (eligible AND ineligible_reason IS NULL)
        OR (NOT eligible AND ineligible_reason IS NOT NULL)
    )
);

CREATE INDEX topic_pool_candidate_domain_bucket_idx
    ON linggan_topic_pool_candidate (domain_ref, source_kind, bucket_rank NULLS LAST, source_ref);

CREATE TABLE linggan_topic_pool_candidate_generation (
    domain_ref uuid PRIMARY KEY REFERENCES observation_domain(domain_ref),
    snapshot_ref uuid NOT NULL,
    computed_at timestamptz NOT NULL,
    counts jsonb NOT NULL CHECK (jsonb_typeof(counts) = 'object')
);

-- Fast O(1) lookup for content-level retirement status during external_hit reads and refresh.
CREATE INDEX IF NOT EXISTS collection_material_retirement_content_idx
    ON collection_material_retirement (content_public_ref, decided_at DESC);
