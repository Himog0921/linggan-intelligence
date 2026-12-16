-- CLI approvals contain no bearer credentials. Redeeming requires the local verifier.
CREATE TABLE linggan_cli_approval (
    challenge bytea PRIMARY KEY CHECK (octet_length(challenge)=32),
    session_ref uuid NOT NULL REFERENCES linggan_ops_session(session_ref) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);

-- Research is independent of operations line management.
CREATE TABLE linggan_cli_research (
    grant_ref uuid PRIMARY KEY,
    member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref),
    granted_by uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    granted_at timestamptz NOT NULL DEFAULT scope_001_now(),
    revoked_by uuid REFERENCES linggan_ops_member(member_ref),
    revoked_at timestamptz,
    CHECK ((revoked_by IS NULL) = (revoked_at IS NULL))
);
CREATE UNIQUE INDEX linggan_cli_research_active ON linggan_cli_research(member_ref,domain_ref)
WHERE revoked_at IS NULL;
