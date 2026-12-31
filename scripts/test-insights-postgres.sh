#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$project_root"

proof_suffix="$(date -u +%Y%m%d%H%M%S)_$$_$(openssl rand -hex 4)"
proof_database="linggan_intelligence_proof_${proof_suffix}"
proof_container="linggan-intelligence-insights-proof-${proof_suffix}"
proof_volume="linggan-intelligence-insights-proof-${proof_suffix}-data"
proof_user="insights_proof_admin"
proof_password="$(openssl rand -hex 24)"
postgres_image="linggan-intelligence-postgres-pgvector:16.14-v0.8.0-r1"

if [[ ! "$proof_database" =~ ^linggan_intelligence_proof_[0-9]{14}_[0-9]+_[0-9a-f]{8}$ ]] \
  || [[ ! "$proof_container" =~ ^linggan-intelligence-insights-proof-[0-9]{14}_[0-9]+_[0-9a-f]{8}$ ]] \
  || [[ ! "$proof_volume" =~ ^linggan-intelligence-insights-proof-[0-9]{14}_[0-9]+_[0-9a-f]{8}-data$ ]]; then
  echo "unsafe proof resource name" >&2
  exit 1
fi

"$project_root/scripts/runtime/build-pgvector-image.sh" --ensure

container_created=0
proof_database_created=0
volume_created=0

cleanup() {
  task_exit=$?
  trap - EXIT
  cleanup_failed=0

  if [[ "$proof_database_created" -eq 1 ]]; then
    if ! docker exec "$proof_container" dropdb --if-exists -U "$proof_user" "$proof_database"; then
      echo "proof database cleanup failed" >&2
      cleanup_failed=1
    fi

    if ! remaining_proof_database="$(docker exec "$proof_container" psql -X -v ON_ERROR_STOP=1 -U "$proof_user" -d postgres -Atc "SELECT datname FROM pg_database WHERE datname = '$proof_database';")"; then
      echo "proof database cleanup verification failed" >&2
      cleanup_failed=1
    elif [[ -n "$remaining_proof_database" ]]; then
      echo "proof database still exists after cleanup" >&2
      cleanup_failed=1
    fi
  fi

  if [[ "$container_created" -eq 1 ]] && ! docker rm -f "$proof_container" >/dev/null; then
    echo "proof container cleanup failed" >&2
    cleanup_failed=1
  fi

  if [[ "$volume_created" -eq 1 ]] && ! docker volume rm "$proof_volume" >/dev/null; then
    echo "proof volume cleanup failed" >&2
    cleanup_failed=1
  fi


  if [[ "$cleanup_failed" -ne 0 ]]; then
    exit 1
  fi

  echo "Insights PostgreSQL proof cleanup verified; isolated proof database, container, and volume were removed"
  exit "$task_exit"
}
trap cleanup EXIT

docker volume create "$proof_volume" >/dev/null
volume_created=1

docker run -d \
  --name "$proof_container" \
  --mount "type=volume,source=$proof_volume,target=/var/lib/postgresql/data" \
  --env "POSTGRES_DB=postgres" \
  --env "POSTGRES_USER=$proof_user" \
  --env "POSTGRES_PASSWORD=$proof_password" \
  --publish 127.0.0.1::5432 \
  "$postgres_image" >/dev/null
container_created=1

for attempt in {1..30}; do
  if docker exec "$proof_container" pg_isready -h 127.0.0.1 -U "$proof_user" -d postgres >/dev/null 2>&1; then
    break
  fi
  sleep 1
done
if ! docker exec "$proof_container" pg_isready -h 127.0.0.1 -U "$proof_user" -d postgres >/dev/null 2>&1; then
  echo "isolated proof PostgreSQL did not become ready" >&2
  exit 1
fi

proof_port="$(docker port "$proof_container" 5432/tcp | sed -n 's/^127\.0\.0\.1:\([0-9][0-9]*\)$/\1/p')"
if [[ ! "$proof_port" =~ ^[0-9]+$ ]]; then
  echo "isolated proof PostgreSQL did not expose a safe local port" >&2
  exit 1
fi

docker exec "$proof_container" createdb -U "$proof_user" "$proof_database"
proof_database_created=1
export LOCAL_001_PROOF_DATABASE_URL="postgresql://${proof_user}:${proof_password}@127.0.0.1:${proof_port}/${proof_database}"

cargo test -p linggan-intelligence --test postgres --locked -- material_time_postgres:: insights_projection_postgres:: --ignored --test-threads=1
cargo test -p linggan-intelligence --lib --locked -- insights::
cargo test -p linggan-intelligence --test postgres --locked -- insights_research_schedule_postgres:: insights_research_write_postgres:: insights_research_read_postgres:: --ignored --test-threads=1
cargo test -p linggan-api --bin linggan-api --locked -- --ignored --test-threads=1 \
    local_web::insights_research_tests::research_contract \
    local_web::insights_research_tests::g1_16_g1_18_work_summaries_require_member_scope_and_remain_read_only \
    local_web::insights_research_tests::writing_plans::research_contract
