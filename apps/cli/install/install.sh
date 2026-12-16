#!/bin/sh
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
echo '已安装到 ~/.local/bin/lgi。请新开终端使用 lgi。'
"$dir/lgi" setup "$@"
