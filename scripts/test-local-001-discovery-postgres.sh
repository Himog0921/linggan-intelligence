#!/usr/bin/env bash
set -euo pipefail
export LINGGAN_COLLECTION_UPGRADE_PHASE=governance

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$project_root"

# API media proofs intentionally use the same controlled local-media root as the delivery
# contract. Keep this isolated proof serial so one test's fixture cleanup cannot race another
# test's file assertion; callers may still request an even smaller explicit thread count.
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-1}"

proof_suffix="$(date -u +%Y%m%d%H%M%S)_$$_$(openssl rand -hex 4)"
proof_database="linggan_intelligence_local_001_${proof_suffix}"
proof_container="linggan-intelligence-local-001-proof-${proof_suffix}"
proof_volume="linggan-intelligence-local-001-proof-${proof_suffix}-data"
proof_user="local_001_proof_admin"
proof_password="$(openssl rand -hex 24)"
# 0075 起夹具里有 `CREATE EXTENSION vector`，裸 postgres 镜像装不了它，整套证明会在
# 应用迁移那一步就崩。评论研究那个脚本已经换成了带 pgvector 的基础镜像，这一套当时
# 漏了——于是 main 上 LOCAL-001 全套跑不起来。与那边同一个写法。
postgres_image="linggan-intelligence-postgres-pgvector:16.14-v0.8.0-r1"

[[ "$proof_database" =~ ^linggan_intelligence_local_001_[a-zA-Z0-9_]+$ ]] || { echo "unsafe proof database name" >&2; exit 1; }
[[ "$proof_container" =~ ^linggan-intelligence-local-001-proof-[a-zA-Z0-9_-]+$ ]] || { echo "unsafe proof container name" >&2; exit 1; }
[[ "$proof_volume" =~ ^linggan-intelligence-local-001-proof-[a-zA-Z0-9_-]+-data$ ]] || { echo "unsafe proof volume name" >&2; exit 1; }

if ! docker info >/dev/null 2>&1; then
  echo "LOCAL-001 PostgreSQL proof was not started: the Docker daemon is unavailable. No proof database, container, or volume was created." >&2
  exit 1
fi
"$project_root/scripts/runtime/build-pgvector-image.sh" --ensure

cleanup() {
  task_exit=$?
  trap - EXIT
  cleanup_failed=0
  if [[ "${proof_database_created:-0}" -eq 0 && "${proof_container_created:-0}" -eq 0 && "${proof_volume_created:-0}" -eq 0 ]]; then
    echo "LOCAL-001 PostgreSQL proof created no resources; cleanup was not required"
    exit "$task_exit"
  fi
  if [[ "${proof_database_created:-0}" -eq 1 ]]; then
    docker exec "$proof_container" dropdb --if-exists -U "$proof_user" "$proof_database" || cleanup_failed=1
    remaining="$(docker exec "$proof_container" psql -X -v ON_ERROR_STOP=1 -U "$proof_user" -d postgres -Atc "SELECT datname FROM pg_database WHERE datname = '$proof_database';")" || cleanup_failed=1
    [[ -z "$remaining" ]] || cleanup_failed=1
  fi
  [[ "${proof_container_created:-0}" -eq 0 ]] || docker rm -f "$proof_container" >/dev/null || cleanup_failed=1
  [[ "${proof_volume_created:-0}" -eq 0 ]] || docker volume rm "$proof_volume" >/dev/null || cleanup_failed=1
  [[ "$cleanup_failed" -eq 0 ]] || { echo "LOCAL-001 PostgreSQL proof cleanup failed" >&2; exit 1; }
  echo "LOCAL-001 PostgreSQL proof cleanup verified; isolated database, container, and volume were removed"
  exit "$task_exit"
}
trap cleanup EXIT

