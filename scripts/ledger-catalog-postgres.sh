#!/usr/bin/env bash
# Shared by the serial pg_stat_statements suites. Call only after validating
# the suite-specific resource names. Keep the resource flags for the EXIT trap.
cleanup_ledger_catalog_proof() {
  local task_exit=$? cleanup_failed=0 remaining
  trap - EXIT
  if [[ "${proof_database_created:-0}" -eq 0 && "${proof_container_created:-0}" -eq 0 && "${proof_volume_created:-0}" -eq 0 ]]; then
    echo "${proof_label} PostgreSQL proof created no resources; cleanup was not required"
    exit "$task_exit"
  fi
  if [[ "${proof_database_created:-0}" -eq 1 ]]; then
    docker exec "$proof_container" dropdb --if-exists -U "$proof_user" "$proof_database" || cleanup_failed=1
    remaining="$(docker exec "$proof_container" psql -X -v ON_ERROR_STOP=1 -U "$proof_user" -d postgres -Atc "SELECT datname FROM pg_database WHERE datname = '$proof_database';")" || cleanup_failed=1
    [[ -z "$remaining" ]] || cleanup_failed=1
  fi
  [[ "${proof_container_created:-0}" -eq 0 ]] || docker rm -f "$proof_container" >/dev/null || cleanup_failed=1
  [[ "${proof_volume_created:-0}" -eq 0 ]] || docker volume rm "$proof_volume" >/dev/null || cleanup_failed=1
  [[ "$cleanup_failed" -eq 0 ]] || { echo "${proof_label} PostgreSQL proof cleanup failed" >&2; exit 1; }
  echo "${proof_label} PostgreSQL proof cleanup verified; isolated database, container, and volume were removed"
  exit "$task_exit"
}

start_ledger_catalog_proof() {
  proof_label="$1"
  # Proof migrations and WAL need headroom on the host volume that backs Docker.
  # Fail before creating resources rather than relying on a sparse Docker disk to grow.
  proof_free_kib="$(df -Pk "$project_root" | awk 'NR == 2 {print $4}')"
  if [[ ! "$proof_free_kib" =~ ^[0-9]+$ || "$proof_free_kib" -lt 2097152 ]]; then
    echo "${proof_label} proof requires at least 2 GiB free on the host; no resources were created" >&2
    exit 1
  fi

  if ! docker info >/dev/null 2>&1; then
    echo "${proof_label} PostgreSQL proof was not started: the Docker daemon is unavailable. No proof database, container, or volume was created." >&2
    exit 1
  fi
  "$project_root/scripts/runtime/build-pgvector-image.sh" --ensure

  trap cleanup_ledger_catalog_proof EXIT
  printf '%s proof resources: database=%s container=%s volume=%s\n' "$proof_label" "$proof_database" "$proof_container" "$proof_volume"

  docker volume create "$proof_volume" >/dev/null
  proof_volume_created=1
  docker run -d --name "$proof_container" --mount "type=volume,source=$proof_volume,target=/var/lib/postgresql/data" --env POSTGRES_DB=postgres --env POSTGRES_USER="$proof_user" --env POSTGRES_PASSWORD="$proof_password" --publish 127.0.0.1::5432 "$postgres_image" -c shared_preload_libraries=pg_stat_statements -c max_wal_size=128MB -c min_wal_size=32MB >/dev/null
  proof_container_created=1
  # initdb temporarily accepts Unix-socket connections before restarting the final server.
  # Wait on TCP so that temporary readiness cannot make createdb race that restart.
  for _ in {1..30}; do docker exec "$proof_container" pg_isready -h 127.0.0.1 -U "$proof_user" -d postgres >/dev/null 2>&1 && break; sleep 1; done
  docker exec "$proof_container" pg_isready -h 127.0.0.1 -U "$proof_user" -d postgres >/dev/null
  proof_port="$(docker port "$proof_container" 5432/tcp | sed -n 's/^127\.0\.0\.1:\([0-9][0-9]*\)$/\1/p')"
  [[ "$proof_port" =~ ^[0-9]+$ ]] || { echo "isolated proof PostgreSQL did not expose a safe local port" >&2; exit 1; }
  docker exec "$proof_container" createdb -U "$proof_user" "$proof_database"
  proof_database_created=1
  docker exec "$proof_container" psql -X -v ON_ERROR_STOP=1 -U "$proof_user" -d "$proof_database" -c "CREATE EXTENSION pg_stat_statements" >/dev/null
  export LOCAL_001_PROOF_DATABASE_URL="postgresql://${proof_user}:${proof_password}@127.0.0.1:${proof_port}/${proof_database}"
}

# The legacy comment_study_rebuild_postgres target was retired. Exercise the
# current source gate, study start and schema alongside the public reads.
run_comment_catalog_proofs() {
  local suite
  local suites=(
    comment_study_read_performance_postgres
    comment_study_catalog_read_postgres
    comment_study_work_catalog_postgres
    comment_study_inspection_postgres
    comment_study_p1_closure_postgres
    comment_study_catalog_postgres
    comment_study_start_postgres
    comment_understanding_schema_postgres
  )
  for suite in "${suites[@]}"; do
    cargo_proof -p linggan-intelligence --test postgres --locked -- "${suite}::" --ignored --nocapture --test-threads=1
  done
}
