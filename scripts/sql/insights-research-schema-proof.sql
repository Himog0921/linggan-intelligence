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

-- Migration is structural. In particular, an upgrade cannot adopt materials for members.
DO $$
DECLARE relation text;
DECLARE row_count bigint;
BEGIN
    FOREACH relation IN ARRAY ARRAY[
        'topic_bookmark','topic_feedback','review_question','review_observation','review_decision',
        'material_selection','material_selection_revision','material_selection_research'
    ] LOOP
        EXECUTE format('SELECT count(*) FROM %I', 'insights_' || relation) INTO row_count;
        IF row_count <> 0 THEN
            RAISE EXCEPTION 'Topic migration populated % with % rows', relation, row_count;
        END IF;
    END LOOP;
END $$;
