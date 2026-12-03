#!/usr/bin/env bash
# 校验 latest.json 的 url 是可直接下载安装包的 browser_download_url，而不是 GitHub API asset 端点。
set -euo pipefail

TAG="${1:-${GITHUB_REF_NAME:-}}"
REPO="${GITHUB_REPOSITORY:-lifay9092/tasktong}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# 优先从 API 读取 asset 内容（避免 CDN 缓存），失败时回退到下载链接 + 随机参数
REPO_API="${GITHUB_API_URL:-https://api.github.com}"
ASSET_ID="$(gh release view "$TAG" --repo "$REPO" --json assets \
  --jq '.assets[] | select(.name=="latest.json") | .id' | head -n 1)"
if [[ -n "$ASSET_ID" ]] && gh api "repos/${REPO}/releases/assets/${ASSET_ID}" \
    -H "Accept: application/octet-stream" -o "$TMP/latest.json" 2>/dev/null; then
  :
else
  curl -fsSL "https://github.com/${REPO}/releases/download/${TAG}/latest.json?check=$(date +%s)" -o "$TMP/latest.json"
fi

python - "$TMP/latest.json" <<'PY'
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    data = json.load(f)
platforms = data.get("platforms", {})
if not platforms:
    print("::error::latest.json has no platforms")
    sys.exit(1)
bad = []
for name, info in platforms.items():
    url = info.get("url", "")
    if "api.github.com" in url or "/releases/download/" not in url:
        bad.append(f"{name}: {url}")
if bad:
    print("::error::latest.json has invalid URLs:\n" + "\n".join(bad))
    sys.exit(1)
print(f"latest.json OK: {len(platforms)} platforms use releases/download URLs")
PY
