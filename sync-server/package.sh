#!/usr/bin/env bash
# 打包 sync-server 发布产物：二进制 + check-update.sh + .version + sha256。
# 用法：
#   ./package.sh                        # 本地打包（版本从 Cargo.toml 读取，平台自动识别）
#   TAG=v0.5.0 ./package.sh             # 指定 tag（CI 用）
#   ./package.sh --release              # 未构建时先 cargo build --release
# 产物输出到 dist/：
#   Linux:   sync-server-<TAG>-linux-x86_64.tar.gz
#   Windows: sync-server-<TAG>-windows-x86_64.zip（用 PowerShell Compress-Archive，Git Bash 无 zip 时也可工作）
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
BUILD=false
for arg in "$@"; do
  case "$arg" in
    --release) BUILD=true ;;
    *) echo "未知参数: $arg" >&2; exit 1 ;;
  esac
done

# 版本：优先 TAG 环境变量，否则读 Cargo.toml
VER="${TAG:-${GITHUB_REF_NAME:-}}"
if [[ -z "$VER" ]]; then
  VER="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
fi
if [[ -z "$VER" ]]; then
  echo "::error::无法确定版本号（Cargo.toml 中未找到 version）" >&2
  exit 1
fi
case "$VER" in
  v*) TAG="$VER" ;;
  *)  TAG="v$VER" ;;
esac

if $BUILD; then
  echo "构建 release..."
  (cd "$ROOT" && cargo build --release)
fi

# 平台识别（uname 在 Git Bash 下返回 MINGW*/MSYS*）
UNAME="$(uname -s 2>/dev/null || echo Unknown)"
case "$UNAME" in
  Linux*)
    PLATFORM="linux-x86_64"
    BIN="$ROOT/target/release/sync-server"
    ARCHIVE="sync-server-${TAG}-${PLATFORM}.tar.gz"
    ;;
  MINGW*|MSYS*|CYGWIN*|Windows_NT)
    PLATFORM="windows-x86_64"
    BIN="$ROOT/target/release/sync-server.exe"
    ARCHIVE="sync-server-${TAG}-${PLATFORM}.zip"
    ;;
  *)
    echo "::error::不支持的平台: $UNAME" >&2
    exit 1
    ;;
esac

if [[ ! -f "$BIN" ]]; then
  echo "::error::未找到构建产物 $BIN，请先执行 cargo build --release 或传入 --release" >&2
  exit 1
fi

DIST="$ROOT/dist"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$DIST"

cp "$BIN" "$STAGE/"
cp "$ROOT/check-update.sh" "$STAGE/"
# check-update.sh 在服务未启动时读同目录 .version
printf '%s\n' "$TAG" > "$STAGE/.version"

rm -f "$DIST/$ARCHIVE" "$DIST/$ARCHIVE.sha256"
if [[ "$PLATFORM" == linux-x86_64 ]]; then
  tar -czf "$DIST/$ARCHIVE" -C "$STAGE" .
else
  # Git Bash 通常没有 zip，用 PowerShell 压缩；路径需转成 Windows 形式
  if command -v cygpath >/dev/null 2>&1; then
    PS_STAGE="$(cygpath -w "$STAGE")"
    PS_DIST="$(cygpath -w "$DIST")"
  else
    PS_STAGE="$STAGE"
    PS_DIST="$DIST"
  fi
  powershell -NoProfile -Command \
    "Compress-Archive -Path '$PS_STAGE\\*' -DestinationPath '$PS_DIST\\$ARCHIVE' -Force"
fi

(cd "$DIST" && sha256sum "$ARCHIVE" > "$ARCHIVE.sha256")

echo "打包完成："
ls -lh "$DIST/$ARCHIVE" "$DIST/$ARCHIVE.sha256"
