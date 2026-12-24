-- A thread root survives independently of evidence about the reply's direct destination.
-- Keep prior observations immutable. Legacy destination fields remain available for audit.
ALTER TABLE linggan_material_comment
    DROP CONSTRAINT linggan_material_comment_check1,
    ADD COLUMN reply_target_display_name text,
    ADD COLUMN published_at_source_text text,
    ADD COLUMN published_at_epoch_ms bigint CHECK (published_at_epoch_ms >= 1000000000000 AND published_at_epoch_ms < 253402300800000),
    ADD CONSTRAINT linggan_material_comment_relationship_check CHECK (
        (NOT is_reply AND root_comment_external_id = comment_external_id
            AND parent_comment_external_id IS NULL AND parent_identity_source_field IS NULL)
        OR (is_reply AND root_comment_external_id <> comment_external_id AND (
            (parent_comment_external_id IS NULL AND parent_identity_source_field IS NULL)
            OR (parent_comment_external_id IS NOT NULL AND parent_comment_external_id <> comment_external_id
                AND parent_identity_source_field IS NOT NULL
                AND parent_identity_source_field IN ('parentCommentId','replyToCommentId','platformReplyTarget'))
        ))
    );

CREATE FUNCTION linggan_material_confirmed_reply_target(parent_id text, root_id text, source_field text)
RETURNS text LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT CASE WHEN source_field = 'platformReplyTarget'
        OR (source_field = 'replyToCommentId' AND parent_id <> root_id)
        THEN parent_id END
$$;

-- An earlier display label kept by the comment store is anchored to its own capture.
CREATE OR REPLACE FUNCTION linggan_material_comment_collected_at(
    p_record_payload jsonb,
    p_package_accepted_at timestamptz
)
RETURNS timestamptz LANGUAGE sql STABLE AS $$
    SELECT CASE
        WHEN p_record_payload->>'publishedAtTextObservedAt' ~ '^[0-9]{13}$'
            THEN to_timestamp((p_record_payload->>'publishedAtTextObservedAt')::numeric / 1000)
        WHEN p_record_payload->>'collectedAt' ~ '^[0-9]{13}$'
            THEN to_timestamp((p_record_payload->>'collectedAt')::numeric / 1000)
        ELSE p_package_accepted_at
    END
$$;
