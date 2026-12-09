#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$project_root"

"$project_root/scripts/setup-local-env.sh" >/dev/null
set -a
# shellcheck disable=SC1091
source "$project_root/.env"
set +a

if [[ "${POSTGRES_PASSWORD:-}" == replace-* || "${#POSTGRES_PASSWORD}" -lt 24 ]]; then
  echo "POSTGRES_PASSWORD must be a non-placeholder local secret with at least 24 characters" >&2
  exit 1
fi

if [[ "${POSTGRES_USER:-}" != "linggan_dev_admin" || -z "${DATABASE_ADMIN_URL:-}" ]]; then
  echo "local environment must use linggan_dev_admin and DATABASE_ADMIN_URL" >&2
  exit 1
fi

"$project_root/scripts/dev-db.sh" up >/dev/null
proof_suffix="$(openssl rand -hex 8)"
proof_database="linggan_intelligence_runtime_proof_${proof_suffix}"
proof_directory="$(mktemp -d "${TMPDIR:-/tmp}/linggan-local-runtime-proof.XXXXXX")"
proof_port="$((31000 + $(printf '%d' "0x${proof_suffix:0:4}") % 1000))"
repair_project="linggan-runtime-repair-proof-${proof_suffix}"
repair_compose="$proof_directory/repair-compose.yaml"
repair_old_password="$(openssl rand -hex 24)"
export RUNTIME_PROOF_OLD_PASSWORD="$repair_old_password"
server_pid=""
real_docker="$(command -v docker)"
docker_argv_guard_directory="$proof_directory/docker-argv-guard"

if lsof -nP -iTCP:"$proof_port" -sTCP:LISTEN >/dev/null 2>&1; then
  echo "runtime proof port ${proof_port} is already in use; retry the proof without interrupting that process" >&2
  exit 1
fi

cleanup() {
  local exit_code=$?
  if [[ -n "${ops_sync_proof_runtime:-}" ]]; then rm -f "$ops_sync_proof_runtime/.env"; fi
  if [[ -n "$server_pid" ]] && kill -0 "$server_pid" 2>/dev/null; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  docker compose exec -T postgres psql -X -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres \
    -c "DROP DATABASE IF EXISTS ${proof_database};" >/dev/null || exit_code=1
  if docker compose exec -T postgres psql -X -v ON_ERROR_STOP=1 -At -U "$POSTGRES_USER" -d postgres \
    -c "SELECT 1 FROM pg_database WHERE datname = '${proof_database}';" | grep -qx '1'; then
    echo "runtime proof database cleanup failed" >&2
    exit_code=1
  fi
  if [[ -f "$repair_compose" ]]; then
    COMPOSE_FILE="$repair_compose" COMPOSE_PROJECT_NAME="$repair_project" \
      RUNTIME_PROOF_OLD_PASSWORD="$repair_old_password" \
      docker compose down --volumes --remove-orphans >/dev/null || exit_code=1
  fi
  if [[ "$exit_code" -ne 0 && "${KEEP_RUNTIME_PROOF_ARTIFACTS:-0}" == "1" ]]; then
    echo "runtime proof artifacts preserved at $proof_directory" >&2
  else
    rm -rf "$proof_directory"
  fi
  exit "$exit_code"
}
trap cleanup EXIT INT TERM

launchctl_guard_directory="$proof_directory/launchctl-guard"
mkdir -p "$launchctl_guard_directory"
cat > "$launchctl_guard_directory/launchctl" <<'EOF'
#!/usr/bin/env sh
echo "simulated launchctl query failure" >&2
exit 1
EOF
cat > "$launchctl_guard_directory/docker" <<'EOF'
#!/usr/bin/env sh
echo "Docker must not be reached after an unknown launchctl result" >&2
exit 97
EOF
chmod 700 "$launchctl_guard_directory/launchctl" "$launchctl_guard_directory/docker"
if PATH="$launchctl_guard_directory:$PATH" "$project_root/scripts/local-runtime.sh" migrate \
  >"$proof_directory/migrate-launchctl-failure.log" 2>&1; then
  echo "runtime proof expected an unknown launchctl result to stop persistent migration" >&2
  exit 1
fi
if ! grep -q 'cannot confirm com.linggan-intelligence.local-runtime is stopped' \
  "$proof_directory/migrate-launchctl-failure.log"; then
  cat "$proof_directory/migrate-launchctl-failure.log" >&2
  echo "persistent migration did not fail closed on the launchctl query error" >&2
  exit 1
