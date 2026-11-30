-- Unattended-pipeline readiness: an append-only record of each signal's state changes.
-- The signals themselves are read-only evaluations over existing tables; only a change of
-- state is written here. `unknown` is its own state: an unreadable source never becomes `ok`.
-- `signal_revision` is the per-signal sequence. Two evaluators serialise on one advisory
-- lock, and the unique key makes a lost race fail instead of writing the change twice.
CREATE TABLE linggan_automation_readiness_transition (
 transition_ref bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
 signal_key text NOT NULL CHECK(signal_key ~ '^[a-z][a-z0-9_]{0,63}$'),
 signal_revision bigint NOT NULL CHECK(signal_revision>0),
 from_state text CHECK(from_state IN ('ok','warn','alert','unknown')),
 to_state text NOT NULL CHECK(to_state IN ('ok','warn','alert','unknown')),
 summary text NOT NULL CHECK(char_length(btrim(summary)) BETWEEN 1 AND 500),
 evidence jsonb NOT NULL CHECK(jsonb_typeof(evidence)='object' AND octet_length(evidence::text)<=16384),
 evaluator text NOT NULL CHECK(evaluator ~ '^[a-z][a-z0-9_]{0,63}$'),
 observed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 UNIQUE(signal_key,signal_revision),
 CHECK((signal_revision=1)=(from_state IS NULL)),
 CHECK(from_state IS DISTINCT FROM to_state)
);
CREATE INDEX linggan_automation_readiness_transition_recent
 ON linggan_automation_readiness_transition(observed_at DESC,transition_ref DESC);
CREATE FUNCTION linggan_automation_readiness_forbid_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'automation_readiness_transition_append_only'; END $$;
CREATE TRIGGER automation_readiness_transition_immutable
 BEFORE UPDATE OR DELETE ON linggan_automation_readiness_transition
 FOR EACH ROW EXECUTE FUNCTION linggan_automation_readiness_forbid_mutation();
