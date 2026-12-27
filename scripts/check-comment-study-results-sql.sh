#!/usr/bin/env bash
# Exercise the current overview query against temporary catalog and source fixtures.
set -euo pipefail
: "${COMMENT_RESULTS_TEST_DATABASE_URL:?Set an explicitly disposable PostgreSQL test database URL.}"
command -v psql >/dev/null || { echo 'psql is required' >&2; exit 2; }
root="$(cd "$(dirname "$0")/.." && pwd)"
overview="$root/crates/intelligence/src/ai_foundation/comment_research_overview"
fixture="$(mktemp "${TMPDIR:-/tmp}/comment-results-sql.XXXXXX")"
trap 'rm -f "$fixture"' EXIT
cat >"$fixture" <<'SQL'
BEGIN;
SET LOCAL search_path=pg_temp;
SET LOCAL plpgsql.check_asserts=on;
SET LOCAL timezone='UTC';
CREATE TEMP TABLE linggan_material_comment(
  material_ref int, comment_external_id text, body_text text,
  body_state text DEFAULT 'KNOWN', author_external_id text DEFAULT 'reader',
  work_author_external_id text DEFAULT 'creator', source_restricted boolean DEFAULT false
);
INSERT INTO linggan_material_comment(material_ref,comment_external_id,body_text) VALUES
  (1,'a','current'), (2,'b','excluded'), (3,'c','old'), (4,'c','edited');
CREATE TEMP TABLE linggan_comment_research_request(
  request_ref int, domain_ref int, work_ref int, source_ref int, created_at timestamptz,
  method_version text DEFAULT 'comment-understanding.v1', observation_role text DEFAULT 'primary',
  knowledge_cutoff timestamptz DEFAULT '2026-10-01'
);
INSERT INTO linggan_comment_research_request(request_ref,domain_ref,work_ref,source_ref,created_at) VALUES
  (10,1,7,1,'2026-10-01'), (11,1,7,1,'2026-10-02'), (12,1,7,1,'2026-10-03'),
  (13,2,7,1,'2026-10-04'), (14,1,7,1,'2026-10-05'), (15,1,7,1,'2026-10-06'),
  (20,1,7,2,'2026-10-01'), (30,1,7,3,'2026-10-01');
UPDATE linggan_comment_research_request SET method_version='other' WHERE request_ref=15;
CREATE TEMP TABLE linggan_comment_research_result(request_ref int, created_at timestamptz, result jsonb);
INSERT INTO linggan_comment_research_result
  SELECT request_ref, created_at, jsonb_build_object('id',request_ref)
  FROM linggan_comment_research_request;
UPDATE linggan_comment_research_result SET result=NULL WHERE request_ref=12;
UPDATE linggan_comment_research_result SET created_at='2026-10-10' WHERE request_ref=14;

-- Supply the catalog boundary and a synthetic source lookup. The isolated V2 suite
-- exercises the complete eligibility and source gates with the real schema.
CREATE TEMP TABLE catalog(
  content_public_ref int, comment_external_id text, material_ref int, exclusion_reason text,
  effective_request_ref int, latest_request_ref int, in_progress boolean,
  author_display_name text DEFAULT 'reader', readable boolean DEFAULT true,
  clean_state text DEFAULT 'direct', voice_role text DEFAULT 'reader', cached_source_ref int
);
INSERT INTO catalog(content_public_ref,comment_external_id,material_ref,exclusion_reason,
                    effective_request_ref,latest_request_ref,in_progress) VALUES
  (7,'a',1,NULL,11,12,false), (7,'b',2,'restricted',NULL,20,false),
  (7,'c',4,NULL,NULL,30,false), (7,'d',5,NULL,NULL,40,true), (7,'e',6,NULL,NULL,NULL,false);
PREPARE overview(int,timestamptz) AS
WITH qualified AS (SELECT * FROM catalog)
SQL
cat "$overview/catalog_counts.sql" >>"$fixture"
sed 's@/\*TARGET_SOURCE_SQL\*/@SELECT * FROM linggan_material_comment WHERE material_ref=source_input.source_ref@' \
  "$overview/effective_results.sql" >>"$fixture"
cat >>"$fixture" <<'SQL'
;
CREATE TEMP TABLE visible AS EXECUTE overview(1,'2026-10-07');
DO $$ BEGIN
  ASSERT (SELECT count(*) FROM visible)=1, 'exclude restricted and edited bodies, deduplicate reanalysis';
  ASSERT (SELECT request_ref=11 AND result->>'id'='11' AND body_text='current' FROM visible),
    'latest successful matching method and domain as of cutoff';
  ASSERT (SELECT (counts->>'eligibleCommentCount')::int=4 FROM visible), 'eligible catalog count';
  ASSERT (SELECT research_breakdown FROM visible)=
    '{"withResult":1,"running":1,"failedWithoutResult":1,"never":1}'::jsonb, 'exclusive research states';
END $$;
UPDATE catalog SET exclusion_reason='restricted' WHERE comment_external_id='a';
CREATE TEMP TABLE withdrawn AS EXECUTE overview(1,'2026-10-07');
DO $$ BEGIN
  ASSERT (SELECT count(*) FROM withdrawn)=1, 'keep catalog summary without results';
  ASSERT (SELECT request_ref IS NULL AND body_text IS NULL AND result IS NULL
          AND (counts->>'eligibleCommentCount')::int=3 FROM withdrawn), 'withdraw restricted result';
END $$;
ROLLBACK;
\echo PASS: current comment overview SQL assertions, temporary data rolled back.
SQL
psql -X --dbname="$COMMENT_RESULTS_TEST_DATABASE_URL" -v ON_ERROR_STOP=1 --file="$fixture"
