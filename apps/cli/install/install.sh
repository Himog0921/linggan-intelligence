#!/bin/sh
# lgi-version: 0.7.0
set -eu
if [ "$(uname -s)/$(uname -m)" != Darwin/arm64 ]; then
  echo "当前支持 Apple 芯片 Mac。请在原生终端打开，其他系统请使用网页版。" >&2
  exit 1
fi
origin=https://intelligence.lingganboom.fun
dir="$HOME/.local/bin"
mkdir -p "$dir"
temp=$(mktemp "$dir/.lgi.XXXXXX")
trap 'rm -f "$temp"' EXIT
curl -fsS "$origin/cli/lgi-macos-arm64" -o "$temp"
actual=$(shasum -a 256 "$temp" | cut -d ' ' -f 1)
[ "$actual" = '@DIGEST@' ] || { echo '校验失败，请重新下载安装脚本。' >&2; exit 1; }
chmod 755 "$temp"
"$temp" --version
# Check for local skill edits before replacing the working client.
if ! result=$("$temp" setup --skip-login --json); then
  printf '%s\n' "$result" >&2
  exit 1
fi
mv -f "$temp" "$dir/lgi"
case "$(basename "$SHELL")" in
  zsh) rc="$HOME/.zshrc" ;;
  bash) rc="$HOME/.bash_profile" ;;
  *) rc="" ;;
esac
line='export PATH="$HOME/.local/bin:$PATH"'
if [ -n "$rc" ] && ! grep -Fqx "$line" "$rc" 2>/dev/null; then
  printf '\n%s\n' "$line" >> "$rc"
fi
# Reuse an existing spreadsheet runtime, or isolate the package from system Python.
check_excel() {
  "$1" -c 'import sys,openpyxl; sys.exit(sys.version_info < (3,10) or not openpyxl.__version__.startswith("3.1."))' >/dev/null 2>&1
}
prepare_excel() {
  runtime="$HOME/.cache/codex-runtimes/codex-primary-runtime/dependencies/python/bin/python3"
  venv="$HOME/.local/share/lgi/venv"
  py=$(command -v python3 || true)
  if [ "$py" = /usr/bin/python3 ] && ! xcode-select -p >/dev/null 2>&1; then
    py=""
  fi
  for candidate in "$venv/bin/python3" "$runtime" "$py"; do
    if [ -x "$candidate" ] && check_excel "$candidate"; then
      echo "表格支持已就绪  $candidate"
      return 0
    fi
  done
  [ -x "$py" ] && "$py" -c 'import sys; sys.exit(sys.version_info < (3,10))' || return 1
  echo '正在为表格导出准备独立的用户环境…'
  "$py" -m venv "$venv" &&
    "$venv/bin/python3" -m pip install --quiet --disable-pip-version-check --only-binary=:all: openpyxl==3.1.5 &&
    check_excel "$venv/bin/python3" || return 1
  echo "表格支持已就绪  $venv/bin/python3"
}
if ! prepare_excel; then
  echo '表格支持未就绪。请确认已安装 Python 3.10 或以上版本且能下载 openpyxl，再执行同一条更新命令。基础命令仍可用。' >&2
fi
echo '已安装到 ~/.local/bin/lgi。请新开终端运行 lgi --version 和 lgi whoami，并重新打开智能助手。'
"$dir/lgi" setup "$@"
