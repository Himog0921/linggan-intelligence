#!/usr/bin/env bash
set -euo pipefail
export LINGGAN_COLLECTION_UPGRADE_PHASE=governance

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$project_root"
source "$project_root/scripts/cargo-proof.sh"
source "$project_root/scripts/ledger-catalog-postgres.sh"

cargo_proof -p linggan-intelligence --test postgres --locked -- \
  comment_like_library_postgres::full_schema_fixtures_record_the_actual_like_migration_digest --exact

# Statement counters are database-wide. Keep all proof suites serial; a caller
# cannot raise this and introduce races between reset/measurement windows.
export RUST_TEST_THREADS=1

proof_suffix="$(date -u +%Y%m%d%H%M%S)_$$_$(openssl rand -hex 4)"
proof_database="linggan_intelligence_like_library_${proof_suffix}"
proof_container="linggan-intelligence-comment-like-library-proof-${proof_suffix}"
proof_volume="linggan-intelligence-comment-like-library-proof-${proof_suffix}-data"
proof_user="like_library_proof_admin"
proof_password="$(openssl rand -hex 24)"
# The material fixture requires vector; reuse the pinned local proof image.
postgres_image="linggan-intelligence-postgres-pgvector:16.14-v0.8.0-r1"

[[ "$proof_database" =~ ^linggan_intelligence_like_library_[a-zA-Z0-9_]+$ ]] || { echo "unsafe proof database name" >&2; exit 1; }
[[ "$proof_container" =~ ^linggan-intelligence-comment-like-library-proof-[a-zA-Z0-9_-]+$ ]] || { echo "unsafe proof container name" >&2; exit 1; }
[[ "$proof_volume" =~ ^linggan-intelligence-comment-like-library-proof-[a-zA-Z0-9_-]+-data$ ]] || { echo "unsafe proof volume name" >&2; exit 1; }

start_ledger_catalog_proof COMMENT-LIKE-LIBRARY-001
cargo_proof -p linggan-intelligence --test postgres --locked -- comment_like_library_postgres:: --ignored --nocapture --test-threads=1
run_comment_catalog_proofs
echo "COMMENT-LIKE-LIBRARY-001 PostgreSQL proof passed"
