#!/bin/zsh
# One bounded tick of the independent launchd job.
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

# WeMM loads about 5 GiB of weights before inference on this host. Defer optional work
# unless macOS reports normal pressure and room for the measured peak.
pressure="$(sysctl -n kern.memorystatus_vm_pressure_level 2>/dev/null || true)"
has_headroom="$(memory_pressure -Q 2>/dev/null | awk '
  /^System-wide memory free percentage:/ && $NF ~ /^[0-9]+%$/ {
    sub(/%$/, "", $NF)
    headroom = $NF + 0
    if (headroom >= 55 && headroom <= 100) print "yes"
  }
' || true)"
if [[ "$pressure" != 1 || "$has_headroom" != yes ]]; then
  print -r -- "topic G4 deferred: insufficient memory headroom"
  exit 0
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
  --domain 00000000-0000-4000-8000-000000000001 --since "$since" --apply --limit 4
