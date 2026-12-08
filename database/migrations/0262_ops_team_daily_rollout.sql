ALTER TABLE linggan_ops_member
    ADD COLUMN ops_test_member boolean NOT NULL DEFAULT false,
    ADD COLUMN return_cards_only boolean NOT NULL DEFAULT false;

ALTER TABLE linggan_ops_daily_report
    ADD COLUMN return_cards_count integer CHECK (return_cards_count >= 0),
    ADD CONSTRAINT linggan_ops_daily_return_cards_native CHECK (source_system='linggan_native' OR return_cards_count IS NULL);
ALTER TABLE linggan_ops_daily_report_revision
    ADD COLUMN return_cards_count integer CHECK (return_cards_count >= 0);

ALTER TABLE linggan_ops_native_write_request
    DROP CONSTRAINT linggan_ops_native_write_request_command_kind_check,
    ADD CONSTRAINT linggan_ops_native_write_request_command_kind_check CHECK (command_kind IN (
        'account_create', 'account_update', 'account_archive', 'account_restore', 'account_device_update',
        'account_responsibility_transfer',
        'publication_create', 'publication_update', 'publication_revoke', 'publication_restore',
        'publication_locator_record', 'view_report_record', 'cover_click_rate_record', 'daily_report_record'
    ));

CREATE TABLE linggan_ops_imported_account_device_change (
    account_ref uuid NOT NULL REFERENCES linggan_ops_account(account_ref),
    version bigint NOT NULL CHECK (version > 0),
    previous_device_code text,
    device_code text CHECK (length(btrim(device_code)) BETWEEN 1 AND 512),
    request_ref uuid NOT NULL UNIQUE REFERENCES linggan_ops_native_write_request(request_ref),
    PRIMARY KEY (account_ref, version)
);

CREATE TRIGGER linggan_ops_imported_account_device_change_is_append_only
    BEFORE UPDATE OR DELETE ON linggan_ops_imported_account_device_change
    FOR EACH ROW EXECUTE FUNCTION linggan_ops_forbid_mutation();
