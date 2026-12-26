-- The private working document precedes the existing shared creation work.
CREATE TABLE insights_personal_writing_plan (
    plan_ref uuid PRIMARY KEY,
    owner_member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    title text NOT NULL CHECK (char_length(title) <= 200),
    document jsonb NOT NULL CHECK (jsonb_typeof(document) = 'object'),
    created_at timestamptz NOT NULL DEFAULT scope_001_now(),
    updated_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX insights_personal_writing_plan_list
    ON insights_personal_writing_plan (owner_member_ref, domain_ref, updated_at DESC, plan_ref DESC);
