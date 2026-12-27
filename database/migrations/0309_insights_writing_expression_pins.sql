-- Keep exact expression references under the same owner and revision as the W1 document.
ALTER TABLE insights_personal_writing_plan
    ADD COLUMN expression_pins jsonb
    CHECK (
        expression_pins IS NULL OR
        CASE WHEN jsonb_typeof(expression_pins) = 'array'
             THEN jsonb_array_length(expression_pins) <= 64
             ELSE false END
    );
