#!/bin/zsh
# Independent readiness probe runner for launchd (StartInterval=300) or cron.
# Runs outside linggan-ai-worker and linggan-api so outages in either process still alert.
set -euo pipefail

: "${LINGGAN_RUNTIME_DIR:=$HOME/Library/Application Support/Linggan Intelligence/runtime-main}"
: "${LINGGAN_SUPPORT_DIR:=$HOME/Library/Application Support/Linggan Intelligence}"

lock_dir="${LINGGAN_SUPPORT_DIR}/runtime-drain/readiness-probe.lock"
mkdir -p "${LINGGAN_SUPPORT_DIR}/runtime-drain"
if [[ -d "$lock_dir" ]] && [[ -z "$(find "$lock_dir" -maxdepth 0 -mmin -5 2>/dev/null)" ]]; then
  rmdir "$lock_dir" 2>/dev/null || true
fi
mkdir "$lock_dir" 2>/dev/null || exit 0
trap 'rmdir "$lock_dir" 2>/dev/null || true' EXIT

cd "$LINGGAN_RUNTIME_DIR"
set -a
source ./.env
set +a

export LINGGAN_LOCAL_DATABASE_URL="postgresql://${POSTGRES_USER}:${POSTGRES_PASSWORD}@127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB}"
export LINGGAN_DB_MAX_CONNECTIONS=2
: "${LINGGAN_LOCAL_PORT:=3000}"
export LINGGAN_LOCAL_PORT

"./target/release/linggan-readiness-probe"
