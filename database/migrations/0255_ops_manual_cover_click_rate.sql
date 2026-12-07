ALTER TABLE linggan_ops_native_write_request
    DROP CONSTRAINT linggan_ops_native_write_request_command_kind_check,
    ADD CONSTRAINT linggan_ops_native_write_request_command_kind_check CHECK (command_kind IN (
        'account_create', 'account_update', 'account_archive', 'account_restore',
        'account_responsibility_transfer',
        'publication_create', 'publication_update', 'publication_revoke', 'publication_restore',
        'publication_locator_record', 'view_report_record', 'cover_click_rate_record', 'daily_report_record'
    ));

CREATE TABLE linggan_ops_cover_click_rate_report (
    report_sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    publication_ref uuid NOT NULL REFERENCES linggan_ops_publication(publication_ref),
    -- 1 basis point = 0.01%. NULL is an explicit clear.
    rate_bps integer CHECK (rate_bps BETWEEN 0 AND 10000),
    reported_by_member_ref uuid NOT NULL REFERENCES linggan_ops_member(member_ref),
    request_ref uuid NOT NULL UNIQUE REFERENCES linggan_ops_native_write_request(request_ref),
    recorded_at timestamptz NOT NULL DEFAULT scope_001_now()
);

CREATE INDEX linggan_ops_cover_click_rate_latest_idx
    ON linggan_ops_cover_click_rate_report (publication_ref, report_sequence DESC);

CREATE TRIGGER linggan_ops_cover_click_rate_report_is_append_only
    BEFORE UPDATE OR DELETE ON linggan_ops_cover_click_rate_report
    FOR EACH ROW EXECUTE FUNCTION linggan_ops_forbid_mutation();

CREATE FUNCTION linggan_ops_cover_click_rate_matches_request() RETURNS trigger
    LANGUAGE plpgsql
    AS $$ BEGIN
        IF NOT EXISTS (
            SELECT 1 FROM linggan_ops_native_write_request
            WHERE request_ref = NEW.request_ref
              AND command_kind = 'cover_click_rate_record'
              AND outcome = 'accepted'
              AND record_ref = NEW.publication_ref
              AND actor_member_ref = NEW.reported_by_member_ref
        ) THEN
            RAISE EXCEPTION 'cover click rate report must reference its accepted actor command receipt';
        END IF;
        RETURN NEW;
    END $$;

CREATE CONSTRAINT TRIGGER linggan_ops_cover_click_rate_matches_request
    AFTER INSERT ON linggan_ops_cover_click_rate_report
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION linggan_ops_cover_click_rate_matches_request();
