#!/usr/bin/env bash
# 修正 tauri-action 生成的 latest.json：把 GitHub API asset 端点换成 browser_download_url。
# updater 直接请求 API 端点会拿到 JSON 而非安装包（403/签名校验失败）。
set -euo pipefail

TAG="${1:-${GITHUB_REF_NAME:-}}"
if [[ -z "$TAG" ]]; then
  echo "::error::未指定 tag"
  exit 1
fi

REPO="${GITHUB_REPOSITORY:-lifay9092/tasktong}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# 读取 latest.json（release asset），加随机参数避免 CDN 缓存
curl -fsSL "https://github.com/${REPO}/releases/download/${TAG}/latest.json?fix=$(date +%s)" -o "$TMP/latest.json"

# 找到 NSIS 安装包的 browser_download_url
URL="$(gh release view "$TAG" --repo "$REPO" --json assets \
  --jq '.assets[] | select(.name | endswith("_x64-setup.exe")) | .url' | head -n 1)"
if [[ -z "$URL" ]]; then
  echo "::error::未找到 ${TAG} 的 x64-setup.exe asset"
  exit 1
fi

python - "$TMP/latest.json" "$URL" <<'PY'
import json, sys
path, url = sys.argv[1], sys.argv[2]
with open(path, encoding="utf-8") as f:
    data = json.load(f)
for platform, info in data.get("platforms", {}).items():
    if "url" in info:
        info["url"] = url
with open(path, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=2)
    f.write("\n")
print(f"Rewrote {len(data.get('platforms', {}))} platform URLs")
PY

# 不再 cat 中文 JSON：Windows runner 默认 cp1252 编码会抛 UnicodeEncodeError

# 删除旧 asset 后重新上传同名文件（gh release upload --clobber 对同名 asset 有效）
gh release upload "$TAG" "$TMP/latest.json#latest.json" --clobber --repo "$REPO"
echo "latest.json fixed and re-uploaded"
