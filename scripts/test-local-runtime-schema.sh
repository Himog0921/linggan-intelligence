#!/usr/bin/env bash
# Real ordered migration body and repeat-run proof; transport is bound to an owned container.
# Does not exercise launchd/Compose credentials and never repairs the shared database role.
set -euo pipefail
populated_upgrade=0
case "${1:-}" in
  '') [[ $# == 0 ]] || exit 2 ;;
  --content-understanding-upgrade) [[ $# == 1 ]] || exit 2; populated_upgrade=1 ;;
  *) printf 'Usage: %s [--content-understanding-upgrade]\n' "$0" >&2; exit 2 ;;
esac
project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$project_root"
suffix="$(openssl rand -hex 8)"
proof_container="linggan-runtime-schema-proof-$suffix"
proof_volume="$proof_container-data"
proof_database="linggan_intelligence_runtime_proof_$suffix"
proof_user=linggan_dev_admin
proof_password="$(openssl rand -hex 24)"
proof_dir="$project_root/artifacts/private/unified-research-automation/runtime-schema-$suffix"
mkdir -p "$proof_dir"
cleanup(){
 task_exit=$?;trap - EXIT
 [[ "${created:-0}" == 0 ]] || docker rm -f "$proof_container" >/dev/null || exit 1
 [[ "${volume_created:-0}" == 0 ]] || docker volume rm "$proof_volume" >/dev/null || exit 1
 echo "Owned runtime schema proof resources removed: $proof_dir"
 exit "$task_exit"
}
trap cleanup EXIT
"$project_root/scripts/runtime/build-pgvector-image.sh" --ensure
docker volume create "$proof_volume" >/dev/null;volume_created=1
docker run -d --name "$proof_container" --mount "type=volume,source=$proof_volume,target=/var/lib/postgresql/data" --env POSTGRES_DB="$proof_database" --env POSTGRES_USER="$proof_user" --env POSTGRES_PASSWORD="$proof_password" linggan-intelligence-postgres-pgvector:16.14-v0.8.0-r1 -c max_locks_per_transaction=1024 >/dev/null
created=1
# The image's init server accepts Unix-socket clients before it is stopped and restarted; only the final
# server listens on TCP, so readiness is judged there (same rule as scripts/test-web-app-postgres.sh).
for _ in {1..30};do docker exec "$proof_container" pg_isready -h 127.0.0.1 -p 5432 -U "$proof_user" -d "$proof_database" >/dev/null 2>&1 && break;sleep 1;done
docker exec "$proof_container" pg_isready -h 127.0.0.1 -p 5432 -U "$proof_user" -d "$proof_database" >/dev/null 2>&1 || { echo 'runtime schema proof PostgreSQL did not become TCP-ready within 30 seconds' >&2; exit 1; }
psql_in_container(){ docker exec -i "$proof_container" psql -X -v ON_ERROR_STOP=1 -U "$proof_user" -d "$proof_database" "$@"; }
migration_psql(){ psql_in_container "$@"; }
# Evaluate the source functions, with only the migration body's connection/startup
# preamble omitted. Production ordering, historical scaffold and checksums are unchanged.
python3 - "$project_root/scripts/local-runtime.sh" > "$proof_dir/migration-functions.sh" <<'PY'
import re,sys
source=open(sys.argv[1]).read()
for name in ['verify_no_unreconciled_returned_response','prepare_historical_comment_schema',
             'ensure_migration_ledger','apply_migration_once','apply_migrations']:
 match=re.search(r'^'+name+r'\(\) \{\n.*?^\}',source,re.M|re.S)
 if not match:raise SystemExit('missing runtime function '+name)
 body=match.group()
 if name=='apply_migrations':
  body=body.replace('apply_migrations() {','migrate() {',1)
 print(body)
 if name=='apply_migrations':
  boundary='  apply_migration_once "0196_content_understanding" '
  if boundary not in body:raise SystemExit('missing content understanding migration boundary')
  prefix=body[:body.index(boundary)]
  if '  apply_migration_once "0195_observation_transition_immutable" ' not in prefix:
   raise SystemExit('missing pre-upgrade migration')
  print(prefix.replace('migrate() {','migrate_before_content_understanding() {',1)+'}')
  boundary='  apply_migration_once "0294_material_and_creation_sources" '
  prefix=body[:body.index(boundary)]
  print(prefix.replace('migrate() {','migrate_before_insights() {',1)+'}')
  boundary='  apply_migration_once "0232_retire_comment_research_v1" '
  prefix=body[:body.index(boundary)]
  print(prefix.replace('migrate() {','migrate_before_comment_cutover() {',1)+'}')
  boundary='  apply_migration_once "0300_comment_relationship_evidence" '
  if boundary not in body:raise SystemExit('missing 0300 migration boundary')
  prefix=body[:body.index(boundary)]
  if '  apply_migration_once "0299_retire_weekly_selection" ' not in prefix:
   raise SystemExit('missing 0299 pre-0300 migration')
  print(prefix.replace('migrate() {','migrate_through_0299() {',1)+'}')
  boundary='  apply_migration_once "0301_insights_research_foundation" '
  if boundary not in body:raise SystemExit('missing 0301 migration boundary')
  prefix=body[:body.index(boundary)]
  print(prefix.replace('migrate() {','migrate_through_0300() {',1)+'}')
PY
# shellcheck disable=SC1090
source "$proof_dir/migration-functions.sh"
verify_no_unreconciled_returned_response
migrate > "$proof_dir/first.log" 2>&1
migrate > "$proof_dir/repeat.log" 2>&1
if grep -q ' applied$' "$proof_dir/repeat.log"; then
  echo 'Fresh runtime repeat unexpectedly reapplied migrations' >&2
  exit 1
fi
ledger() {
  psql_in_container -Atc 'SELECT migration_id,migration_sha256 FROM linggan_local_schema_migration ORDER BY applied_at,migration_id'
}
expected_receipts() {
  node -e 'for (const row of require("./database/migrations/manifest.json").production) if (row.id <= process.argv[1]) console.log(row.id+"|"+row.sha256)' "$1"
}
assert_empty_research() {
  psql_in_container < "$project_root/scripts/sql/insights-research-schema-proof.sql"
}
legacy="$(psql_in_container -Atc "SELECT count(*) FROM information_schema.tables WHERE table_schema='public' AND (table_name LIKE 'linggan_comment_study_%' OR table_name LIKE 'linggan_topic_map_research_%' OR table_name IN('linggan_creator_discovery_policy','linggan_creator_discovery_work_analysis','linggan_creator_discovery_author_analysis','linggan_comment_research_stage','linggan_comment_problem_dispatch','linggan_comment_problem_stage_result','linggan_opportunity_problem','linggan_opportunity_opportunity_card','linggan_opportunity_card_change','linggan_opportunity_creator_problem_density','linggan_opportunity_problem_metric_period'))")"
[[ "$legacy" == 0 ]] || { echo 'Retired research tables remain' >&2;exit 1; }
head="$(psql_in_container -Atc "SELECT max(migration_id) FROM linggan_local_schema_migration")"
# The ordered chain must reach the last migration the runtime registers, whichever that is.
expected_head="$(sed -n 's/^  apply_migration_once "\([^"]*\)" .*/\1/p' "$project_root/scripts/local-runtime.sh" | tail -n 1)"
[[ -n "$expected_head" && "$head" == "$expected_head" ]] || { echo "Migration head $head is not the last registered migration $expected_head" >&2; exit 1; }
printf '{"head":"%s","retiredTables":%s,"freshAndRepeatPassed":true,"scope":"ordered schema migration only"}\n' "$head" "$legacy" > "$proof_dir/result.json"
ledger > "$proof_dir/fresh-migrations.tsv"
expected_receipts "$expected_head" | diff -u - "$proof_dir/fresh-migrations.tsv"
assert_empty_research
echo 'Fresh and repeat runtime schema migration passed with exact receipts and no research rows.'
# Real table shapes with synthetic terminal controls, so the check has no dependencies
# on providers, request bodies, or an executor running a model.
psql_in_container > "$proof_dir/drain-seed.log" 2>&1 <<'SQL'
BEGIN;
SET LOCAL session_replication_role=replica;
INSERT INTO linggan_ai_batch_item_control (item_ref, invocation_ref, state, usable, failure_code, finished_at)
VALUES ('00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000011','failed',false,'ai_dispatch_unknown',now()),
       ('00000000-0000-4000-8000-000000000002','00000000-0000-4000-8000-000000000012','failed',false,'ai_dispatch_unknown',now());
INSERT INTO linggan_ai_returned_response (item_ref, invocation_ref, publication, response, lease_token, reconciled_at, local_state)
VALUES ('00000000-0000-4000-8000-000000000002','00000000-0000-4000-8000-000000000012','{}','',gen_random_uuid(),now(),'failed');
COMMIT;
SQL
verify_no_unreconciled_returned_response
psql_in_container > "$proof_dir/drain-unreconciled-seed.log" 2>&1 <<'SQL'
BEGIN;
SET LOCAL session_replication_role=replica;
INSERT INTO linggan_ai_returned_response (item_ref, invocation_ref, publication, response, lease_token)
VALUES ('00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000011','{}','',gen_random_uuid());
COMMIT;
SQL
if verify_no_unreconciled_returned_response 2> "$proof_dir/drain-unreconciled.log"; then
  echo 'External migration guard accepted a saved but unreconciled dispatch' >&2; exit 1
fi
grep -Fq 'ai_drain_has_unreconciled_returned_response' "$proof_dir/drain-unreconciled.log"
psql_in_container > "$proof_dir/drain-cleanup.log" 2>&1 <<'SQL'
BEGIN;
SET LOCAL session_replication_role=replica;
DELETE FROM linggan_ai_returned_response WHERE invocation_ref IN ('00000000-0000-4000-8000-000000000011','00000000-0000-4000-8000-000000000012');
DELETE FROM linggan_ai_batch_item_control WHERE item_ref IN ('00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000002');
COMMIT;
SQL
echo 'External migration guard distinguished unsettled responses from terminal unknowns.'
if ! psql_in_container < "$project_root/scripts/sql/insights-retirement-proof.sql" > "$proof_dir/insights-retirement.log" 2>&1; then
  cat "$proof_dir/insights-retirement.log" >&2
  exit 1
fi
cat "$proof_dir/insights-retirement.log"
fresh_database="$proof_database"
psql_in_container -c "CREATE DATABASE ${fresh_database}_cutover" >/dev/null
proof_database="${fresh_database}_cutover"
migrate_before_comment_cutover > "$proof_dir/cutover-before.log" 2>&1
psql_in_container > "$proof_dir/cutover-seed.log" 2>&1 <<'SQL'
DO $$
DECLARE task text; command uuid; batch uuid; config uuid;
BEGIN
 FOREACH task IN ARRAY ARRAY['comment_study','comment_problem_resolution','comment_problem_pair_review'] LOOP
  command := gen_random_uuid();
  batch := gen_random_uuid();
  SELECT current_config_ref INTO STRICT config FROM linggan_ai_task_setting WHERE task_key=task;
  INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
  VALUES(command,'synthetic_cutover_seed','{}','{}');
  UPDATE linggan_ai_control SET enabled=true,revision=revision+1,actor_kind='human',
   reason='Synthetic pre-cutover control',command_ref=command WHERE task_key=task;
  INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
  VALUES(batch,task,config,'interactive',repeat('a',64),1,command);
  INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
  VALUES(gen_random_uuid(),batch,0,'queued','{"type":"synthetic_cutover"}');
 END LOOP;
END $$;
SQL
# Inject and roll back a stage row inside the attempted migration transaction.
# The fixture skips only foreign-key checks because no old request body is required.
if {
  cat <<'SQL'
BEGIN;
SET LOCAL session_replication_role=replica;
INSERT INTO linggan_comment_research_stage(item_ref,request_ref,stage_number)
SELECT item_ref,gen_random_uuid(),0 FROM linggan_ai_batch_item ORDER BY item_ref LIMIT 1;
SET LOCAL session_replication_role=origin;
SQL
  cat "$project_root/database/migrations/0232_retire_comment_research_v1.sql"
  printf 'COMMIT;\n'
} | psql_in_container > "$proof_dir/cutover-nonempty.log" 2>&1; then
  echo 'Comment research cutover unexpectedly accepted a nonempty stage table' >&2
  exit 1
fi
grep -Fq 'Retired comment research stage tables must be empty' "$proof_dir/cutover-nonempty.log"
migrate_before_insights > "$proof_dir/cutover-before-insights.log" 2>&1
psql_in_container < "$project_root/scripts/sql/insights-retirement-seed.sql"
LINGGAN_INSIGHTS_M4=reconciled migrate > "$proof_dir/cutover-m3.log" 2>&1
[[ "$(psql_in_container -Atc 'SELECT max(migration_id) FROM linggan_local_schema_migration')" == 0298_insights_updates ]]
migrate > "$proof_dir/cutover-m3-repeat.log" 2>&1
[[ "$(psql_in_container -Atc "SELECT EXISTS(SELECT FROM linggan_opportunity_v2_decision) AND EXISTS(SELECT FROM linggan_creation_source_withdrawal)")" == t ]]
echo '0298 upgrade and restart kept legacy objects and protected withdrawals pending reconciliation.'
LINGGAN_INSIGHTS_M4=reconciled migrate > "$proof_dir/cutover-apply.log" 2>&1
migrate > "$proof_dir/cutover-repeat.log" 2>&1
psql_in_container < "$project_root/scripts/sql/insights-retirement-proof.sql"
psql_in_container > "$proof_dir/cutover-assertions.log" 2>&1 <<'SQL'
DO $$
BEGIN
 IF (SELECT count(*) FROM linggan_creation_source_withdrawal sw
     JOIN linggan_creation_idea_box i USING(idea_ref,domain_ref)
     JOIN linggan_creation_work w ON w.work_ref=i.anchor_work_ref AND w.domain_ref=i.domain_ref
     JOIN linggan_creation_revision r ON r.revision_ref=w.current_revision_ref AND r.work_ref=w.work_ref
     JOIN linggan_ops_member m ON m.member_ref=w.created_by_member_ref
     WHERE m.email_normalized='upgrade@example.invalid' AND r.document->>'title'='保留草稿'
       AND r.document->>'ideaRef'=sw.idea_ref::text) <> 1
 OR NOT EXISTS(SELECT FROM linggan_automation_readiness_transition
     WHERE signal_key='opportunity_card_queue' AND signal_revision=2 AND to_state='unknown')
 THEN RAISE EXCEPTION 'Personal draft or retired alert migration failed'; END IF;
 IF (SELECT count(*) FROM linggan_ai_task task JOIN linggan_ai_control control USING(task_key)
     JOIN linggan_ai_command command USING(command_ref)
     WHERE task.task_key IN ('comment_study','comment_problem_resolution','comment_problem_pair_review')
       AND task.lifecycle='retired' AND NOT control.enabled AND control.reason='task_retired'
       AND command.operation='task_retire') <> 3
    OR (SELECT count(*) FROM linggan_ai_batch batch JOIN linggan_ai_batch_control run USING(batch_ref)
        JOIN linggan_ai_batch_item item USING(batch_ref)
        JOIN linggan_ai_batch_item_control state USING(item_ref)
        WHERE batch.task_key IN ('comment_study','comment_problem_resolution','comment_problem_pair_review')
          AND run.state='cancelled' AND state.state='cancelled' AND state.failure_code='task_retired') <> 3
    OR (SELECT count(*) FROM linggan_ai_command WHERE operation='task_retire'
         AND payload->>'taskKey' IN ('comment_study','comment_problem_resolution','comment_problem_pair_review')) <> 3
    OR (SELECT count(*) FROM linggan_ai_task_setting setting
        JOIN linggan_ai_task_config config ON config.task_config_ref=setting.current_config_ref
        JOIN linggan_ai_control control ON control.task_key=setting.task_key
        WHERE setting.task_key IN ('comment_understanding','comment_problem_consolidation')
         AND NOT control.enabled AND config.model_config_ref IS NULL AND config.budget_mode='unconfigured') <> 2
    OR to_regclass('linggan_comment_research_stage') IS NOT NULL
    OR to_regclass('linggan_comment_problem_dispatch') IS NOT NULL
    OR to_regclass('linggan_comment_problem_stage_result') IS NOT NULL
    OR EXISTS(SELECT 1 FROM linggan_model_invocation)
 THEN RAISE EXCEPTION 'comment_research_cutover_incomplete'; END IF;
END $$;
SQL
proof_database="$fresh_database"
echo 'Comment research cutover settled queued legacy work and preserved disabled V2 configuration.'
after_0299_database="${fresh_database}_after_0299"
psql_in_container -c "CREATE DATABASE ${after_0299_database}" >/dev/null
proof_database="${after_0299_database}"
migrate_through_0299 > "$proof_dir/after-0299-baseline.log" 2>&1
[[ "$(psql_in_container -Atc 'SELECT max(migration_id) FROM linggan_local_schema_migration')" == 0299_retire_weekly_selection ]] || {
  echo 'Synthetic 0299 baseline did not stop at 0299_retire_weekly_selection' >&2
  exit 1
}
migrate_through_0300 > "$proof_dir/after-0299-apply-0300.log" 2>&1
grep -Fxq 'migration 0300_comment_relationship_evidence applied' "$proof_dir/after-0299-apply-0300.log"
[[ "$(grep -c ' applied$' "$proof_dir/after-0299-apply-0300.log")" == 1 ]] || {
  echo 'Expected only 0300_comment_relationship_evidence to be applied on 0299 baseline' >&2
  exit 1
}
[[ "$(psql_in_container -Atc 'SELECT max(migration_id) FROM linggan_local_schema_migration')" == 0300_comment_relationship_evidence ]] || {
  echo '0299 to 0300 upgrade did not reach expected migration head' >&2
  exit 1
}
migrate_through_0300 > "$proof_dir/after-0299-repeat.log" 2>&1
if grep -q ' applied$' "$proof_dir/after-0299-repeat.log"; then
  echo 'Repeat run after 0299 to 0300 upgrade unexpectedly re-applied migrations' >&2
  exit 1
fi
ledger > "$proof_dir/after-0299-migrations.tsv"
expected_receipts 0300_comment_relationship_evidence | diff -u - "$proof_dir/after-0299-migrations.tsv"
echo '0299 to 0300 upgrade applied only 0300 and repeat run was idempotent.'

psql_in_container < "$project_root/scripts/sql/insights-research-upgrade-seed.sql"
snapshot_phase_one() {
  psql_in_container -At <<'SQL'
SELECT jsonb_build_object(
    'profiles', (SELECT jsonb_agg(p ORDER BY profile_ref) FROM insights_note_semantic_profile p),
    'evaluations', (SELECT jsonb_agg(e ORDER BY evaluation_ref) FROM insights_semantic_evaluation e),
    'discovery', (SELECT jsonb_agg(d ORDER BY profile_ref) FROM insights_reading d),
    'bookmarks', (SELECT jsonb_agg(b ORDER BY member_ref,source_kind,subject_ref) FROM insights_member_bookmark b),
    'requests', (SELECT jsonb_agg(to_jsonb(r)-'historical'-'requested_component' ORDER BY request_ref) FROM insights_research_request r),
    'publications', (SELECT jsonb_agg(p ORDER BY publication_ref) FROM linggan_ops_publication p),
    'material_usage', (SELECT jsonb_agg(u ORDER BY usage_ref) FROM linggan_material_domain_usage u),
    'comment_restrictions', (SELECT jsonb_agg(c ORDER BY content_public_ref,comment_external_id) FROM linggan_material_comment_restriction c),
    'plans', (SELECT jsonb_agg(p ORDER BY plan_ref) FROM insights_comment_plan p),
    'plan_attempts', (SELECT jsonb_agg(a ORDER BY attempt_ref) FROM insights_comment_plan_attempt a),
    'model_invocations', (SELECT count(*) FROM linggan_model_invocation),
    'model_batches', (SELECT count(*) FROM linggan_ai_batch)
);
SQL
}
snapshot_phase_one > "$proof_dir/after-0300-baseline.json"
migrate > "$proof_dir/after-0300-apply.log" 2>&1
sed -n 's/^migration \(.*\) applied$/\1/p' "$proof_dir/after-0300-apply.log" > "$proof_dir/after-0300-applied.txt"
expected_receipts "$expected_head" | awk -F'|' '$1 > "0300_comment_relationship_evidence"{print $1}' | diff -u - "$proof_dir/after-0300-applied.txt"
ledger > "$proof_dir/after-0300-migrations.tsv"
expected_receipts "$expected_head" | diff -u - "$proof_dir/after-0300-migrations.tsv"
migrate > "$proof_dir/after-0300-repeat.log" 2>&1
if grep -q ' applied$' "$proof_dir/after-0300-repeat.log"; then
  echo 'Repeat run after 0300 upgrade unexpectedly reapplied migrations' >&2
  exit 1
fi
assert_empty_research
psql_in_container <<'SQL'
DO $$ BEGIN
 IF (SELECT count(*) FROM insights_research_request WHERE historical)<>3 OR EXISTS(SELECT FROM insights_research_request WHERE requested_component IS NOT NULL)
    OR EXISTS(SELECT FROM insights_research_active_scope)
    OR EXISTS(SELECT FROM insights_research_change)
    OR EXISTS(SELECT FROM insights_research_need) THEN
  RAISE EXCEPTION 'upgrade_must_not_claim_historical_requests';
 END IF;
END $$;
SQL
snapshot_phase_one > "$proof_dir/after-0300-upgraded.json"
diff -u "$proof_dir/after-0300-baseline.json" "$proof_dir/after-0300-upgraded.json"
proof_database="$fresh_database"
echo 'Populated synthetic 0300 upgrade preserved profiles, history, discovery, bookmarks, requests, plans and model ledger.'
if [[ "$populated_upgrade" == 1 ]]; then
  upgrade_database="${proof_database}_upgrade"
  psql_in_container -c "CREATE DATABASE $upgrade_database" >/dev/null
  proof_database="$upgrade_database"
  migrate_before_content_understanding > "$proof_dir/upgrade-baseline.log" 2>&1
  [[ "$(psql_in_container -Atc 'SELECT max(migration_id) FROM linggan_local_schema_migration')" == 0195_observation_transition_immutable ]] || exit 1
  psql_in_container > "$proof_dir/upgrade-seed.log" 2>&1 <<'SQL'
BEGIN;
DO $$
DECLARE connection uuid := gen_random_uuid(); version uuid := gen_random_uuid();
 command uuid; batch uuid; config uuid; target record;
BEGIN
 INSERT INTO linggan_model_connection(connection_ref) VALUES(connection);
 INSERT INTO linggan_model_connection_version(version_ref,connection_ref,revision,name,api,base_url,local_endpoint,secret_ref)
 VALUES(version,connection,1,'Synthetic upgrade only','openai-responses','http://127.0.0.1:9',true,gen_random_uuid());
 FOR target IN SELECT * FROM (VALUES
  ('note_interpretation','note_material'),('note_interpretation','comment_material'),
  ('creation_title','selected_writing_material'),('model_probe','synthetic_probe')
 ) AS pairs(task,material) LOOP
  INSERT INTO linggan_model_egress_event(event_ref,endpoint_ref,task_key,material_class,allowed,actor_kind,reason)
  VALUES(gen_random_uuid(),version,target.task,target.material,true,'human','Synthetic pre-upgrade permission');
 END LOOP;
 FOR target IN SELECT * FROM (VALUES
  ('note_interpretation','interactive',51,false),('note_interpretation','interactive',1,true),
  ('creation_title','interactive',1,false),('model_probe','probe',1,false)
 ) AS pairs(task,kind,items,already_cancelled) LOOP
  command := gen_random_uuid(); batch := gen_random_uuid();
  SELECT current_config_ref INTO STRICT config FROM linggan_ai_task_setting WHERE task_key=target.task;
  INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
  VALUES(command,'synthetic_upgrade_seed','{}','{}');
  INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
  VALUES(batch,target.task,config,target.kind,repeat('a',64),target.items,command);
  INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
  SELECT gen_random_uuid(),batch,n,n::text,'{"kind":"synthetic_upgrade"}'::jsonb FROM generate_series(0,target.items-1) n;
  IF target.already_cancelled THEN
   UPDATE linggan_ai_batch_control SET cancel_requested=true,revision=revision+1,stop_reason='human_cancelled' WHERE batch_ref=batch;
  END IF;
 END LOOP;
 command := gen_random_uuid();
 INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
 VALUES(command,'synthetic_upgrade_controls','{}','{}');
 UPDATE linggan_ai_control SET enabled=true,revision=revision+1,actor_kind='human',
  reason='Synthetic pre-upgrade control',command_ref=command WHERE scope_key='global';
 command := gen_random_uuid();
 INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt)
 VALUES(command,'synthetic_upgrade_controls','{}','{}');
 UPDATE linggan_ai_control SET enabled=true,revision=revision+1,actor_kind='human',
  reason='Synthetic pre-upgrade control',command_ref=command WHERE task_key='note_interpretation';
END $$;
COMMIT;
CREATE SCHEMA upgrade_proof;
CREATE TABLE upgrade_proof.baseline_table AS
 SELECT tablename FROM pg_tables WHERE schemaname='public' AND tablename NOT IN ('linggan_local_schema_migration',
  'linggan_comment_research_stage','linggan_comment_problem_dispatch','linggan_comment_problem_stage_result');
CREATE TABLE upgrade_proof.topic_prompts AS
 SELECT to_jsonb(p) AS row FROM linggan_ai_prompt_version p WHERE task_key LIKE 'topic_research%';
CREATE TABLE upgrade_proof.topic_configs AS
 SELECT to_jsonb(c) AS row FROM linggan_ai_task_config c WHERE task_key LIKE 'topic_research%';
CREATE TABLE upgrade_proof.topic_settings AS
 SELECT task_key, current_config_ref, revision FROM linggan_ai_task_setting WHERE task_key LIKE 'topic_research%';
CREATE TABLE upgrade_proof.direction_prompts AS SELECT version_ref FROM linggan_ai_prompt_version
 WHERE task_key IN ('direction_list_draft','direction_proposal');
CREATE TABLE upgrade_proof.direction_configs AS SELECT task_config_ref FROM linggan_ai_task_config
 WHERE task_key IN ('direction_list_draft','direction_proposal');
CREATE TABLE upgrade_proof.original_embedding AS
 SELECT s.current_config_ref,s.revision FROM linggan_ai_task_setting s WHERE task_key='comment_embedding';
CREATE FUNCTION upgrade_proof.snapshot(strict_main boolean DEFAULT false, expect_cutover boolean DEFAULT false) RETURNS TABLE(table_name text,row_count bigint,row_hash text)
 LANGUAGE plpgsql AS $$
DECLARE entry record; predicate text; snapshot_row text; snapshot_source text;
BEGIN
 FOR entry IN SELECT tablename FROM upgrade_proof.baseline_table ORDER BY tablename LOOP
  predicate := CASE
   WHEN entry.tablename IN ('linggan_ai_task','linggan_ai_control','linggan_ai_task_round_state')
    THEN 'WHERE task_key IS DISTINCT FROM ''content_understanding'' AND task_key IS DISTINCT FROM ''content_understanding_deep'' AND task_key IS DISTINCT FROM ''note_interpretation'''
   WHEN entry.tablename IN ('linggan_ai_prompt_version','linggan_ai_task_config','linggan_ai_task_setting')
    THEN 'WHERE task_key IS DISTINCT FROM ''content_understanding'' AND task_key IS DISTINCT FROM ''content_understanding_deep'' AND task_key NOT IN (''topic_research'',''topic_research_extract_review'',''topic_research_resolve'',''topic_research_resolve_review'')'
   WHEN entry.tablename='linggan_skill_binding'
    THEN 'WHERE task_key IS DISTINCT FROM ''content_understanding'' AND task_key IS DISTINCT FROM ''content_understanding_deep'''
   WHEN entry.tablename='linggan_ai_batch_control'
    THEN 'WHERE NOT EXISTS (SELECT 1 FROM linggan_ai_batch b WHERE b.batch_ref=row.batch_ref AND b.task_key=''note_interpretation'')'
   WHEN entry.tablename='linggan_ai_batch_item_control'
    THEN 'WHERE NOT EXISTS (SELECT 1 FROM linggan_ai_batch_item i JOIN linggan_ai_batch b USING(batch_ref) WHERE i.item_ref=row.item_ref AND b.task_key=''note_interpretation'')'
   WHEN entry.tablename='linggan_ai_round'
    THEN 'WHERE task_key IS DISTINCT FROM ''note_interpretation'''
   WHEN entry.tablename='linggan_ai_command'
    THEN 'WHERE operation IS DISTINCT FROM ''task_retire'''
   WHEN entry.tablename='linggan_ai_control_event'
    THEN 'WHERE reason IS DISTINCT FROM ''task_retired'''
   WHEN entry.tablename='linggan_ai_failure_code'
    THEN 'WHERE code NOT IN (''content_understanding_publication_withheld'',''content_understanding_deep_insufficient_evidence'',''content_understanding_deep_rejected_excess'',''unit_output_invalid'',''unit_truncated'',''target_missing'',''target_invalid'',''target_all_signals_invalid'')'
   ELSE '' END;
  IF entry.tablename IN ('linggan_ai_task','linggan_ai_round','linggan_ai_control','linggan_ai_task_round_state',
                         'linggan_ai_prompt_version','linggan_ai_task_config','linggan_ai_task_setting','linggan_skill_binding')
  THEN
   predicate := predicate || CASE WHEN predicate='' THEN 'WHERE ' ELSE ' AND ' END ||
    '(task_key IS NULL OR task_key NOT IN (''comment_study'',''comment_problem_resolution'',''comment_problem_pair_review'',''comment_understanding'',''comment_problem_consolidation'',''ops_title_label'',''creation_template_replication''))';
  END IF;
  -- New method rows and the editable template skill were introduced by 0235,
  -- 0244 and 0248. Compare the original rows of those ledgers.
  IF entry.tablename='linggan_ai_prompt_version' THEN
   predicate:=predicate||' AND (task_key NOT IN (''direction_list_draft'',''direction_proposal'') OR version_ref IN (SELECT version_ref FROM upgrade_proof.direction_prompts))';
  ELSIF entry.tablename='linggan_ai_task_config' THEN
   predicate:=predicate||' AND (task_key NOT IN (''direction_list_draft'',''direction_proposal'') OR task_config_ref IN (SELECT task_config_ref FROM upgrade_proof.direction_configs))';
  ELSIF entry.tablename='linggan_skill' THEN
   predicate:='WHERE name<>''creation-template-replication''';
  ELSIF entry.tablename='linggan_skill_version' THEN
   predicate:='WHERE skill_ref NOT IN (SELECT skill_ref FROM linggan_skill WHERE name=''creation-template-replication'')';
  ELSIF entry.tablename='linggan_skill_file' THEN
   predicate:='WHERE version_ref NOT IN (SELECT v.version_ref FROM linggan_skill_version v JOIN linggan_skill s USING(skill_ref) WHERE s.name=''creation-template-replication'')';
  END IF;
  snapshot_row := CASE WHEN entry.tablename='linggan_ai_task' THEN
   $row$CASE WHEN task_key IN ('topic_research_extract_review','topic_research_resolve','topic_research_resolve_review') THEN to_jsonb(row)-'lifecycle'
    WHEN task_key IN ('direction_list_draft','direction_proposal') THEN to_jsonb(row)-'lifecycle'-'handler_contract'-'requires_skill'
    ELSE to_jsonb(row) END$row$
   WHEN entry.tablename='linggan_ai_task_setting' THEN
   $row$CASE WHEN task_key IN ('direction_list_draft','direction_proposal') THEN to_jsonb(row)-'current_config_ref'-'revision'-'updated_at' ELSE to_jsonb(row) END$row$
   ELSE 'to_jsonb(row)' END;
  -- 0252 replaces the embedding handler and appends a seed config. Preserve
  -- the original config and compare all fields other than the declared changes.
  IF entry.tablename='linggan_ai_task' THEN
   snapshot_row:='CASE WHEN task_key=''comment_embedding'' THEN to_jsonb(row)-''label''-''handler_contract''-''lifecycle'' ELSE '||snapshot_row||' END';
  ELSIF entry.tablename='linggan_ai_task_setting' THEN
   snapshot_row:='CASE WHEN task_key=''comment_embedding'' THEN to_jsonb(row)-''current_config_ref''-''revision''-''updated_at'' ELSE '||snapshot_row||' END';
  ELSIF entry.tablename='linggan_ai_task_config' THEN
   predicate:=predicate||' AND NOT (task_key=''comment_embedding'' AND execution_contract=''comment-embedding.local-wemm.v1'')';
  ELSIF entry.tablename='linggan_ai_failure_code' THEN
   predicate:=predicate||' AND code NOT IN (''topic_assignment_unit_invalid'',''topic_assignment_source_missing'',''topic_assignment_source_invalid'',''topic_work_research_points_invalid'',''topic_work_research_points_withheld'')';
  ELSIF entry.tablename='collection_platform_dispatch_policy' THEN
   predicate:='WHERE platform<>''douyin''';
  END IF;
  IF entry.tablename IN ('linggan_ai_task','linggan_ai_control','linggan_ai_task_round_state',
                         'linggan_ai_prompt_version','linggan_ai_task_config','linggan_ai_task_setting','linggan_skill_binding')
  THEN predicate:=predicate||' AND task_key IS DISTINCT FROM ''topic_work_research_points'''; END IF;
  -- During the actual insights upgrade no exceptions for historical seeds apply.
  IF strict_main THEN predicate:=''; snapshot_row:='to_jsonb(row)'; END IF;
  -- Compare every task row with the exact expected 0311 transition. Do not
  -- exempt a column or normalize the installed result after migration.
  IF entry.tablename='linggan_ai_task' AND expect_cutover THEN
   snapshot_row:=format($expected$CASE task_key
    WHEN 'content_understanding' THEN to_jsonb(row)||'{"lifecycle":"retired"}'::jsonb
    WHEN 'comment_problem_consolidation' THEN to_jsonb(row)||'{"lifecycle":"retired"}'::jsonb
    WHEN 'topic_work_research_points' THEN to_jsonb(row)||'{"lifecycle":"retired"}'::jsonb
    WHEN 'content_understanding_deep' THEN to_jsonb(row)||'{"label":"原作成题","requires_skill":false}'::jsonb
    WHEN 'comment_understanding' THEN to_jsonb(row)||'{"label":"评论理解"}'::jsonb
    WHEN 'topic_research' THEN to_jsonb(row)||'{"label":"评论独立发现"}'::jsonb
    ELSE %s END$expected$,snapshot_row);
  END IF;
  IF strict_main AND entry.tablename='linggan_ai_task' AND expect_cutover THEN
   snapshot_row:=format($expected$CASE WHEN task_key='comment_embedding'
    THEN to_jsonb(row)||'{"lifecycle":"retired"}'::jsonb ELSE %s END$expected$,snapshot_row);
  END IF;
  -- 0310 adds exactly these three failure codes. Build the expected rows
  -- before upgrade so both snapshots still compare all columns and codes.
  snapshot_source:=format('public.%I',entry.tablename);
  IF expect_cutover AND entry.tablename='linggan_ai_failure_code' THEN
   snapshot_source:=$codes$(SELECT * FROM public.linggan_ai_failure_code UNION ALL VALUES
    ('research_dispatch_scope_closed',false,false,'研究试点授权窗口已关闭，未派发','executor_v1'),
    ('insights_research_withheld',true,false,'研究授权已变化，回执隔离','executor_v1'),
    ('insights_research_truncated',true,true,'模型回包截断，保留原始调用回执','executor_v1'))$codes$;
  END IF;
  RETURN QUERY EXECUTE format(
   'SELECT %L::text,count(*),md5(COALESCE(string_agg((%s)::text,E''\n'' ORDER BY (%s)::text),'''')) FROM %s row %s',
   entry.tablename,snapshot_row,snapshot_row,snapshot_source,predicate);
 END LOOP;
END $$;
DO $$ BEGIN
 IF (SELECT count(*) FROM linggan_ai_batch)<>4
  OR (SELECT count(*) FROM linggan_ai_batch_item)<>54
  OR (SELECT count(*) FROM linggan_model_egress_event)<>4
  OR to_regclass('public.linggan_content_understanding_request') IS NOT NULL
 THEN RAISE EXCEPTION 'populated_upgrade_baseline_invalid'; END IF;
END $$;
SQL
  psql_in_container -Atc 'SELECT row_to_json(snapshot) FROM upgrade_proof.snapshot()' > "$proof_dir/upgrade-before.jsonl"
  migrate_before_insights > "$proof_dir/upgrade-0293.log" 2>&1
  psql_in_container -Atc 'SELECT row_to_json(snapshot) FROM upgrade_proof.snapshot(true)' > "$proof_dir/main-before.jsonl"
  migrate > "$proof_dir/upgrade-apply.log" 2>&1
  psql_in_container -Atc 'SELECT row_to_json(snapshot) FROM upgrade_proof.snapshot(true)' > "$proof_dir/main-after.jsonl"
  cmp "$proof_dir/main-before.jsonl" "$proof_dir/main-after.jsonl"
  psql_in_container -Atc 'SELECT row_to_json(snapshot) FROM upgrade_proof.snapshot()' > "$proof_dir/upgrade-after.jsonl"
  cmp "$proof_dir/upgrade-before.jsonl" "$proof_dir/upgrade-after.jsonl"
  psql_in_container > "$proof_dir/upgrade-assertions.log" 2>&1 <<'SQL'
DO $$ BEGIN
 IF NOT EXISTS(SELECT FROM upgrade_proof.original_embedding old
  JOIN linggan_ai_task_setting s ON s.task_key='comment_embedding' AND s.revision=old.revision+1
  JOIN linggan_ai_task t USING(task_key)
  JOIN linggan_ai_task_config c ON c.task_config_ref=s.current_config_ref
  WHERE t.handler_contract='comment-embedding.local-wemm.v1' AND t.lifecycle='active'
  AND c.execution_contract=t.handler_contract AND c.budget_mode='unconfigured'
  AND EXISTS(SELECT FROM linggan_ai_task_config WHERE task_config_ref=old.current_config_ref))
 OR (SELECT count(*) FROM linggan_ai_failure_code WHERE code IN ('topic_assignment_unit_invalid',
  'topic_assignment_source_missing','topic_assignment_source_invalid','topic_work_research_points_invalid',
  'topic_work_research_points_withheld'))<>5
 OR NOT EXISTS(SELECT FROM collection_platform_dispatch_policy WHERE platform='douyin' AND concurrent_cap=1)
 OR NOT EXISTS(SELECT FROM linggan_ai_task_setting s JOIN linggan_ai_control ctl USING(task_key)
  JOIN linggan_ai_task_config c ON c.task_config_ref=s.current_config_ref
  JOIN linggan_ai_prompt_version v ON v.version_ref=c.prompt_version_ref
  JOIN linggan_skill_binding b ON b.activation_config_ref=c.task_config_ref
  JOIN linggan_ai_task_round_state r ON r.task_key=s.task_key
  WHERE s.task_key='topic_work_research_points' AND NOT ctl.enabled AND c.budget_mode='unconfigured'
    AND c.execution_contract='topic-map.work-research-points.v1' AND v.version_no=1)
 THEN RAISE EXCEPTION 'expected_main_seed_or_history_missing'; END IF;
 IF (SELECT count(*) FROM linggan_ai_task WHERE lifecycle='retired' AND task_key IN
  ('topic_research_extract_review','topic_research_resolve','topic_research_resolve_review'))<>3
 THEN RAISE EXCEPTION 'topic_review_stages_not_retired'; END IF;
 IF EXISTS(SELECT row FROM upgrade_proof.topic_prompts EXCEPT SELECT to_jsonb(p) FROM linggan_ai_prompt_version p)
  OR EXISTS(SELECT row FROM upgrade_proof.topic_configs EXCEPT SELECT to_jsonb(c) FROM linggan_ai_task_config c)
  OR EXISTS(SELECT 1 FROM upgrade_proof.topic_settings old LEFT JOIN linggan_ai_task_setting current USING(task_key)
    WHERE current.task_key IS NULL OR current.revision < old.revision OR NOT EXISTS (SELECT 1 FROM linggan_ai_task_config c WHERE c.task_config_ref=old.current_config_ref))
 THEN RAISE EXCEPTION 'topic_history_not_preserved'; END IF;
 IF NOT EXISTS(SELECT 1 FROM linggan_ai_task WHERE task_key='note_interpretation' AND lifecycle='retired')
  OR NOT EXISTS(SELECT 1 FROM linggan_ai_control WHERE task_key='note_interpretation' AND NOT enabled AND reason='task_retired')
  OR (SELECT count(*) FROM linggan_ai_batch b JOIN linggan_ai_batch_control c USING(batch_ref)
    WHERE b.task_key='note_interpretation' AND c.state='cancelled') <> 2
  OR NOT EXISTS(SELECT 1 FROM linggan_ai_batch b JOIN linggan_ai_batch_control c USING(batch_ref)
    WHERE b.task_key='note_interpretation' AND c.stop_reason='human_cancelled')
  OR (SELECT count(*) FROM linggan_ai_batch b JOIN linggan_ai_batch_control c USING(batch_ref)
    JOIN linggan_ai_batch_item i USING(batch_ref) JOIN linggan_ai_batch_item_control ic USING(item_ref)
    WHERE b.task_key='note_interpretation' AND c.state='cancelled' AND c.cancel_requested
      AND c.last_round_no=(b.item_count+49)/50 AND ic.state='cancelled' AND ic.failure_code='task_retired') <> 52
 THEN RAISE EXCEPTION 'retired_task_not_settled'; END IF;
 IF (
  SELECT count(*) FROM linggan_ai_task_setting setting
  JOIN linggan_ai_task_config config ON config.task_config_ref=setting.current_config_ref
  JOIN linggan_ai_control control ON control.task_key=setting.task_key
  WHERE setting.task_key IN ('content_understanding','content_understanding_deep') AND NOT control.enabled
   AND config.model_config_ref IS NULL AND config.skill_version_ref IS NULL
   AND config.budget_mode='unconfigured'
 ) <> 2 THEN RAISE EXCEPTION 'new_task_was_enabled_or_configured'; END IF;
 IF EXISTS(SELECT 1 FROM linggan_model_egress_event WHERE task_key IN ('content_understanding','content_understanding_deep'))
  OR EXISTS(SELECT 1 FROM linggan_ai_batch WHERE task_key IN ('content_understanding','content_understanding_deep'))
  OR EXISTS(SELECT 1 FROM linggan_content_understanding_request)
  OR EXISTS(SELECT 1 FROM linggan_content_understanding_result)
  OR EXISTS(SELECT 1 FROM linggan_content_understanding_deep_request)
  OR EXISTS(SELECT 1 FROM linggan_content_understanding_deep)
  OR EXISTS(SELECT 1 FROM linggan_model_invocation)
 THEN RAISE EXCEPTION 'upgrade_created_work_or_egress'; END IF;
END $$;
SQL
  # 0298 is a required stop. Compare the intermediate database exactly above;
  # only the second, explicitly reconciled upgrade reaches the dispatcher.
  psql_in_container -Atc 'SELECT row_to_json(snapshot) FROM upgrade_proof.snapshot(false,true)' > "$proof_dir/upgrade-expected.jsonl"
  psql_in_container -Atc 'SELECT row_to_json(snapshot) FROM upgrade_proof.snapshot(true,true)' > "$proof_dir/main-expected.jsonl"
  LINGGAN_INSIGHTS_M4=reconciled migrate > "$proof_dir/upgrade-m4.log" 2>&1
  psql_in_container > "$proof_dir/dispatch-cutover.log" 2>&1 <<'SQL'
DO $$ BEGIN
 IF EXISTS(SELECT FROM pg_trigger WHERE tgname IN
  ('linggan_topic_g4_assignment_ready','linggan_topic_g4_definition_changed','linggan_topic_g4_binding_changed'))
  OR to_regprocedure('linggan_topic_g4_enqueue(uuid)') IS NOT NULL
  OR to_regclass('linggan_topic_g4_work_queue') IS NULL
  OR EXISTS(SELECT FROM insights_research_dispatch_approval)
  OR EXISTS(SELECT FROM insights_research_dispatch_job)
 THEN RAISE EXCEPTION 'single_research_dispatch_cutover_incomplete'; END IF;
END $$;
SQL
  migrate > "$proof_dir/upgrade-repeat.log" 2>&1
  psql_in_container -Atc 'SELECT row_to_json(snapshot) FROM upgrade_proof.snapshot()' > "$proof_dir/upgrade-repeat.jsonl"
  cmp "$proof_dir/upgrade-expected.jsonl" "$proof_dir/upgrade-repeat.jsonl"
  psql_in_container -Atc 'SELECT row_to_json(snapshot) FROM upgrade_proof.snapshot(true)' > "$proof_dir/main-repeat.jsonl"
  cmp "$proof_dir/main-expected.jsonl" "$proof_dir/main-repeat.jsonl"
  [[ "$(psql_in_container -Atc 'SELECT max(migration_id) FROM linggan_local_schema_migration')" == "$expected_head" ]] || exit 1
  python3 - "$proof_dir/result.json" <<'PY'
import json,sys
path=sys.argv[1]
with open(path) as f:result=json.load(f)
result.update(populatedUpgradePassed=True,baselineHead='0195_observation_transition_immutable',
    syntheticBatches=4,syntheticItems=54,syntheticEgressPermissions=4,
    scope='fresh, repeat and populated synthetic upgrade; no production data or external calls')
with open(path,'w') as f:json.dump(result,f,ensure_ascii=False,indent=2);f.write('\n')
PY
  echo 'Populated upgrade and repeat passed; scoped rows preserved, retired task settled, new tasks disabled and no work dispatched.'
fi
