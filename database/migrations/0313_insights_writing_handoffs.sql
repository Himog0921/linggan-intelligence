-- An operator can deliver several variations from a private plan. Each resulting
-- work has at most one origin. Do not duplicate manuscript text or evidence.
CREATE TABLE insights_writing_handoff (
    work_ref uuid PRIMARY KEY REFERENCES linggan_creation_work(work_ref),
    plan_ref uuid NOT NULL REFERENCES insights_personal_writing_plan(plan_ref),
    plan_revision integer NOT NULL CHECK (plan_revision > 0),
    owner_member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    created_at timestamptz NOT NULL DEFAULT scope_001_now()
);
CREATE INDEX insights_writing_handoff_owner
    ON insights_writing_handoff (owner_member_ref, domain_ref, created_at DESC, work_ref DESC);
