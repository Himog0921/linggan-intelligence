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
BEGIN RAISE EXCEPTION 'automation_readiness_append_only'; END $$;
CREATE TRIGGER automation_readiness_transition_immutable
 BEFORE UPDATE OR DELETE ON linggan_automation_readiness_transition
 FOR EACH ROW EXECUTE FUNCTION linggan_automation_readiness_forbid_mutation();
-- Delivery of an alert transition through a local channel. One row per attempt; a sent row
-- closes the episode, a failed one leaves it pending so a later evaluation retries it.
-- Rows are appended only, so restarts and a second evaluator read the same delivery state.
CREATE TABLE linggan_automation_readiness_notification (
 notification_ref bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
 transition_ref bigint NOT NULL REFERENCES linggan_automation_readiness_transition,
 channel text NOT NULL CHECK(channel='macos_user_notification'),
 outcome text NOT NULL CHECK(outcome IN ('sent','failed')),
 failure_reason text CHECK(failure_reason ~ '^[a-z][a-z0-9_]{0,63}$'),
 evaluator text NOT NULL CHECK(evaluator ~ '^[a-z][a-z0-9_]{0,63}$'),
 recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 CHECK((outcome='failed')=(failure_reason IS NOT NULL))
);
CREATE UNIQUE INDEX linggan_automation_readiness_notification_sent
 ON linggan_automation_readiness_notification(transition_ref) WHERE outcome='sent';
CREATE FUNCTION linggan_automation_readiness_guard_notification() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF NOT EXISTS(SELECT 1 FROM linggan_automation_readiness_transition
   WHERE transition_ref=NEW.transition_ref AND to_state='alert') THEN
  RAISE EXCEPTION 'automation_readiness_notification_requires_alert';
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER automation_readiness_notification_alert_only
 BEFORE INSERT ON linggan_automation_readiness_notification
 FOR EACH ROW EXECUTE FUNCTION linggan_automation_readiness_guard_notification();
CREATE TRIGGER automation_readiness_notification_immutable
 BEFORE UPDATE OR DELETE ON linggan_automation_readiness_notification
 FOR EACH ROW EXECUTE FUNCTION linggan_automation_readiness_forbid_mutation();

-- Bounded reads for the readiness signals over large existing tables.
CREATE INDEX linggan_ai_batch_item_control_failure_finished
 ON linggan_ai_batch_item_control(failure_code,finished_at) WHERE failure_code IS NOT NULL;
CREATE INDEX linggan_runtime_capture_package_accepted_at
 ON linggan_runtime_capture_package(accepted_at);
