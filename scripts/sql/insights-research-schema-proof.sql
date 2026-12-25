DO $$
DECLARE relation text;
DECLARE row_count bigint;
BEGIN
    FOREACH relation IN ARRAY ARRAY[
        'policy_revision', 'source_version', 'object', 'revision', 'dependency',
        'brief_item', 'fulfillment', 'event'
    ] LOOP
        EXECUTE format('SELECT count(*) FROM %I', 'insights_research_' || relation) INTO row_count;
        IF row_count <> 0 THEN
            RAISE EXCEPTION 'Research migration populated % with % rows', relation, row_count;
        END IF;
    END LOOP;
END $$;
