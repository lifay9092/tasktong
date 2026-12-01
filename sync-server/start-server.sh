#!/usr/bin/env bash
# 任务通 Sync Server 启动脚本（Linux x86_64）
# 启动前自动停止旧进程（先查 pid 文件，再按进程名兜底），然后以后台方式启动并记录新 pid。
set -euo pipefail
cd "$(dirname "$0")"

BIN="./sync-server"
PID_FILE="./sync-server.pid"
PROC_NAME="sync-server"
LISTEN="${SYNC_LISTEN:-0.0.0.0:38787}"

if [ ! -x "$BIN" ]; then
  echo "[提示] 未找到 sync-server 可执行文件，请先从 GitHub Release 下载并解压到本目录" >&2
  exit 1
fi

# 优先使用环境变量，未设置时给出提示
if [ -z "${SYNC_TOKEN:-}" ]; then
  echo "[提示] 请先设置 API Token：export SYNC_TOKEN='你的密钥'" >&2
  echo "[示例] SYNC_TOKEN='你的密钥' SYNC_LISTEN='0.0.0.0:38787' ./start-server.sh" >&2
  exit 1
fi

# ---------- 停止旧进程 ----------
# 先优雅终止（SIGTERM），最多等 5 秒，仍在则 SIGKILL 强杀
stop_old() {
  local stopped=0
  # 1) pid 文件记录的旧进程（上次由本脚本启动）
  if [ -f "$PID_FILE" ]; then
    local old_pid
    old_pid="$(cat "$PID_FILE" 2>/dev/null || true)"
    if [ -n "$old_pid" ] && kill -0 "$old_pid" 2>/dev/null; then
      echo "[停止] 发现旧进程 (pid=$old_pid)，发送 SIGTERM ..."
      kill "$old_pid" 2>/dev/null || true
      for _ in $(seq 1 10); do
        kill -0 "$old_pid" 2>/dev/null || break
        sleep 0.5
      done
      if kill -0 "$old_pid" 2>/dev/null; then
        echo "[停止] 未退出，强制 SIGKILL"
        kill -9 "$old_pid" 2>/dev/null || true
      fi
      stopped=1
    fi
    rm -f "$PID_FILE"
  fi
  # 2) 兜底：按进程名精确匹配（覆盖手动启动、pid 文件丢失的情况）
  local p
  for p in $(pgrep -x "$PROC_NAME" 2>/dev/null || true); do
    echo "[停止] 发现残留进程 (pid=$p)，发送 SIGTERM ..."
    kill "$p" 2>/dev/null || true
    for _ in $(seq 1 10); do
      kill -0 "$p" 2>/dev/null || break
      sleep 0.5
    done
    if kill -0 "$p" 2>/dev/null; then
      kill -9 "$p" 2>/dev/null || true
    fi
    stopped=1
  done
  if [ "$stopped" = "1" ]; then
    echo "[完成] 旧进程已停止"
  else
    echo "[信息] 未发现旧进程"
  fi
}

stop_old

# ---------- 后台启动 ----------
echo "[启动] 任务通 Sync Server（$LISTEN）"
echo "[提示] 正式部署请设置 SYNC_TLS_CERT / SYNC_TLS_KEY 启用 HTTPS"
nohup "$BIN" --listen "$LISTEN" > server.log 2>&1 &
new_pid=$!
echo "$new_pid" > "$PID_FILE"

# 简单启动确认：2 秒后进程仍存活即认为成功
sleep 2
if kill -0 "$new_pid" 2>/dev/null; then
  echo "[完成] 已启动 (pid=$new_pid)，日志: server.log"
else
  echo "[失败] 进程启动后立即退出，请查看 server.log" >&2
  rm -f "$PID_FILE"
  exit 1
fi
