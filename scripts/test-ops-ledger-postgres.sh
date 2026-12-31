#!/usr/bin/env bash
set -euo pipefail
export LINGGAN_COLLECTION_UPGRADE_PHASE=governance

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$project_root"
source "$project_root/scripts/cargo-proof.sh"
source "$project_root/scripts/ledger-catalog-postgres.sh"

cargo_proof -p linggan-intelligence --lib --locked -- ops_ledger
cargo_proof -p linggan-intelligence --test postgres --locked -- \
  ops_ledger_import_postgres::full_schema_fixtures_record_the_actual_ops_ledger_migration_digest --exact
cargo_proof -p linggan-api --locked -- ops shell
npm --prefix apps/web test -- src/pages/ops

# Statement counters are database-wide. Keep all proof suites serial; a caller
# cannot raise this and introduce races between reset/measurement windows.
export RUST_TEST_THREADS=1

proof_suffix="$(date -u +%Y%m%d%H%M%S)_$$_$(openssl rand -hex 4)"
proof_database="linggan_intelligence_ops_ledger_${proof_suffix}"
proof_container="linggan-intelligence-ops-ledger-proof-${proof_suffix}"
proof_volume="linggan-intelligence-ops-ledger-proof-${proof_suffix}-data"
proof_user="ops_ledger_proof_admin"
proof_password="$(openssl rand -hex 24)"
# The material fixture requires vector; reuse the pinned local proof image.
postgres_image="linggan-intelligence-postgres-pgvector:16.14-v0.8.0-r1"

[[ "$proof_database" =~ ^linggan_intelligence_ops_ledger_[a-zA-Z0-9_]+$ ]] || { echo "unsafe proof database name" >&2; exit 1; }
[[ "$proof_container" =~ ^linggan-intelligence-ops-ledger-proof-[a-zA-Z0-9_-]+$ ]] || { echo "unsafe proof container name" >&2; exit 1; }
[[ "$proof_volume" =~ ^linggan-intelligence-ops-ledger-proof-[a-zA-Z0-9_-]+-data$ ]] || { echo "unsafe proof volume name" >&2; exit 1; }

start_ledger_catalog_proof OPS-MIGRATION-001
# Synthetic exports only; real operation exports never enter this proof.
cargo_proof -p linggan-intelligence --test postgres --locked -- ops_ledger_import_postgres:: --ignored --nocapture --test-threads=1
cargo_proof -p linggan-intelligence --test postgres --locked -- ops_ledger_read_postgres:: --ignored --nocapture --test-threads=1
cargo_proof -p linggan-intelligence --test postgres --locked -- ops_overview_postgres:: --ignored --nocapture --test-threads=1
cargo_proof -p linggan-intelligence --lib --locked ops_content_lens::taxonomy::tests::definitions_and_shared_publication_example -- --ignored --exact
cargo_proof -p linggan-intelligence --lib --locked ops_content_lens::taxonomy::tests::snapshot_test::snapshot_generation_reuses_input_and_preserves_frozen_members -- --ignored --exact
cargo_proof -p linggan-intelligence --lib --locked ops_content_lens::taxonomy::tests::snapshot_test::native_refresh_tracks_pending_and_reactivates_prior_snapshot -- --ignored --exact
cargo_proof -p linggan-intelligence --lib --locked ops_content_lens::label::tests::blind_payload_and_atomic_output_contract -- --exact
AI_FOUNDATION_PROOF_NODE="$(command -v node)" LINGGAN_OPS_CONTENT_LENS=enabled cargo_proof -p linggan-intelligence --lib --locked ops_content_lens::label::tests::own_titles_stay_review_only_even_with_endpoint_permission -- --ignored --exact
cargo_proof -p linggan-api --locked --bins -- ops_auth_tests::title_run_route_respects_flag_and_admin_session --ignored
echo "OPS-MIGRATION-001 PostgreSQL proof passed"
