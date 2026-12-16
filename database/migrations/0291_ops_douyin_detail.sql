-- Enable only the exact Operations publication scope. No authorizations,
-- account bindings or work orders are created by this migration.
ALTER TABLE linggan_ops_publication_execution_locator
  DROP CONSTRAINT linggan_ops_publication_execution_locator_platform_check,
  DROP CONSTRAINT linggan_ops_publication_execution_loc_expected_content_id_check,
  DROP CONSTRAINT linggan_ops_publication_execution_locato_validation_state_check,
  ADD CONSTRAINT ops_locator_platform_identity CHECK (
    (platform='xhs' AND expected_content_id ~ '^[0-9a-f]{24}$'
      AND validation_state='accepted_xhs_signed_locator') OR
    (platform='douyin' AND expected_content_id ~ '^[0-9]{15,22}$'
      AND validation_state='accepted_douyin_detail'
      AND locator_url IN ('https://www.douyin.com/video/' || expected_content_id,
                          'https://www.douyin.com/note/' || expected_content_id))
  );

ALTER TABLE collection_observation_target
  DROP CONSTRAINT collection_observation_target_platform_check,
  ADD CONSTRAINT collection_observation_target_platform_check CHECK (
    platform='xhs' OR (platform='douyin' AND target_kind='creator' AND purpose_kind='ops_publication_sync')
  );
ALTER TABLE collection_acquisition_authorization
  DROP CONSTRAINT collection_acquisition_authorization_platform_check,
  ADD CONSTRAINT collection_acquisition_authorization_platform_check CHECK (
    platform='xhs' OR (platform='douyin' AND target_kind='creator' AND lane='deep_archive'
      AND allowed_task_templates=ARRAY['ops_publication_sync']::text[]
      AND allowed_dispatch_lanes=ARRAY['batch']::text[])
  );
ALTER TABLE collection_risk_pause
  DROP CONSTRAINT collection_risk_pause_platform_check,
  ADD CONSTRAINT collection_risk_pause_platform_check CHECK (platform IS NULL OR platform IN ('xhs','douyin'));
INSERT INTO collection_platform_dispatch_policy(platform, concurrent_cap)
  VALUES ('douyin',1) ON CONFLICT(platform) DO NOTHING;
