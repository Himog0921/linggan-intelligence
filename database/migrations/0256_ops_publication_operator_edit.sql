CREATE TABLE linggan_ops_publication_operator_change (
    publication_ref uuid NOT NULL REFERENCES linggan_ops_publication(publication_ref),
    version bigint NOT NULL CHECK (version > 0),
    request_ref uuid NOT NULL UNIQUE REFERENCES linggan_ops_native_write_request(request_ref),
    previous_registration jsonb NOT NULL,
    changes jsonb NOT NULL,
    field_overrides jsonb NOT NULL CHECK (jsonb_typeof(field_overrides) = 'object'),
    PRIMARY KEY (publication_ref, version)
);

CREATE TRIGGER linggan_ops_publication_operator_change_is_append_only
    BEFORE UPDATE OR DELETE ON linggan_ops_publication_operator_change
    FOR EACH ROW EXECUTE FUNCTION linggan_ops_forbid_mutation();

CREATE FUNCTION linggan_ops_publication_operator_change_matches_request() RETURNS trigger
    LANGUAGE plpgsql
    AS $$ BEGIN
        IF NOT EXISTS (
            SELECT 1 FROM linggan_ops_native_write_request
            WHERE request_ref = NEW.request_ref
              AND command_kind IN ('publication_update', 'publication_revoke', 'publication_restore')
              AND outcome = 'accepted'
              AND record_ref = NEW.publication_ref
              AND resulting_version = NEW.version
        ) THEN
            RAISE EXCEPTION 'publication operator change must reference its accepted command receipt';
        END IF;
        RETURN NEW;
    END $$;

CREATE CONSTRAINT TRIGGER linggan_ops_publication_operator_change_matches_request
    AFTER INSERT ON linggan_ops_publication_operator_change
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION linggan_ops_publication_operator_change_matches_request();

CREATE OR REPLACE FUNCTION linggan_ops_native_view_report_matches_request() RETURNS trigger
    LANGUAGE plpgsql
    AS $$ BEGIN
        IF NEW.source_kind = 'linggan_ops_manual' AND NOT EXISTS (
            SELECT 1 FROM linggan_ops_native_write_request
            WHERE request_ref = NEW.request_ref
              AND command_kind IN ('view_report_record', 'publication_update')
              AND outcome = 'accepted'
              AND record_ref = NEW.publication_ref
              AND actor_member_ref = NEW.reported_by_member_ref
        ) THEN
            RAISE EXCEPTION 'native view report must reference its accepted actor command receipt';
        END IF;
        RETURN NEW;
    END $$;

CREATE OR REPLACE FUNCTION linggan_ops_cover_click_rate_matches_request() RETURNS trigger
    LANGUAGE plpgsql
    AS $$ BEGIN
        IF NOT EXISTS (
            SELECT 1 FROM linggan_ops_native_write_request
            WHERE request_ref = NEW.request_ref
              AND command_kind IN ('cover_click_rate_record', 'publication_update')
              AND outcome = 'accepted'
              AND record_ref = NEW.publication_ref
              AND actor_member_ref = NEW.reported_by_member_ref
        ) THEN
            RAISE EXCEPTION 'cover click rate report must reference its accepted actor command receipt';
        END IF;
        RETURN NEW;
    END $$;

CREATE VIEW linggan_ops_publication_operator_current AS
SELECT DISTINCT ON (publication_ref) publication_ref, version, field_overrides
FROM linggan_ops_publication_operator_change
ORDER BY publication_ref, version DESC;

CREATE FUNCTION linggan_ops_lens_queue_operator_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO linggan_ops_lens_refresh(publication_ref,label_pending)
    SELECT p.publication_ref, (NEW.changes->'fields') ? 'title'
      FROM linggan_ops_publication p
     WHERE p.publication_ref=NEW.publication_ref AND p.platform='xhs'
       AND p.source_system='linggan_native' AND p.native_record_state='active'
    ON CONFLICT (publication_ref) DO UPDATE
       SET generation=linggan_ops_lens_refresh.generation+1,
           label_pending=linggan_ops_lens_refresh.label_pending OR EXCLUDED.label_pending;
    RETURN NEW;
END $$;

CREATE TRIGGER ops_lens_queue_operator_change
    AFTER INSERT ON linggan_ops_publication_operator_change
    FOR EACH ROW WHEN ((NEW.changes->'fields') ?| ARRAY['title','comments'])
    EXECUTE FUNCTION linggan_ops_lens_queue_operator_change();
