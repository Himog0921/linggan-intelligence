-- Current pagination inputs are published in the same transaction as the demand snapshot.
-- No comment body, commenter alias, identity or hash is copied into these tables.
CREATE TABLE linggan_opportunity_v2_page_generation (
    domain_ref uuid PRIMARY KEY REFERENCES observation_domain(domain_ref),
    snapshot_ref uuid NOT NULL,
    computed_at timestamptz NOT NULL
);

CREATE TABLE linggan_opportunity_v2_page_comment (
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    problem_ref uuid NOT NULL REFERENCES linggan_comment_problem_definition(problem_ref),
    content_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
    comment_external_id text NOT NULL,
    source_material_ref uuid NOT NULL REFERENCES linggan_material_comment(material_ref),
    snapshot_ref uuid NOT NULL,
    commented_at timestamptz,
    time_basis text CHECK (time_basis IN ('platform', 'first_observed')),
    likes bigint CHECK (likes >= 0),
    is_recent boolean NOT NULL,
    PRIMARY KEY (problem_ref, content_ref, comment_external_id)
);
CREATE INDEX opportunity_v2_page_comment_domain ON linggan_opportunity_v2_page_comment(domain_ref);

CREATE TABLE linggan_opportunity_v2_page_work (
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    problem_ref uuid NOT NULL REFERENCES linggan_comment_problem_definition(problem_ref),
    content_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
    snapshot_ref uuid NOT NULL,
    creator_id text NOT NULL CHECK (btrim(creator_id) <> ''),
    mentioners bigint CHECK (mentioners >= 0),
    PRIMARY KEY (problem_ref, content_ref)
);
CREATE INDEX opportunity_v2_page_work_domain ON linggan_opportunity_v2_page_work(domain_ref);
