#!/bin/zsh
# 常驻服务的统一启动入口。launchd 调用它，参数是要跑的二进制名。
#
#   launch.sh linggan-api
#   launch.sh linggan-worker
#   launch.sh linggan-media-worker
#
# 三个服务共用同一份同步逻辑，因此它们永远跑同一个 revision。
#
# 整段包在大括号里，理由同 sync.sh：同步会覆盖包括本文件在内的工作树，大括号让 zsh
# 先完整解析再执行。
{
set -euo pipefail

binary="${1:?用法: launch.sh <linggan-api|linggan-worker|linggan-media-worker|linggan-ai-worker>}"

: "${LINGGAN_RUNTIME_DIR:=$HOME/Library/Application Support/Linggan Intelligence/runtime-main}"
: "${LINGGAN_SUPPORT_DIR:=$HOME/Library/Application Support/Linggan Intelligence}"
export LINGGAN_RUNTIME_DIR
case "$binary" in
  linggan-api|linggan-worker|linggan-media-worker|linggan-ai-worker) ;;
  *) print -r -- "不支持的运行服务" >&2; exit 1 ;;
esac

# 同步跑在**临时副本**上。它会 reset --hard 覆盖工作树里的自己，而 zsh 读脚本是惰性的；
# 从副本执行就没有这个窗口。
sync_copy="$(mktemp "${TMPDIR:-/tmp}/linggan-sync.XXXXXX")"
trap 'rm -f "$sync_copy"' EXIT
cp "$LINGGAN_RUNTIME_DIR/scripts/runtime/sync.sh" "$sync_copy"
/bin/zsh "$sync_copy"

cd "$LINGGAN_RUNTIME_DIR"
set -a
source ./.env
set +a

export LINGGAN_LOCAL_DATABASE_URL="postgresql://${POSTGRES_USER}:${POSTGRES_PASSWORD}@127.0.0.1:${POSTGRES_PORT}/${POSTGRES_DB}"
export LINGGAN_LOCAL_MEDIA_ROOT="${LINGGAN_SUPPORT_DIR}/media"
# Creation assets survive checkout replacement and stay outside source control.
: "${LINGGAN_CREATION_ASSET_ROOT:=$LINGGAN_SUPPORT_DIR/creation}"
export LINGGAN_CREATION_ASSET_ROOT

# 这次部署的身份文件（sync.sh 写、进程只读）。读不到时进程报 `unknown`，不拿别的东西冒充。
: "${LINGGAN_RUNTIME_IDENTITY_PATH:=$LINGGAN_SUPPORT_DIR/runtime-identity.json}"
export LINGGAN_RUNTIME_IDENTITY_PATH

# 端口只对 API 有意义；worker 读到也无害。
: "${LINGGAN_LOCAL_PORT:=3000}"
export LINGGAN_LOCAL_PORT

# Per-service connection pool defaults when not overridden in .env.
if [[ -z "${LINGGAN_DB_MAX_CONNECTIONS:-}" ]]; then
  case "$binary" in
    linggan-api) export LINGGAN_DB_MAX_CONNECTIONS=16 ;;
    linggan-ai-worker) export LINGGAN_DB_MAX_CONNECTIONS=8 ;;
    *) export LINGGAN_DB_MAX_CONNECTIONS=4 ;;
  esac
fi

# Resolve the fixed Node executable independently of launchd PATH.
: "${LINGGAN_PI_NODE:=$HOME/.nvm/versions/node/v$(cat .nvmrc)/bin/node}"
export LINGGAN_PI_NODE
./scripts/runtime/prepare-pi-adapter.sh --check
exec "./target/release/${binary}"
}