fi
if grep -q 'Docker must not be reached' "$proof_directory/migrate-launchctl-failure.log"; then
  cat "$proof_directory/migrate-launchctl-failure.log" >&2
  echo "persistent migration reached Docker before rejecting the unknown launchctl result" >&2
  exit 1
fi

compose_client_authentication() {
  local password="$1"
  printf '%s\n' "$password" | docker compose run --rm --no-deps -T postgres sh -ceu '
    IFS= read -r database_password
    case "$database_password" in
      ""|*[!0-9a-f]*)
        echo "proof password must be a hex local secret" >&2
        exit 1
        ;;
    esac
    PGPASSWORD="$database_password" exec psql -X -v ON_ERROR_STOP=1 -h postgres \
      -U linggan_dev_admin -d "$1" -c "SELECT 1;"
  ' sh "$POSTGRES_DB"
}

require_no_password_in_docker_argv_contract() {
  if rg -n -- '-e[[:space:]]+"?(PGPASSWORD|LINGGAN_REPAIR_PASSWORD)=' \
    "$project_root/scripts/local-runtime.sh" "$project_root/scripts/test-local-runtime.sh"; then
    echo "runtime proof found a password-bearing Docker CLI argument in source" >&2
    exit 1
  fi
}

install_docker_argv_guard() {
  mkdir -p "$docker_argv_guard_directory"
  cat > "$docker_argv_guard_directory/docker" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

for argument in "$@"; do
  if [[ "$argument" == *"${LINGGAN_RUNTIME_FORBIDDEN_DOCKER_ARG_SECRET:?}"* ]]; then
    echo "runtime proof found a password in Docker CLI arguments" >&2
    exit 97
  fi
done

exec "${LINGGAN_RUNTIME_REAL_DOCKER:?}" "$@"
EOF
  chmod 700 "$docker_argv_guard_directory/docker"
}

require_password_repair_uses_current_env() {
  cat > "$repair_compose" <<EOF
services:
  postgres:
    image: postgres:16.14-bookworm@sha256:64154d0babcb1741988719e703419af0382b19953706149f9872fbd0f438efa8
    environment:
      POSTGRES_DB: ${POSTGRES_DB}
      POSTGRES_USER: ${POSTGRES_USER}
      POSTGRES_PASSWORD: \${RUNTIME_PROOF_OLD_PASSWORD}
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U \$\${POSTGRES_USER} -d \$\${POSTGRES_DB}"]
      interval: 1s
      timeout: 3s
      retries: 30
    volumes:
      - repair-proof-data:/var/lib/postgresql/data
volumes:
  repair-proof-data:
EOF

  COMPOSE_FILE="$repair_compose" COMPOSE_PROJECT_NAME="$repair_project" \
    RUNTIME_PROOF_OLD_PASSWORD="$repair_old_password" \
    docker compose up -d --wait postgres >/dev/null

  if COMPOSE_FILE="$repair_compose" COMPOSE_PROJECT_NAME="$repair_project" \
    compose_client_authentication "$POSTGRES_PASSWORD" >/dev/null 2>&1; then
    echo "runtime proof expected the isolated container old password to reject the current .env password before repair" >&2
    exit 1
  fi

  install_docker_argv_guard
  COMPOSE_FILE="$repair_compose" COMPOSE_PROJECT_NAME="$repair_project" \
    RUNTIME_PROOF_OLD_PASSWORD="$repair_old_password" \
    PATH="$docker_argv_guard_directory:$PATH" \
    LINGGAN_RUNTIME_FORBIDDEN_DOCKER_ARG_SECRET="$POSTGRES_PASSWORD" \
    LINGGAN_RUNTIME_REAL_DOCKER="$real_docker" \
    "$project_root/scripts/local-runtime.sh" repair-password >/dev/null

  if COMPOSE_FILE="$repair_compose" COMPOSE_PROJECT_NAME="$repair_project" \
    compose_client_authentication "$repair_old_password" >/dev/null 2>&1; then
    echo "runtime proof expected the isolated container old password to stop working after repair" >&2
    exit 1
  fi

  COMPOSE_FILE="$repair_compose" COMPOSE_PROJECT_NAME="$repair_project" \
    compose_client_authentication "$POSTGRES_PASSWORD" >/dev/null

  COMPOSE_FILE="$repair_compose" COMPOSE_PROJECT_NAME="$repair_project" \
    RUNTIME_PROOF_OLD_PASSWORD="$repair_old_password" \
    docker compose down --volumes --remove-orphans >/dev/null
}

