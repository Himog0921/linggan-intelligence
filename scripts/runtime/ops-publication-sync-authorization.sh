#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "usage: $0 <runtime-directory> {status|enable YYYY-MM-DD|disable}" >&2
  echo "The enable date is inclusive in the Asia/Shanghai time zone." >&2
  exit 2
}

runtime_dir="${1:-}"
action="${2:-}"
through="${3:-}"
case "$action" in
  status|disable) [[ $# -eq 2 ]] || usage ;;
  enable) [[ $# -eq 3 && "$through" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || usage ;;
  *) usage ;;
esac
[[ -n "$runtime_dir" && -f "$runtime_dir/.env" ]] || usage

# Read the named installation's settings. A caller's exported database
# settings and DATABASE_ADMIN_URL cannot redirect this loopback connection.
unset POSTGRES_DB POSTGRES_USER POSTGRES_PASSWORD POSTGRES_PORT
# shellcheck disable=SC1091
source "$runtime_dir/.env"
if [[ "${POSTGRES_USER:-}" != linggan_dev_admin ||
      ! "${POSTGRES_DB:-}" =~ ^[A-Za-z0-9_.-]+$ ||
      ! "${POSTGRES_PORT:-}" =~ ^[1-9][0-9]{0,4}$ ||
      ! "${POSTGRES_PASSWORD:-}" =~ ^[a-f0-9]{24,}$ ]] ||
      (( POSTGRES_PORT > 65535 )); then
  echo "The runtime .env does not define a valid Linggan loopback database." >&2
  exit 1
fi

connect() {
  PGPASSWORD="$POSTGRES_PASSWORD" PGHOSTADDR=127.0.0.1 PGCONNECT_TIMEOUT=5 \
    PGOPTIONS="-c statement_timeout=6000 -c lock_timeout=3000 -c search_path=public,pg_catalog -c timezone=Asia/Shanghai" \
    psql -X -w -v ON_ERROR_STOP=1 -P pager=off -h 127.0.0.1 -p "$POSTGRES_PORT" \
      -U "$POSTGRES_USER" -d "$POSTGRES_DB" "$@"
}

purpose='运营日常小红书发布同步'
if [[ "$action" == status ]]; then
  connect -v "purpose=$purpose" <<'SQL'
BEGIN READ ONLY;
SELECT authorization_ref, granted_at, expires_at, revoked_at,
       revoked_at IS NULL AND expires_at > scope_001_now() AS active
  FROM collection_acquisition_authorization
 WHERE purpose = :'purpose'
   AND platform = 'xhs' AND target_kind = 'creator' AND lane = 'deep_archive'
   AND allowed_task_templates = ARRAY['ops_publication_sync']
   AND allowed_dispatch_lanes = ARRAY['batch']
 ORDER BY granted_at DESC, authorization_ref;
COMMIT;
SQL
  exit
fi

if [[ "$action" == enable ]]; then
  connect -v "purpose=$purpose" -v "through=$through" <<'SQL'
BEGIN;
SELECT pg_advisory_xact_lock(hashtextextended(:'purpose', 0));
-- Fail before writing if the installation lacks the exact-work-order path.
SELECT request_ref FROM linggan_ops_publication_sync_request LIMIT 0;
SELECT publication_ref FROM collection_work_order_ops_publication_target LIMIT 0;
SELECT set_config('linggan.ops_sync_through', :'through', true) AS configured_through \gset
DO $expiry$
BEGIN
  IF current_setting('linggan.ops_sync_through')::date
       < (scope_001_now() AT TIME ZONE 'Asia/Shanghai')::date THEN
    RAISE EXCEPTION 'The authorization date must be today or later in Asia/Shanghai.';
  END IF;
END
$expiry$;

-- Leave earlier approvals intact when extending the date. Pending exact work
-- orders continue to reference the same approval under which they were admitted.
WITH requested AS (
  SELECT ((:'through'::date + 1)::timestamp AT TIME ZONE 'Asia/Shanghai') AS expires_at
), existing AS (
  SELECT a.authorization_ref, a.expires_at
  FROM collection_acquisition_authorization a, requested
  WHERE a.purpose = :'purpose' AND a.platform = 'xhs' AND a.target_kind = 'creator'
    AND a.lane = 'deep_archive' AND a.allowed_task_templates = ARRAY['ops_publication_sync']
    AND a.allowed_dispatch_lanes = ARRAY['batch'] AND a.max_works_per_target = 1
    AND a.max_work_units = 1 AND a.revoked_at IS NULL AND a.expires_at >= requested.expires_at
  ORDER BY a.expires_at DESC, a.authorization_ref
  LIMIT 1
), created AS (
  INSERT INTO collection_acquisition_authorization
    (authorization_ref, platform, target_kind, lane, purpose, max_works_per_target,
     allowed_task_templates, allowed_dispatch_lanes, max_work_units, granted_by, expires_at)
  SELECT gen_random_uuid(), 'xhs', 'creator', 'deep_archive', :'purpose', 1,
         ARRAY['ops_publication_sync'], ARRAY['batch'], 1, 'person', expires_at
  FROM requested WHERE NOT EXISTS (SELECT 1 FROM existing)
  RETURNING authorization_ref, expires_at
)
SELECT 'enabled' AS result, authorization_ref, expires_at FROM created
UNION ALL
SELECT 'already_enabled', authorization_ref, expires_at FROM existing;
COMMIT;
SQL
else
  connect -v "purpose=$purpose" <<'SQL'
BEGIN;
SELECT pg_advisory_xact_lock(hashtextextended(:'purpose', 0));
UPDATE collection_acquisition_authorization
   SET revoked_at = scope_001_now(), revoke_reason = '管理员停用日常运营发布同步'
 WHERE purpose = :'purpose'
   AND platform = 'xhs' AND target_kind = 'creator' AND lane = 'deep_archive'
   AND allowed_task_templates = ARRAY['ops_publication_sync']
   AND allowed_dispatch_lanes = ARRAY['batch']
   AND revoked_at IS NULL AND expires_at > scope_001_now()
RETURNING authorization_ref, revoked_at;
COMMIT;
SQL
fi
