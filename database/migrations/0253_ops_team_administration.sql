-- OPS-TEAM-ADMIN-002: administrator-issued password resets, audited role changes and
-- idempotent group creation for the internal Operations team.
--
-- Raw reset tokens are still never stored.  Issuer attribution is nullable only because rows
-- written before this migration did not record it; every new reset names its administrator.

ALTER TABLE linggan_ops_password_reset
    ADD COLUMN issued_by_member_ref uuid REFERENCES linggan_ops_member(member_ref);

-- At most one usable reset link per member.  Issuing a new one supersedes the old one.
-- No product path wrote resets before this migration; still, keep only the newest pending row
-- per member so the index can be created on any existing database.
UPDATE linggan_ops_password_reset reset
   SET revoked_at = scope_001_now(), revoked_reason = 'superseded'
 WHERE reset.consumed_at IS NULL AND reset.revoked_at IS NULL
   AND EXISTS (
       SELECT 1 FROM linggan_ops_password_reset newer
        WHERE newer.member_ref = reset.member_ref
          AND newer.consumed_at IS NULL AND newer.revoked_at IS NULL
          AND (newer.issued_at, newer.reset_ref) > (reset.issued_at, reset.reset_ref));

CREATE UNIQUE INDEX linggan_ops_password_reset_one_pending_per_member_idx
    ON linggan_ops_password_reset (member_ref)
    WHERE consumed_at IS NULL AND revoked_at IS NULL;

-- A role is an authorization fact.  Every change keeps its actor, reason and resulting member
-- version; the member row only carries the current value.
CREATE TABLE linggan_ops_member_role_change (
    change_ref uuid PRIMARY KEY,
    member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    previous_role text NOT NULL CHECK (previous_role IN ('admin', 'lead', 'operator')),
    next_role text NOT NULL CHECK (next_role IN ('admin', 'lead', 'operator')),
    changed_by_member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    reason text NOT NULL CHECK (length(btrim(reason)) BETWEEN 1 AND 1000),
    request_ref uuid NOT NULL UNIQUE,
    resulting_version bigint NOT NULL CHECK (resulting_version > 0),
    occurred_at timestamptz NOT NULL DEFAULT scope_001_now(),
    CONSTRAINT linggan_ops_member_role_change_differs_check CHECK (previous_role <> next_role),
    CONSTRAINT linggan_ops_member_role_change_not_self_check CHECK (member_ref <> changed_by_member_ref)
);

CREATE INDEX linggan_ops_member_role_change_member_idx
    ON linggan_ops_member_role_change (member_ref, occurred_at DESC, change_ref DESC);

CREATE TRIGGER linggan_ops_member_role_change_is_append_only
    BEFORE UPDATE OR DELETE ON linggan_ops_member_role_change
    FOR EACH ROW EXECUTE FUNCTION linggan_ops_forbid_mutation();

-- Group creation from the team page replays by request identity instead of guessing by name.
ALTER TABLE linggan_ops_group
    ADD COLUMN create_request_ref uuid UNIQUE;

COMMENT ON TABLE linggan_ops_member_role_change IS
    'Append-only administrator role decisions. Administrators cannot change their own role, so the acting administrator always remains.';
COMMENT ON COLUMN linggan_ops_password_reset.issued_by_member_ref IS
    'Administrator who generated the one-hour reset link; NULL only for rows that predate attribution.';

-- Record the original result even when a command does not change access. A retry must
-- never apply the old request against a newer membership or role.
CREATE TABLE linggan_ops_member_access_receipt (
    request_ref uuid PRIMARY KEY,
    member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    actor_member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    request_payload jsonb NOT NULL,
    result jsonb NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now()
);

CREATE TRIGGER linggan_ops_member_access_receipt_is_append_only
    BEFORE UPDATE OR DELETE ON linggan_ops_member_access_receipt
    FOR EACH ROW EXECUTE FUNCTION linggan_ops_forbid_mutation();
