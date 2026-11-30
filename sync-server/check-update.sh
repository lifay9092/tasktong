#!/usr/bin/env bash
# 任务通 sync-server 版本检查与自动更新（Linux x86_64）
#
# 用法：
#   ./check-update.sh                 # 检查版本，若有更新则询问是否安装
#   ./check-update.sh --check-only    # 只检查并报告，不下载、不安装（适合 cron 监控）
#   ./check-update.sh --yes           # 发现新版本直接安装，无需确认（适合自动更新）
#
# 环境变量：
#   HEALTH_URL     本地服务健康检查地址（默认 http://127.0.0.1:8787/health）
#   INSTALL_DIR    sync-server 二进制所在目录（默认脚本所在目录）
#   SERVICE_NAME   systemd 服务名；设置后更新完成会执行 systemctl restart <name>
#   CHECK_ONLY=1   等同于 --check-only
#   ASSUME_YES=1   等同于 --yes
#   REPO           GitHub 仓库（默认 lifay9092/tasktong）
#
# 依赖：curl、tar、sha256sum、sort（Ubuntu 自带）；可选 systemctl。
set -euo pipefail

REPO="${REPO:-lifay9092/tasktong}"
HEALTH_URL="${HEALTH_URL:-http://127.0.0.1:8787/health}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
INSTALL_DIR="${INSTALL_DIR:-$SCRIPT_DIR}"
VERSION_FILE="$INSTALL_DIR/.version"
BIN="$INSTALL_DIR/sync-server"
SERVICE_NAME="${SERVICE_NAME:-}"
CHECK_ONLY="${CHECK_ONLY:-0}"
ASSUME_YES="${ASSUME_YES:-0}"

for arg in "$@"; do
  case "$arg" in
    --check-only) CHECK_ONLY=1 ;;
    --yes|-y)     ASSUME_YES=1 ;;
    -h|--help)
      sed -n '2,20p' "$0"
      exit 0 ;;
    *) echo "未知参数：$arg（用 --help 查看用法）" >&2; exit 2 ;;
  esac
done

log()  { echo "[检查更新] $*"; }
warn() { echo "[检查更新] 警告：$*" >&2; }
die()  { echo "[检查更新] 错误：$*" >&2; exit 1; }

command -v curl >/dev/null || die "缺少 curl"
command -v tar >/dev/null || die "缺少 tar"
command -v sha256sum >/dev/null || die "缺少 sha256sum"

# ---------- 1. 本地版本 ----------
# 优先从运行中的服务 /health 读取（无需 token）；服务未启动则读安装时写入的 .version 文件
local_version=""
if curl -fsS --max-time 5 "$HEALTH_URL" > /tmp/tasktong-health.$$ 2>/dev/null; then
  local_version="$(grep -o '"version"[[:space:]]*:[[:space:]]*"[^"]*"' /tmp/tasktong-health.$$ \
    | head -1 | sed -E 's/.*"version"[[:space:]]*:[[:space:]]*"([^"]*)".*/\1/')"
  rm -f /tmp/tasktong-health.$$
fi
if [ -z "$local_version" ] && [ -f "$VERSION_FILE" ]; then
  local_version="$(tr -d '[:space:]' < "$VERSION_FILE")"
fi
if [ -z "$local_version" ]; then
  warn "无法从 $HEALTH_URL 或 $VERSION_FILE 获取本地版本，将把任何最新版本都视为可更新"
  local_version="0.0.0"
fi
log "当前版本：$local_version"

# ---------- 2. 最新版本（GitHub Releases） ----------
API="https://api.github.com/repos/$REPO/releases/latest"
log "正在查询最新版本：$API"
curl -fsS --max-time 20 "$API" > /tmp/tasktong-latest.$$ \
  || die "无法访问 GitHub Releases API，请检查网络"
latest_tag="$(grep -o '"tag_name"[[:space:]]*:[[:space:]]*"v[^"]*"' /tmp/tasktong-latest.$$ \
  | head -1 | sed -E 's/.*"v([^"]*)".*/\1/')"
rm -f /tmp/tasktong-latest.$$
[ -n "$latest_tag" ] || die "无法从 Release 响应中解析 tag_name"
log "最新版本：$latest_tag"

# ---------- 3. 版本比较 ----------
version_gt() {
  # $1 > $2 时返回 0；用 GNU sort -V，Ubuntu 自带
  [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -n1)" = "$1" ] && [ "$1" != "$2" ]
}

if ! version_gt "$latest_tag" "$local_version"; then
  log "已是最新版本，无需更新（$local_version）"
  exit 0
fi
log "发现新版本：$local_version → $latest_tag"

if [ "$CHECK_ONLY" = "1" ]; then
  log "仅检查模式，退出（不下载、不安装）"
  exit 0
fi

if [ "$ASSUME_YES" != "1" ]; then
  read -r -p "是否立即更新到 v$latest_tag？[y/N] " answer
  case "$answer" in
    y|Y|yes|YES) ;;
    *) log "已取消"; exit 0 ;;
  esac
fi

# ---------- 4. 下载、校验、安装 ----------
TAG="v$latest_tag"
TGZ="sync-server-${TAG}-linux-x86_64.tar.gz"
BASE="https://github.com/$REPO/releases/download/$TAG"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

log "下载 $TGZ ..."
curl -fsSL --retry 3 --max-time 300 -o "$TMP/$TGZ" "$BASE/$TGZ" || die "下载失败"
curl -fsSL --retry 3 --max-time 60 -o "$TMP/$TGZ.sha256" "$BASE/$TGZ.sha256" || die "下载 sha256 失败"

log "校验 sha256 ..."
( cd "$TMP" && sha256sum -c "$TGZ.sha256" ) || die "校验失败，已中止安装"

log "解压 ..."
tar -xzf "$TMP/$TGZ" -C "$TMP" || die "解压失败"
[ -x "$TMP/sync-server" ] || die "压缩包内缺少 sync-server 可执行文件"

# 先写新文件再原子替换，避免 Text file busy（服务正在运行）
if [ -f "$BIN" ]; then
  cp -f "$BIN" "$INSTALL_DIR/sync-server.bak" && log "已备份旧版到 sync-server.bak"
fi
cp -f "$TMP/sync-server" "$BIN.new"
chmod 755 "$BIN.new"
mv -f "$BIN.new" "$BIN"
printf '%s\n' "$latest_tag" > "$VERSION_FILE"
log "已安装 v$latest_tag 到 $BIN"

# ---------- 5. 可选：重启 systemd 服务 ----------
if [ -n "$SERVICE_NAME" ]; then
  if command -v systemctl >/dev/null 2>&1; then
    log "重启服务 $SERVICE_NAME ..."
    systemctl restart "$SERVICE_NAME" || warn "重启失败，请手动执行：systemctl restart $SERVICE_NAME"
  else
    warn "未找到 systemctl，跳过重启"
  fi
else
  log "未设置 SERVICE_NAME，跳过重启；请手动重启服务以使新版本生效"
fi

log "更新完成。"