require_no_password_in_docker_argv_contract
require_password_repair_uses_current_env

docker compose exec -T postgres psql -X -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres \
  -c "CREATE DATABASE ${proof_database};" >/dev/null

# A fresh database traverses the historical scaffold inside migrate and retires it
# in the same ordered migration chain. Repeating migrate cannot recreate old tables.
"$project_root/scripts/local-runtime.sh" --database "$proof_database" migrate
"$project_root/scripts/local-runtime.sh" --database "$proof_database" migrate
legacy_count="$(docker compose exec -T postgres psql -X -v ON_ERROR_STOP=1 -At \
  -U "$POSTGRES_USER" -d "$proof_database" \
  -c "SELECT count(*) FROM information_schema.tables WHERE table_schema='public' AND table_name LIKE 'linggan_comment_study_%';")"
[[ "$legacy_count" == 0 ]] || { echo 'Retired Comment Study tables were recreated' >&2; exit 1; }

# Exercise the host administrator command against the disposable database. The
# inherited runtime configuration must not override the selected proof database.
ops_sync_proof_runtime="$proof_directory/ops-sync-runtime"
mkdir -m 700 "$ops_sync_proof_runtime"
(
  umask 077
  printf 'POSTGRES_DB=%s\nPOSTGRES_USER=%s\nPOSTGRES_PORT=%s\nPOSTGRES_PASSWORD=%s\n' \
    "$proof_database" "$POSTGRES_USER" "$POSTGRES_PORT" "$POSTGRES_PASSWORD" \
    >"$ops_sync_proof_runtime/.env"
)
ops_sync_authorization="$project_root/scripts/runtime/ops-publication-sync-authorization.sh"
ops_sync_proof_query() {
  docker compose exec -T postgres psql -X -v ON_ERROR_STOP=1 -At \
    -U "$POSTGRES_USER" -d "$proof_database" -c "$1"
}
ops_sync_dates="$(ops_sync_proof_query "
  SELECT ((scope_001_now() AT TIME ZONE 'Asia/Shanghai')::date + 30)::text || ' ' ||
         ((scope_001_now() AT TIME ZONE 'Asia/Shanghai')::date + 60)::text;")"
read -r ops_sync_initial_end ops_sync_extended_end <<< "$ops_sync_dates"
bash "$ops_sync_authorization" "$ops_sync_proof_runtime" enable "$ops_sync_initial_end"
bash "$ops_sync_authorization" "$ops_sync_proof_runtime" enable "$ops_sync_initial_end"
[[ "$(ops_sync_proof_query "SELECT count(*) FROM collection_acquisition_authorization
                              WHERE purpose='运营日常小红书发布同步';")" == 1 ]]
bash "$ops_sync_authorization" "$ops_sync_proof_runtime" enable "$ops_sync_extended_end"
[[ "$(ops_sync_proof_query "SELECT count(*) FROM collection_acquisition_authorization
                              WHERE purpose='运营日常小红书发布同步'
                                AND platform='xhs' AND target_kind='creator' AND lane='deep_archive'
                                AND max_works_per_target=1 AND max_work_units=1
                                AND allowed_task_templates=ARRAY['ops_publication_sync']
                                AND allowed_dispatch_lanes=ARRAY['batch'] AND revoked_at IS NULL;")" == 2 ]]
[[ "$(ops_sync_proof_query 'SELECT count(*) FROM collection_work_order;')" == 0 ]]
bash "$ops_sync_authorization" "$ops_sync_proof_runtime" disable
[[ "$(ops_sync_proof_query "SELECT count(*) FROM collection_acquisition_authorization
                              WHERE purpose='运营日常小红书发布同步' AND revoked_at IS NOT NULL;")" == 2 ]]
echo 'Operations routine publication authorization proof passed'

