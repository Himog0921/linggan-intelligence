ALTER TABLE plugin_installation ADD COLUMN public_paired_at timestamptz;
CREATE UNIQUE INDEX plugin_installation_public_key_unique
    ON plugin_installation(install_key) WHERE public_paired_at IS NOT NULL;

CREATE TABLE execution_station_pairing_code (
    station_ref uuid PRIMARY KEY REFERENCES execution_station(station_ref),
    code_hash text NOT NULL UNIQUE CHECK (code_hash ~ '^[0-9a-f]{64}$'),
    issued_by uuid NOT NULL,
    issued_at timestamptz NOT NULL DEFAULT scope_001_now(),
    expires_at timestamptz NOT NULL,
    consumed_by uuid REFERENCES plugin_installation(installation_ref),
    CHECK (expires_at > issued_at)
);

ALTER TABLE linggan_media_upload_session
    ADD COLUMN browser_installation_ref uuid REFERENCES plugin_installation(installation_ref),
    ADD COLUMN browser_work_ref uuid REFERENCES linggan_media_acquisition_work(work_ref),
    ADD COLUMN browser_claim_generation integer,
    ADD CONSTRAINT media_upload_browser_owner_complete CHECK (
        num_nonnulls(browser_installation_ref, browser_work_ref, browser_claim_generation) IN (0, 3)
    );