cargo test -p linggan-api --bin linggan-api --locked insights_research_tests::materials:: -- --ignored --test-threads=1
cargo test -p linggan-api --bin linggan-api --locked insights_research_tests::editorial::research_contract -- --ignored --test-threads=1
cargo test -p linggan-intelligence --lib --locked -- --ignored --test-threads=1 insights::research::topics:: insights::research::composition::
cargo test -p linggan-intelligence --lib --locked -- --ignored --test-threads=1 insights::research::channel_b::tests::
cargo test -p linggan-intelligence --lib --locked -- --ignored --test-threads=1 insights::research::reader_assets::tests::
LINGGAN_COLLECTION_UPGRADE_PHASE=governance cargo test -p linggan-intelligence --test postgres --locked -- insights_comments_postgres:: --ignored --test-threads=1
cargo test -p linggan-intelligence --test postgres --locked -- \
    comment_study_catalog_read_postgres:: comment_study_start_postgres:: --ignored --test-threads=1
cargo test -p linggan-intelligence --test postgres --locked \
    -- --ignored --exact content_workbench_ai_postgres::ledger_citations_and_published_revisions_are_manual_only --test-threads=1
cargo test -p linggan-intelligence --test postgres --locked \
    -- --ignored --exact content_workbench_sources_postgres::creator_context_works_and_comments_stay_out_of_the_creation_source_directories --test-threads=1
cargo test -p linggan-intelligence --test postgres --locked \
    -- --ignored --exact content_workbench_sources_postgres::reference_role_cannot_borrow_another_domains_primary_comment_access --test-threads=1
cargo test -p linggan-intelligence --test postgres --locked \
    -- --ignored --exact topic_map_postgres::complete_canonical_map_dedup_unknown_history_and_idempotent_alternative --test-threads=1
cargo test -p linggan-intelligence --lib --locked operations_publications_drive_own_coverage -- --ignored --test-threads=1
cargo test -p linggan-api --bin linggan-api --locked topic_import_and_read_compose_exact_work_resources_without_copying_them -- --ignored --test-threads=1
cargo test -p linggan-evidence --test postgres --locked \
    -- --ignored --exact media_processing_concurrency_postgres::first_party_video_is_never_leased_for_asr_but_thumbnail_remains_available --test-threads=1
cargo test -p linggan-evidence --test postgres --locked \
    -- --ignored --exact creator_discovery_postgres::profile_only_author_uses_the_shared_as_of_owner --test-threads=1
cargo test -p linggan-evidence --test postgres --locked \
    -- --ignored --exact creator_discovery_postgres::author_name_projection_keeps_sourced_names_and_unknowns --test-threads=1
cargo test -p linggan-evidence --test postgres --locked \
    -- material_projection_postgres:: --ignored --test-threads=1
# These existing dispatch tests use synthetic identities and the governance-stage fixture, as in
# the repository's collection proof runners; no producer or platform connection is started.
LINGGAN_COLLECTION_UPGRADE_PHASE=governance \
  cargo test -p linggan-evidence --test postgres --locked \
    -- content_reobservation_postgres:: --ignored --test-threads=1
cargo test -p linggan-evidence --test postgres --locked \
    -- --ignored --exact corpus_performance_postgres::keyset_snapshot_search_and_scan_budget_remain_bounded --test-threads=1
cargo test -p linggan-intelligence --test postgres --locked \
    -- comment_study_inspection_postgres:: --ignored --test-threads=1
cargo test -p linggan-intelligence --test postgres --locked \
    -- --ignored --exact target_inspection_postgres::creator_context_works_are_not_similar_old_works_of_the_observed_creator --test-threads=1
cargo test -p linggan-intelligence --test postgres --locked \
    -- --ignored --exact target_inspection_postgres::keyword_round_membership_and_exact_observation_changes_preserve_cutoff --test-threads=1
mkdir -p "$project_root/artifacts/private/insights-api-fixtures"
proof_media_dir="$(mktemp -d "$project_root/artifacts/private/insights-api-fixtures/${proof_suffix}.XXXXXXXX")"
chmod 700 "$proof_media_dir"
LINGGAN_LOCAL_MEDIA_ROOT="$proof_media_dir" \
  cargo test -p linggan-api --locked malformed_discovery_cannot_break_detail_or_supply_reobservation_authority \
    -- --ignored --test-threads=1
source "$project_root/scripts/cargo-proof.sh"
export LINGGAN_LOCAL_MEDIA_ROOT="$proof_media_dir"
cargo_proof -p linggan-intelligence --locked --test postgres -- insights_supply_postgres:: --ignored --test-threads=1
cargo_proof -p linggan-intelligence --locked --test postgres -- insights_direct_research_append_postgres:: --ignored --test-threads=1
cargo_proof -p linggan-intelligence --locked --example insights_historical_backfill -- --test-threads=1
cargo_proof -p linggan-intelligence --locked --lib -- --ignored --test-threads=1 insights::research::supply::tests::
# Explicit SDK proofs require the existing pi-adapter dependencies and a local Node.
# Endpoints bind to loopback and use synthetic credentials, never a configured model.
if [[ "${INSIGHTS_RESEARCH_SDK_PROOF:-0}" == 1 ]]; then
  export AI_FOUNDATION_PROOF_NODE="$(command -v node)"
  cargo_proof -p linggan-intelligence --locked --test postgres -- insights_work_lane_postgres:: --ignored --test-threads=1
  cargo_proof -p linggan-intelligence --locked --lib -- --ignored --test-threads=1 insights::research::channel_b::production_tests:: insights::research::dispatch::tests::
fi
echo "Synthetic API media fixtures retained: $proof_media_dir"

echo "Insights and shared corpus PostgreSQL proof passed"
