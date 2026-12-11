-- Retire Opportunity Card V1 (playbook-v2 D2):
-- Rewire linggan_opportunity_comment_mention directly to comment research problem IDs,
-- remove all 11 V1 triggers from core material/observation tables, drop all 16 V1 tables
-- and V1-only functions, track v2 pending-snapshot queue age directly, and keep commenter
-- privacy hashing, platform time projection, comment eligibility/facts, digest verifier,
-- and tombstone semantics intact.

CREATE TABLE linggan_opportunity_comment_mention_v2 (
 domain_ref uuid NOT NULL REFERENCES observation_domain,
 content_ref uuid NOT NULL REFERENCES linggan_material_content(public_ref),
 comment_external_id text NOT NULL,
 problem_ref uuid NOT NULL REFERENCES linggan_comment_problem_definition(problem_ref),
 commenter_hash text CHECK (commenter_hash IS NULL OR commenter_hash ~ '^[0-9a-f]{64}$'),
 commenter_digest_version text NOT NULL,
 source_material_ref uuid NOT NULL REFERENCES linggan_material_comment(material_ref),
 source_request_ref uuid NOT NULL,
 source_signal_ordinal integer NOT NULL,
 source_membership_ref text GENERATED ALWAYS AS
  (source_request_ref::text || ':' || source_signal_ordinal::text) STORED,
 assigned_by text NOT NULL CHECK (assigned_by IN ('ai', 'human', 'migrated')),
 prompt_version text NOT NULL CHECK (btrim(prompt_version) <> ''),
 model text NOT NULL CHECK (btrim(model) <> ''),
 content_hash text NOT NULL CHECK (content_hash ~ '^[0-9a-f]{64}$'),
 excluded_reason text CHECK (excluded_reason IN ('marketing', 'commenter_unknown')),
 created_at timestamptz NOT NULL DEFAULT now(),
 updated_at timestamptz NOT NULL DEFAULT now(),
 hash_changed_at timestamptz,
 PRIMARY KEY (content_ref, comment_external_id, problem_ref),
 FOREIGN KEY (source_request_ref, source_signal_ordinal)
  REFERENCES linggan_comment_problem_membership(request_ref, signal_ordinal),
 CHECK ((commenter_hash IS NULL) = (excluded_reason IS NOT DISTINCT FROM 'commenter_unknown'))
);

INSERT INTO linggan_opportunity_comment_mention_v2 (
 domain_ref, content_ref, comment_external_id, problem_ref,
 commenter_hash, commenter_digest_version, source_material_ref,
 source_request_ref, source_signal_ordinal, assigned_by,
 prompt_version, model, content_hash, excluded_reason,
 created_at, updated_at, hash_changed_at
)
SELECT DISTINCT ON (mention.content_ref, mention.comment_external_id, problem.source_ref)
 problem.domain_ref, mention.content_ref, mention.comment_external_id, problem.source_ref,
 mention.commenter_hash, mention.commenter_digest_version, mention.source_material_ref,
 mention.source_request_ref, mention.source_signal_ordinal, mention.assigned_by,
 mention.prompt_version, mention.model, mention.content_hash, mention.excluded_reason,
 mention.created_at, mention.updated_at, mention.hash_changed_at
FROM linggan_opportunity_comment_mention mention
JOIN linggan_opportunity_problem problem USING (problem_ref)
JOIN linggan_opportunity_taxonomy_version tax
  ON tax.domain_ref = problem.domain_ref
 AND tax.version = mention.taxonomy_version
ORDER BY mention.content_ref, mention.comment_external_id, problem.source_ref,
         mention.updated_at DESC;

-- Track when a domain entered projection_pending so readiness monitoring measures real wait age
-- rather than the prior successful verification timestamp.
ALTER TABLE linggan_opportunity_v2_snapshot_validation
 ADD COLUMN pending_since timestamptz;

UPDATE linggan_opportunity_v2_snapshot_validation
SET pending_since = COALESCE(verified_at, clock_timestamp())
WHERE projection_pending AND pending_since IS NULL;

-- Remove all V1 triggers from core material, clean-cache, and observation tables.
DROP TRIGGER IF EXISTS linggan_opportunity_card_comment_changed ON linggan_material_comment;
DROP TRIGGER IF EXISTS linggan_opportunity_card_likes_changed ON linggan_material_comment_engagement;
DROP TRIGGER IF EXISTS linggan_opportunity_card_clean_cache_changed ON linggan_comment_clean_cache;
DROP TRIGGER IF EXISTS linggan_opportunity_card_detail_changed ON linggan_material_content_detail;
DROP TRIGGER IF EXISTS linggan_opportunity_card_discovery_changed ON linggan_material_discovery_finding;
DROP TRIGGER IF EXISTS linggan_opportunity_card_usage_changed ON linggan_material_domain_usage;
DROP TRIGGER IF EXISTS linggan_opportunity_card_profile_changed ON linggan_material_author_profile;
DROP TRIGGER IF EXISTS linggan_opportunity_card_observation_changed ON observation_domain_target;
DROP TRIGGER IF EXISTS linggan_opportunity_card_target_changed ON collection_observation_target;
DROP TRIGGER IF EXISTS linggan_opportunity_card_restriction_gate ON linggan_material_comment_restriction;
DROP TRIGGER IF EXISTS linggan_opportunity_card_restriction_changed ON linggan_material_comment_restriction;

