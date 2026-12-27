ALTER TABLE insights_comment_b_unit
 DROP CONSTRAINT insights_comment_b_unit_origin_check,
 ADD COLUMN session_provenance jsonb,
 ADD CONSTRAINT insights_comment_b_unit_origin_check
  CHECK(origin IN ('legacy','synthetic','pending','codex_session')),
 ADD CONSTRAINT insights_comment_b_unit_session_check CHECK (
  CASE WHEN origin='codex_session' THEN stage='comment'
    AND (jsonb_typeof(session_provenance)='object'
      AND jsonb_typeof(session_provenance->'model')='string'
      AND nullif(btrim(session_provenance->>'model'),'') IS NOT NULL
      AND session_provenance->>'batch_digest' ~ '^[0-9a-f]{64}$') IS TRUE
  ELSE session_provenance IS NULL END
 );
