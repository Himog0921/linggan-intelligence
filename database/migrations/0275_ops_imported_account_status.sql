ALTER TABLE linggan_ops_native_write_request
    DROP CONSTRAINT linggan_ops_native_write_request_command_kind_check,
    ADD CONSTRAINT linggan_ops_native_write_request_command_kind_check CHECK (command_kind IN (
        'account_create', 'account_update', 'account_archive', 'account_restore', 'account_device_update', 'account_status_update',
        'account_responsibility_transfer',
        'publication_create', 'publication_update', 'publication_revoke', 'publication_restore',
        'publication_locator_record', 'view_report_record', 'cover_click_rate_record', 'daily_report_record'
    ));

CREATE TABLE linggan_ops_imported_account_status_change (
    account_ref uuid NOT NULL REFERENCES linggan_ops_account(account_ref),
    version bigint NOT NULL CHECK (version >= 2),
    previous_status text,
    status text NOT NULL CHECK (status IN ('active', 'warming', 'paused')),
    request_ref uuid NOT NULL UNIQUE REFERENCES linggan_ops_native_write_request(request_ref),
    PRIMARY KEY (account_ref, version)
);

CREATE TRIGGER linggan_ops_imported_account_status_change_is_append_only
    BEFORE UPDATE OR DELETE ON linggan_ops_imported_account_status_change
    FOR EACH ROW EXECUTE FUNCTION linggan_ops_forbid_mutation();

CREATE VIEW linggan_ops_imported_account_status_current AS
    SELECT DISTINCT ON (account_ref) account_ref, version, status
    FROM linggan_ops_imported_account_status_change
    ORDER BY account_ref, version DESC;
