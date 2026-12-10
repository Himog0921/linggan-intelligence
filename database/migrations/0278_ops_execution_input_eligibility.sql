-- Exact Operations publication work may stop before navigation when its frozen
-- signed locator was rejected. Keep that fact on the publication eligibility
-- row so repeating the same locator does not block a station's next poll.

ALTER TABLE collection_execution_input_eligibility
    DROP CONSTRAINT collection_execution_input_eligibility_object_kind_check,
    DROP CONSTRAINT collection_execution_input_eligibility_input_source_kind_check,
    ADD CONSTRAINT collection_execution_input_eligibility_object_kind_check
        CHECK (object_kind IN ('material_content', 'ops_publication')),
    ADD CONSTRAINT collection_execution_input_eligibility_input_source_kind_check
        CHECK (
            input_source_kind IS NULL
            OR (object_kind = 'material_content' AND input_source_kind = 'discovery_finding')
            OR (object_kind = 'ops_publication' AND input_source_kind = 'ops_execution_locator')
        );
