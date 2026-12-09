ALTER TABLE collection_observation_target
    DROP CONSTRAINT collection_observation_target_purpose_kind_check,
    ADD CONSTRAINT collection_observation_target_purpose_kind_check
        CHECK (purpose_kind IN ('long_term', 'research_round', 'single_run', 'ops_publication_sync'));

-- The work orders still refer to the same targets. Only reclassify targets whose
-- history shows that they were created for an exact publication and never enrolled.
UPDATE collection_observation_target target
   SET purpose_kind = 'ops_publication_sync'
 WHERE target.purpose_kind = 'long_term'
   AND target.lifecycle_state = 'pending_decision'
   AND NOT target.monitoring_enabled
   AND EXISTS (
       SELECT 1 FROM collection_observation_target_transition transition
        WHERE transition.target_ref = target.target_ref
          AND transition.from_state IS NULL
          AND transition.reason_code = 'ops_publication_sync_control_target'
   )
   AND NOT EXISTS (
       SELECT 1 FROM collection_observation_target_transition transition
        WHERE transition.target_ref = target.target_ref
          AND transition.reason_code <> 'ops_publication_sync_control_target'
   )
   AND NOT EXISTS (
       SELECT 1 FROM collection_monitor_rule rule WHERE rule.target_ref = target.target_ref
   )
   AND NOT EXISTS (
       SELECT 1 FROM collection_acquisition_request request
        WHERE request.target_ref = target.target_ref AND request.purpose <> 'ops_publication_sync'
   )
   AND NOT EXISTS (
       SELECT 1 FROM observation_domain_target relation
        WHERE relation.target_ref = target.target_ref
          AND (
              relation.updated_at <> relation.created_at
              OR (relation.created_at <= (
                  SELECT min(request.requested_at) FROM collection_acquisition_request request
                   WHERE request.target_ref = relation.target_ref AND request.domain_ref = relation.domain_ref
                     AND request.purpose = 'ops_publication_sync'
              )) IS NOT TRUE
          )
   );

CREATE OR REPLACE FUNCTION topic_map_temporary_target_no_monitor() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.purpose_kind IN ('research_round', 'single_run', 'ops_publication_sync')
       AND (NEW.monitoring_enabled OR NEW.lifecycle_state = 'monitoring') THEN
        RAISE EXCEPTION 'temporary execution targets cannot be monitored' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION topic_map_temporary_target_no_rule() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM collection_observation_target
                WHERE target_ref = NEW.target_ref
                  AND purpose_kind IN ('research_round', 'single_run', 'ops_publication_sync')) THEN
        RAISE EXCEPTION 'temporary execution targets cannot have monitoring rules' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END $$;

ALTER TABLE linggan_ops_imported_account_device_change
    ADD COLUMN profile_changed boolean NOT NULL DEFAULT false,
    ADD COLUMN previous_profile_url text,
    ADD COLUMN profile_url text,
    ADD CONSTRAINT ops_imported_profile_change_fields
        CHECK (profile_changed OR (previous_profile_url IS NULL AND profile_url IS NULL));

CREATE VIEW linggan_ops_imported_account_profile_current AS
SELECT DISTINCT ON (account_ref) account_ref, version, profile_url
  FROM linggan_ops_imported_account_device_change
 WHERE profile_changed
 ORDER BY account_ref, version DESC;