-- Drop dependent V1 views before dropping V1 tables.
DROP VIEW IF EXISTS linggan_opportunity_v2_mention_source;
DROP VIEW IF EXISTS linggan_opportunity_current_comment_mention;
DROP VIEW IF EXISTS linggan_opportunity_comment_problem_source;

-- Drop retired V1 tables in dependency order.
DROP TABLE IF EXISTS linggan_opportunity_card_period_index;
DROP TABLE IF EXISTS linggan_opportunity_card_voice_ref;
DROP TABLE IF EXISTS linggan_opportunity_card_source_guard;
DROP TABLE IF EXISTS linggan_opportunity_card_change;
DROP TABLE IF EXISTS linggan_opportunity_card_source_event;
DROP TABLE IF EXISTS linggan_opportunity_opportunity_card;
DROP TABLE IF EXISTS linggan_opportunity_creator_problem_density;
DROP TABLE IF EXISTS linggan_opportunity_problem_metric_period;
DROP TABLE IF EXISTS linggan_opportunity_metric_shadow;
DROP TABLE IF EXISTS linggan_opportunity_comment_mention;
DROP TABLE IF EXISTS linggan_opportunity_problem_lineage;
DROP TABLE IF EXISTS linggan_opportunity_problem;
DROP TABLE IF EXISTS linggan_opportunity_taxonomy_version_history;
DROP TABLE IF EXISTS linggan_opportunity_taxonomy_version;
DROP TABLE IF EXISTS linggan_opportunity_metric_definition_current;
DROP TABLE IF EXISTS linggan_opportunity_metric_definition;

-- Drop retired V1 functions.
DROP FUNCTION IF EXISTS linggan_opportunity_card_restriction_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_restriction_gate();
DROP FUNCTION IF EXISTS linggan_opportunity_card_target_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_observation_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_profile_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_usage_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_detail_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_clean_cache_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_likes_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_comment_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_taxonomy_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_definition_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_metric_changed();
DROP FUNCTION IF EXISTS linggan_opportunity_card_mark_domain(uuid);
DROP FUNCTION IF EXISTS linggan_opportunity_card_mark_changed(uuid);
DROP FUNCTION IF EXISTS linggan_opportunity_card_source_changed(text, text);
DROP FUNCTION IF EXISTS linggan_opportunity_card_event_gate_starting();
DROP FUNCTION IF EXISTS linggan_opportunity_card_event_gate_intent_key();
DROP FUNCTION IF EXISTS linggan_opportunity_card_event_gate_key();
DROP FUNCTION IF EXISTS linggan_opportunity_card_namespace();
DROP FUNCTION IF EXISTS linggan_opportunity_card_index_voices();
DROP FUNCTION IF EXISTS linggan_opportunity_card_touch_source(uuid, text);
DROP FUNCTION IF EXISTS linggan_opportunity_record_current_metric_shadow();
DROP FUNCTION IF EXISTS linggan_opportunity_ensure_metric_shadow(integer);
DROP FUNCTION IF EXISTS linggan_opportunity_taxonomy_version_at(uuid, timestamptz);
DROP FUNCTION IF EXISTS linggan_opportunity_timestamp_taxonomy_version();
DROP FUNCTION IF EXISTS linggan_opportunity_record_taxonomy_version();
DROP FUNCTION IF EXISTS linggan_opportunity_sync_problems();
DROP FUNCTION IF EXISTS linggan_opportunity_problem_lineage_guard();
DROP FUNCTION IF EXISTS linggan_opportunity_resolve_problem_id(uuid);

-- Promote the comment-research-native mention table and rebuild V2 mention views.
ALTER TABLE linggan_opportunity_comment_mention_v2
 RENAME TO linggan_opportunity_comment_mention;

CREATE INDEX linggan_opportunity_comment_mention_domain_problem
 ON linggan_opportunity_comment_mention(domain_ref, problem_ref);

CREATE VIEW linggan_opportunity_current_comment_mention AS
 SELECT mention.*
 FROM linggan_opportunity_comment_mention mention
 JOIN linggan_comment_problem_support support
   ON support.problem_ref = mention.problem_ref
  AND support.request_ref = mention.source_request_ref
  AND support.signal_ordinal = mention.source_signal_ordinal;

CREATE VIEW linggan_opportunity_v2_mention_source AS
 SELECT mention.domain_ref,
        resolved.current_ref AS problem_ref,
        mention.content_ref,
        mention.comment_external_id,
        mention.source_material_ref,
        mention.commenter_hash,
        mention.excluded_reason,
        active.problem_ref IS NOT NULL AS is_current
 FROM linggan_opportunity_comment_mention mention
 LEFT JOIN linggan_opportunity_current_comment_mention active
   USING (content_ref, comment_external_id, problem_ref)
 JOIN linggan_comment_problem_resolution resolved
   ON resolved.problem_ref = mention.problem_ref;
