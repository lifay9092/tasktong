#!/usr/bin/env bash
# 校验 latest.json 的 url 是可直接下载安装包的 browser_download_url，而不是 GitHub API asset 端点。
set -euo pipefail

TAG="${1:-${GITHUB_REF_NAME:-}}"
REPO="${GITHUB_REPOSITORY:-lifay9092/tasktong}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

curl -fsSL "https://github.com/${REPO}/releases/download/${TAG}/latest.json" -o "$TMP/latest.json"

python - "$TMP/latest.json" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    data = json.load(f)
platforms = data.get("platforms", {})
if not platforms:
    print("::error::latest.json 无 platforms")
    sys.exit(1)
bad = []
for name, info in platforms.items():
    url = info.get("url", "")
    if "api.github.com" in url or "/releases/download/" not in url:
        bad.append(f"{name}: {url}")
if bad:
    print("::error::latest.json 下载地址无效：\n" + "\n".join(bad))
    sys.exit(1)
print(f"latest.json 校验通过：{len(platforms)} 个平台均为 releases/download 直链")
PY