# The first Ops administrator is a controlled console bootstrap, never a browser registration.
# Use only a synthetic token and address inside this disposable database, then prove it cannot
# be repeated or create a second identity.
bootstrap_token="$(openssl rand -hex 32)"
printf '%s\n%s\n%s\n' "$bootstrap_token" 'first-admin@example.test' 'Synthetic First Admin' | \
  LINGGAN_OPS_BOOTSTRAP_CONFIRM=CREATE_FIRST_OPS_ADMIN \
  "$project_root/scripts/local-runtime.sh" --database "$proof_database" bootstrap-ops-admin \
  >"$proof_directory/bootstrap-ops-admin.log"
bootstrap_state="$(docker compose exec -T postgres psql -X -v ON_ERROR_STOP=1 -At \
  -U "$POSTGRES_USER" -d "$proof_database" -c "
    SELECT concat(count(*), ':', min(member.role), ':', min(member.state), ':', count(DISTINCT bootstrap.invite_ref))
    FROM linggan_ops_first_admin_bootstrap AS bootstrap
    JOIN linggan_ops_member AS member ON member.member_ref=bootstrap.member_ref;")"
if [[ "$bootstrap_state" != "1:admin:invited:1" ]]; then
  echo "runtime proof did not create exactly one invited synthetic first administrator" >&2
  exit 1
fi
if printf '%s\n%s\n%s\n' "$(openssl rand -hex 32)" 'second-admin@example.test' 'Synthetic Second Admin' | \
  LINGGAN_OPS_BOOTSTRAP_CONFIRM=CREATE_FIRST_OPS_ADMIN \
  "$project_root/scripts/local-runtime.sh" --database "$proof_database" bootstrap-ops-admin \
  >"$proof_directory/bootstrap-ops-admin-repeat.log" 2>&1; then
  echo "runtime proof allowed first Ops administrator bootstrap twice" >&2
  exit 1
fi
if ! grep -q 'first Ops administrator bootstrap is no longer available' \
  "$proof_directory/bootstrap-ops-admin-repeat.log"; then
  cat "$proof_directory/bootstrap-ops-admin-repeat.log" >&2
  echo "runtime proof second first-admin bootstrap failed for an unexpected reason" >&2
  exit 1
fi

observed_at="$(docker compose exec -T postgres psql -X -v ON_ERROR_STOP=1 -At -U "$POSTGRES_USER" -d "$proof_database" \
  -c "SELECT to_char(scope_001_now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"');")"
payload_path="$proof_directory/discovery.json"
cat > "$payload_path" <<EOF
{
  "contractVersion":"xhs.discovery.visible-card.v1",
  "acquisitionSpec":{"platform":"xhs","query":"ADHD","sort":"comprehensive","target":{"basis":"maximum_quota","unit":"visible_search_card","maximumQuota":20}},
  "observedAt":"${observed_at}",
  "coverage":{"unit":"visible_search_card","visibleCards":1,"stoppedReason":"risk_control"},
  "cards":[{"content":{"platformContentId":"runtime-proof-card","title":"Synthetic local runtime discovery card","creatorDisplayName":"Runtime proof","publishedAtSourceText":"${observed_at}","coverCandidate":{"observedExternalUri":"https://example.invalid/not-for-display"}},"occurrence":{"query":"ADHD","sort":"comprehensive","observedAt":"${observed_at}","resultPosition":1}}]
}
EOF

start_server() {
  LINGGAN_LOCAL_PORT="$proof_port" \
    "$project_root/scripts/local-runtime.sh" --database "$proof_database" serve >"$proof_directory/server.log" 2>&1 &
  server_pid=$!
  for _ in $(seq 1 240); do
    if curl --fail --silent "http://localhost:${proof_port}/health" >"$proof_directory/health.json"; then
      return
    fi
    if ! kill -0 "$server_pid" 2>/dev/null; then
      cat "$proof_directory/server.log" >&2
      echo "local Linggan service exited before health became available" >&2
      exit 1
    fi
    sleep 0.25
  done
  cat "$proof_directory/server.log" >&2
  echo "local Linggan service did not become ready" >&2
  exit 1
}

stop_server() {
  kill "$server_pid"
  wait "$server_pid" || true
  server_pid=""
}

require_contains() {
  local path="$1"
  local expected="$2"
  local label="$3"
  if ! grep -q "$expected" "$path"; then
    echo "runtime proof failed: ${label}" >&2
    if [[ "$path" == *health.json ]]; then
      cat "$path" >&2
    fi
    exit 1
  fi
}

