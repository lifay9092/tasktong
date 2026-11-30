#!/usr/bin/env bash
# 任务通 Sync Server 启动脚本（Linux x86_64）
set -euo pipefail
cd "$(dirname "$0")"

BIN="./sync-server"
if [ ! -x "$BIN" ]; then
  echo "[提示] 未找到 sync-server 可执行文件，请先从 GitHub Release 下载并解压到本目录" >&2
  exit 1
fi

# 优先使用环境变量，未设置时给出提示
if [ -z "${SYNC_TOKEN:-}" ]; then
  echo "[提示] 请先设置 API Token：export SYNC_TOKEN='你的密钥'" >&2
  echo "[示例] SYNC_TOKEN='你的密钥' SYNC_LISTEN='0.0.0.0:8787' ./start-server.sh" >&2
  exit 1
fi

echo "[启动] 任务通 Sync Server（${SYNC_LISTEN:-0.0.0.0:8787}）"
echo "[提示] 正式部署请设置 SYNC_TLS_CERT / SYNC_TLS_KEY 启用 HTTPS"
exec "$BIN" --listen 127.0.0.1:38787
