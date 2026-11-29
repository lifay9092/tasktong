#!/usr/bin/env bash
# 校验 tag 版本与三端声明一致，防止 tag 说 v0.2.0 但产物里是 0.1.0
set -euo pipefail

TAG="${GITHUB_REF_NAME:-}"
if [[ ! "$TAG" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]]; then
  echo "::error::tag 格式应为 vX.Y.Z，当前为 '$TAG'"
  exit 1
fi
VER="${BASH_REMATCH[1]}"
echo "发版版本：$VER"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

check_eq() {
  local label="$1" actual="$2" expected="$3"
  if [ "$actual" != "$expected" ]; then
    echo "::error::$label = '$actual'，应为 '$expected'"
    exit 1
  fi
  echo "  OK $label = $actual"
}

# 桌面端
check_eq "tauri.conf.json version" \
  "$(python -c "import json,sys;print(json.load(open(sys.argv[1],encoding='utf-8'))['version'])" "$ROOT/task-app/src-tauri/tauri.conf.json")" "$VER"
check_eq "Cargo.toml version" \
  "$(python -c "import sys,re;print(re.search(r'^version = \"([^\"]+)\"',open(sys.argv[1],encoding='utf-8').read(),re.M).group(1))" "$ROOT/task-app/src-tauri/Cargo.toml")" "$VER"
check_eq "package.json version" \
  "$(python -c "import json,sys;print(json.load(open(sys.argv[1],encoding='utf-8'))['version'])" "$ROOT/task-app/package.json")" "$VER"

# APP：pubspec.yaml 的 version: X.Y.Z+B
PUB_VERSION="$(python -c "import sys,re;m=re.search(r'^version: ([0-9]+\.[0-9]+\.[0-9]+)\+(\d+)',open(sys.argv[1],encoding='utf-8').read(),re.M);print(m.group(1)+' '+m.group(2))" "$ROOT/task-app-mobile/pubspec.yaml")"
read -r APP_VER BUILD_NUM <<< "$PUB_VERSION"
check_eq "pubspec.yaml version" "$APP_VER" "$VER"
echo "  OK Android versionCode = $BUILD_NUM"

# 服务端
check_eq "sync-server version" \
  "$(python -c "import sys,re;print(re.search(r'^version = \"([^\"]+)\"',open(sys.argv[1],encoding='utf-8').read(),re.M).group(1))" "$ROOT/sync-server/Cargo.toml")" "$VER"

echo "版本号校验通过：$VER"
