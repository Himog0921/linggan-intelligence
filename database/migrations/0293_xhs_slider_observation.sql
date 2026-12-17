-- A manually observed slider has no dispatch task or lease. Keep the original
-- claim requirements for every other signal and retain all historical rows.
ALTER TABLE collection_installation_risk_signal
    ALTER COLUMN task_id DROP NOT NULL,
    ALTER COLUMN lease_ref DROP NOT NULL,
    ADD CONSTRAINT collection_installation_risk_signal_origin_check CHECK (
        (task_id IS NOT NULL AND lease_ref IS NOT NULL)
        OR (task_id IS NULL AND lease_ref IS NULL AND detail_page_session_ref IS NULL
            AND detector_version = 'xhs-slider.v1')
    );

COMMENT ON TABLE collection_installation_risk_signal IS
    'Claimed detail interstitials and explicit XHS sliders from authenticated installations. No page content is retained.';
