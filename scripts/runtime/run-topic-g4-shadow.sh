#!/bin/zsh
# Listen for committed work in the independent launchd job.
set -euo pipefail

: "${LINGGAN_RUNTIME_DIR:=$HOME/Library/Application Support/Linggan Intelligence/runtime-main}"
: "${LINGGAN_SUPPORT_DIR:=$HOME/Library/Application Support/Linggan Intelligence}"

cd "$LINGGAN_RUNTIME_DIR"
set -a
source ./.env
set +a

export LINGGAN_LOCAL_DATABASE_URL="postgresql://${POSTGRES_USER}:${POSTGRES_PASSWORD}@127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB}"
export LINGGAN_LOCAL_MEDIA_ROOT="$LINGGAN_SUPPORT_DIR/media"
export LINGGAN_DB_MAX_CONNECTIONS=2

# The author replay needs local media. Keep its windows pending during a mount outage.
if [[ ! -d "$LINGGAN_LOCAL_MEDIA_ROOT" || ! -r "$LINGGAN_LOCAL_MEDIA_ROOT" || ! -x "$LINGGAN_LOCAL_MEDIA_ROOT" ]]; then
  print -r -- "topic G4 skipped: LINGGAN_LOCAL_MEDIA_ROOT is unavailable" >&2
  exit 1
fi

marker="$LINGGAN_SUPPORT_DIR/runtime-drain/topic-g4-shadow-since"
if [[ ! -f "$marker" ]]; then
  umask 077
  mkdir -p "${marker:h}"
  date -u '+%Y-%m-%dT%H:%M:%SZ' > "$marker"
fi
since="$(cat "$marker")"

# ADHD is the domain enabled for unattended shadow ranking.
exec ./target/release/linggan-topic-g4-shadow \
  --domain 00000000-0000-4000-8000-000000000001 --since "$since" --apply --queued --limit 4