docker volume create "$proof_volume" >/dev/null
proof_volume_created=1
docker run -d --name "$proof_container" --mount "type=volume,source=$proof_volume,target=/var/lib/postgresql/data" --env POSTGRES_DB=postgres --env POSTGRES_USER="$proof_user" --env POSTGRES_PASSWORD="$proof_password" --publish 127.0.0.1::5432 "$postgres_image" >/dev/null
proof_container_created=1
for _ in {1..30}; do docker exec "$proof_container" pg_isready -U "$proof_user" -d postgres >/dev/null 2>&1 && break; sleep 1; done
docker exec "$proof_container" pg_isready -U "$proof_user" -d postgres >/dev/null
proof_port="$(docker port "$proof_container" 5432/tcp | sed -n 's/^127\.0\.0\.1:\([0-9][0-9]*\)$/\1/p')"
[[ "$proof_port" =~ ^[0-9]+$ ]] || { echo "isolated proof PostgreSQL did not expose a safe local port" >&2; exit 1; }
docker exec "$proof_container" createdb -U "$proof_user" "$proof_database"
proof_database_created=1
export LOCAL_001_PROOF_DATABASE_URL="postgresql://${proof_user}:${proof_password}@127.0.0.1:${proof_port}/${proof_database}"
# Collection Control predates the unified LOCAL-001 runner and its focused
# suites retain their explicit proof variable for direct invocation.  Point
# all aliases at this one disposable database so the full harness exercises
# the exact same migration ledger rather than silently skipping them.
export COLLECTION_CONTROL_PROOF_DATABASE_URL="$LOCAL_001_PROOF_DATABASE_URL"
export COLLECTION_DISPATCH_PROOF_DATABASE_URL="$LOCAL_001_PROOF_DATABASE_URL"
export SCOPE_001_PROOF_DATABASE_URL="$LOCAL_001_PROOF_DATABASE_URL"
cargo test -p linggan-evidence --test postgres --locked -- session_timezone_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- observation_record_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- local_discovery_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- local_producer_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- content_reobservation_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- material_projection_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- reply_requalification_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- domain_unification_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- domain_unification_cleanup_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- keyword_archive_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- queue_position_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- material_social_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- material_media_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- media_processing_concurrency_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- media_processor_requeue_postgres:: --ignored
# 真实 ffmpeg/ffprobe 与 media worker 二进制：无音轨／空音轨的 audio_extract 以观察结论收尾。
cargo test -p linggan-worker --test worker --locked -- audio_extract_absent_audio_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- creator_lifecycle_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- target_inspector_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- observation_target_dossier_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- collection_control_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- monitor_rule_slots_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- collection_control_runtime_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- collection_dispatch_sequence_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- runtime_readiness_postgres:: --ignored
cargo test -p linggan-evidence --test postgres --locked -- scheduler_tick_postgres:: --ignored
cargo test -p linggan-intelligence --test postgres --locked -- topic_workspace_postgres:: --ignored
# Browser proofs use their dedicated harnesses, which explicitly provide Playwright and
# synthetic browser fixtures. Collection's populated proof runs via
# COLLECTION_RUN_BROWSER_PROOF=1 scripts/test-collection-single-run-postgres.sh.
# Keep this LOCAL-001 pass focused on its API/DB proof; skipped browser cases are not passes.
# The WEB-REACT-001 browser proofs (settings, creators, evidence, operations) run in
# scripts/test-web-app-postgres.sh, the workbench proof in scripts/test-content-workbench-postgres.sh
# --browser; the two frontend previews are manual. Each refuses to run without its harness flag.
# topics_and_workspace_real_chain_browser_proof arrives with WEB-REACT-001 F (PR #441); skipping a
# name that is not present yet is a no-op, so either merge order keeps this pass green.
cargo test -p linggan-api --bin linggan-api --locked -- --ignored --skip browser_real_axum_postgres_previews_starts_and_stops_without_provider_dispatch --skip browser_real_axum_postgres_traces_comment_run_signal_problem_evidence --skip collection_single_run_browser_with_persisted_data --skip settings_page_real_chain_browser_proof --skip creators_page_real_chain_browser_proof --skip evidence_page_real_chain_browser_proof --skip operations_five_pages_real_chain_browser_proof --skip content_workbench_real_chain_browser_proof --skip readonly_collection_frontend_preview --skip manual_dossier_frontend_preview --skip topics_and_workspace_real_chain_browser_proof --skip ai_settings_skill_trial_real_chain_browser_proof --skip offline_preview_browser_main_path --skip dossier_v2_browser_proof --skip browser_real_axum_postgres_retired_commands_preserve_reading_and_human_post_usage --skip owned_manual_ocr_real_ui --skip owned_audit_ui_reads_and_appends_a_human_opinion
# AI trials, C0, note-material and retired-comment browser proofs run in Delivery/web;
# manual OCR and audit UI run in Delivery/ocr-audit with worker-seeded schemas. This database-only
# pass must not invoke those browser proofs without their dedicated guards and fixtures.
# worker 的启动/退出语义分两层：不需要数据库的那两条（缺地址必须失败、连不上不许装成空闲）
# 默认就跑；第三条要一个没有迁移台账的真实库，跟着 `--ignored` 走。
cargo test -p linggan-worker --test worker --locked -- startup_contract::
cargo test -p linggan-worker --test worker --locked -- startup_contract:: --ignored
echo "LOCAL-001 discovery PostgreSQL proof passed"
