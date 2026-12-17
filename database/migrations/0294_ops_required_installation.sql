-- Optional routing for one authorized Douyin publication. Existing orders stay shared.
ALTER TABLE collection_acquisition_authorization
    ADD COLUMN required_installation_ref uuid REFERENCES plugin_installation(installation_ref),
    ADD CONSTRAINT ops_single_installation_scope CHECK (
        required_installation_ref IS NULL OR (
            platform='douyin' AND purpose ~ '^ops_publication_sync:[0-9a-f-]{36}$'
            AND max_targets IS NOT DISTINCT FROM 1 AND max_works_per_target IS NOT DISTINCT FROM 1
            AND max_work_units=1
        )
    );
