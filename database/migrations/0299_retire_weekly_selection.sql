-- Run only after legacy writers have stopped. Reconcile the last withdrawals
-- (including reversed decisions) while the original views still exist.
LOCK TABLE linggan_opportunity_v2_decision IN ACCESS EXCLUSIVE MODE;
DELETE FROM linggan_creation_source_withdrawal w
 WHERE NOT EXISTS (
  SELECT FROM linggan_opportunity_v2_pick_state p
  WHERE p.domain_ref=w.domain_ref AND p.creation_idea_ref=w.idea_ref AND p.status='withdrawn'
 );
INSERT INTO linggan_creation_source_withdrawal (idea_ref, domain_ref)
 SELECT DISTINCT i.idea_ref, i.domain_ref
 FROM linggan_creation_idea_box i
 JOIN linggan_opportunity_v2_pick_state p
  ON p.domain_ref=i.domain_ref AND p.creation_idea_ref=i.idea_ref
 WHERE p.status='withdrawn'
 ON CONFLICT (idea_ref) DO NOTHING;

-- No CASCADE. Unexpected consumers must stop the migration before commit.
DROP VIEW linggan_opportunity_v2_available_queue;
DROP VIEW linggan_opportunity_v2_correction_state;
DROP VIEW linggan_opportunity_v2_pick_state;
DROP VIEW linggan_opportunity_v2_pick_publication;
DROP VIEW linggan_opportunity_v2_backfill_lineage;
DROP VIEW linggan_opportunity_v2_active_correction;
DROP VIEW linggan_opportunity_v2_snapshot_voice;
DROP VIEW linggan_opportunity_v2_mention_source;
DROP VIEW linggan_opportunity_current_comment_mention;
DROP FUNCTION linggan_opportunity_v2_source_signature(uuid);
DROP VIEW linggan_opportunity_v2_current_problem;

DROP TABLE linggan_opportunity_v2_page_comment;
DROP TABLE linggan_opportunity_v2_page_work;
DROP TABLE linggan_opportunity_v2_page_generation;
DROP TABLE linggan_opportunity_v2_selection_week;
DROP TABLE linggan_opportunity_v2_command_receipt;
DROP TABLE linggan_opportunity_v2_decision;
DROP TABLE linggan_opportunity_v2_snapshot_validation;
DROP TABLE linggan_opportunity_v2_snapshot;
DROP FUNCTION linggan_opportunity_v2_check_domain_refs();
DROP FUNCTION linggan_opportunity_v2_valid_why_facts(jsonb);
DROP TABLE linggan_opportunity_comment_mention;
DROP TABLE linggan_opportunity_digest_verifier;

DROP TABLE linggan_topic_pool_candidate;
DROP TABLE linggan_topic_pool_candidate_generation;
DROP TABLE linggan_topic_pool_policy;
DROP TABLE linggan_topic_pool_manual_seed_withdrawal;
DROP TABLE linggan_topic_pool_manual_seed;

-- Superseded period metrics, eligibility and display diagnostics.
DROP FUNCTION linggan_opportunity_platform_time_display_agreement(uuid,timestamptz,text);
DROP FUNCTION linggan_opportunity_platform_time_display_mismatches(uuid,timestamptz,text);
DROP FUNCTION linggan_opportunity_platform_time_display_comparison(uuid,timestamptz,text);
DROP FUNCTION linggan_opportunity_platform_time_coverage(uuid,timestamptz,text,integer);
DROP FUNCTION linggan_opportunity_eligibility_exclusions(uuid,timestamptz,text,text);
DROP FUNCTION linggan_opportunity_eligible_comments(uuid,timestamptz,text,text);
DROP FUNCTION linggan_opportunity_comment_eligibility(uuid,timestamptz,text,text);
DROP VIEW linggan_opportunity_comment_fact;
DROP FUNCTION linggan_opportunity_comment_fact_at(timestamptz);
DROP FUNCTION linggan_opportunity_period_start(timestamptz,text);
DROP FUNCTION linggan_opportunity_period_bounds(date,text);
DROP FUNCTION linggan_opportunity_observed_at(text);

-- Close unsent queue alerts without touching existing notification history.
INSERT INTO linggan_automation_readiness_transition
 (signal_key, signal_revision, from_state, to_state, summary, evidence, evaluator)
 SELECT signal_key, signal_revision+1, to_state, 'unknown', '旧周选队列已退役',
        '{"retired":true}', 'schema_migration'
 FROM (
   SELECT signal_key, signal_revision, to_state
   FROM linggan_automation_readiness_transition
   WHERE signal_key='opportunity_card_queue'
   ORDER BY signal_revision DESC LIMIT 1
 ) latest
 WHERE to_state='alert';

-- The old snapshot reader still needed this name before cutover.
ALTER FUNCTION linggan_opportunity_platform_time_at(timestamptz)
 RENAME TO linggan_material_platform_time_at;
CREATE OR REPLACE VIEW linggan_material_comment_platform_time_current AS
 SELECT * FROM linggan_material_platform_time_at(statement_timestamp());