require_runtime_target_mismatch_is_rejected() {
  local mismatched_url exit_code
  mismatched_url="postgresql://${POSTGRES_USER}:${POSTGRES_PASSWORD}@127.0.0.1:${POSTGRES_PORT:-55432}/${proof_database}_other"
  set +e
  LINGGAN_LOCAL_PORT="$proof_port" \
  LINGGAN_LOCAL_DATABASE_URL="$mismatched_url" \
    "$project_root/scripts/local-runtime.sh" --database "$proof_database" serve \
    >"$proof_directory/mismatched-target.log" 2>&1
  exit_code=$?
  set -e
  if [[ $exit_code -eq 0 ]]; then
    echo "runtime proof accepted a conflicting API database target" >&2
    exit 1
  fi
  require_contains "$proof_directory/mismatched-target.log" \
    'LINGGAN_LOCAL_DATABASE_URL conflicts with the exact database verified by migration' \
    "runtime target mismatch was not explicitly rejected"
}

require_runtime_target_mismatch_is_rejected

# Keep compilation outside the bounded health wait and serve the current React build.
cargo build --locked -p linggan-api -p linggan-worker --bins
"$project_root/scripts/runtime/prepare-web.sh" --build "$(git rev-parse --short HEAD)"

start_server
require_contains "$proof_directory/health.json" '"state":"READY"' "health did not report a ready database"
require_contains "$proof_directory/health.json" '"schema":"PLUGIN_RUNTIME_002_SCHEMA_READY"' "health did not report all local migrations"
curl --fail --silent --show-error -H 'content-type: application/json' --data-binary @"$payload_path" \
  "http://localhost:${proof_port}/api/local/discovery-packages" >"$proof_directory/ingress.json"
require_contains "$proof_directory/ingress.json" '"admission":"accepted"' "synthetic discovery was not accepted"
# Curl proves the current React entry is served, not client-rendered page text.
# Comment Study rendering and canonical admission have their own browser/API proofs.
curl --fail --silent "http://localhost:${proof_port}/corpus/comments?domain=00000000-0000-4000-8000-000000000001" \
  >"$proof_directory/comment-study-before-restart.html"
require_contains "$proof_directory/comment-study-before-restart.html" '<div id="root"></div>' \
  "the current Comment Study React entry was not served"
stop_server

start_server
require_contains "$proof_directory/health.json" '"state":"READY"' "restarted health did not report ready"
curl --fail --silent "http://localhost:${proof_port}/corpus/comments?domain=00000000-0000-4000-8000-000000000001" \
  >"$proof_directory/comment-study-after-restart.html"
require_contains "$proof_directory/comment-study-after-restart.html" '<div id="root"></div>' \
  "Comment Study React entry did not survive the runtime restart"

# This removes only new connections to the exact disposable proof database and terminates
# only its sessions. The already-running API must stop reporting READY after its pool loses
# that database; no shared development database or process is stopped for this check.
docker compose exec -T postgres psql -X -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d postgres <<SQL >/dev/null
ALTER DATABASE ${proof_database} WITH ALLOW_CONNECTIONS false;
SELECT pg_terminate_backend(pid)
FROM pg_stat_activity
WHERE datname = '${proof_database}' AND pid <> pg_backend_pid();
SQL
curl --fail --silent "http://localhost:${proof_port}/health" >"$proof_directory/health-after-loss.json"
require_contains "$proof_directory/health-after-loss.json" \
  '"state":"CONFIGURED_UNAVAILABLE"' \
  "health continued to report READY after the proof database became unavailable"
require_contains "$proof_directory/health-after-loss.json" \
  '"schema":"LOCAL_001_DATABASE_UNAVAILABLE"' \
  "health did not identify post-start database loss"
read_after_loss_status="$(curl --silent --output "$proof_directory/read-after-loss.json" --write-out '%{http_code}' \
  "http://localhost:${proof_port}/api/local/work-resources?domain=00000000-0000-4000-8000-000000000001&q=Synthetic")"
if [[ "$read_after_loss_status" != "503" ]]; then
  echo "runtime proof expected a 503 local read after proof database loss, got ${read_after_loss_status}" >&2
  exit 1
fi
stop_server

echo "local runtime proof passed: target mismatch rejection, first-time Comment Study bootstrap, migration, accepted synthetic discovery, current Comment Study React entry, restart, and post-start database-loss readiness"
