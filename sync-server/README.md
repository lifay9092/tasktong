# 任务通 Sync Server

单权威数据源服务（Rust + Axum + SQLite）。桌面端 / APP 端本地 SQLite 仅作离线缓存，所有数据从本服务推拉。

## 构建与发布

官方发布产物为 **Linux x86_64**（Ubuntu 20.04+ / 内核 6.8 验证），从 GitHub Releases 下载：

```bash
# 下载 sync-server-<版本>-linux-x86_64.tar.gz 后解压
tar -xzf sync-server-v0.3.0-linux-x86_64.tar.gz
chmod +x sync-server
./sync-server --version
```

## 检查与自动更新

发布包内附 `check-update.sh`，从 GitHub Releases 检查新版本并可选自动安装：

```bash
# 只检查，不安装（适合 cron / 监控）
./check-update.sh --check-only

# 检查并交互式确认安装
./check-update.sh

# 无人值守自动安装（可选：SYSTEMD 服务名会在装完自动重启）
SERVICE_NAME=tasktong ./check-update.sh --yes
```

脚本读取本地版本：优先请求运行中服务的 `/health`（无需 token），服务未启动则读取同目录 `.version` 文件；
发现新版本后从 GitHub 下载对应 `sync-server-vX.Y.Z-linux-x86_64.tar.gz`，用随附 `.sha256` 校验，再原子替换二进制并备份旧版为 `sync-server.bak`。
可用环境变量覆盖默认行为：`HEALTH_URL`、`INSTALL_DIR`、`SERVICE_NAME`、`REPO`。

## 日志

服务同时输出到控制台和 `logs/sync-server.<日期>.log`（按天轮转，目录为数据库文件所在目录下的 `logs/`）。
日志包含每条 push/pull 的设备、变更数、成功/冲突数、耗时与冲突详情，便于追溯同步异常。
用 `RUST_LOG=debug` 启动可看到更详细的 pull 日志。

本地源码构建（需要 Rust）：

```bash
cargo build --release
# 产物 target/release/sync-server
```

本地打包发布产物（二进制 + check-update.sh + .version + sha256，输出到 `dist/`）：

```bash
# 已构建好时直接打包
./package.sh

# 未构建时先 cargo build --release 再打包
./package.sh --release

# 指定 tag（与 CI 一致）
TAG=v0.5.0 ./package.sh
```

产物命名：Linux 为 `sync-server-vX.Y.Z-linux-x86_64.tar.gz`，Windows 为
`sync-server-vX.Y.Z-windows-x86_64.zip`，均附 `.sha256`。CI 发版复用同一个脚本。

## 运行

开发（明文 HTTP，仅本机/内网测试）：

```bash
sync-server --token 你的密钥 --listen 127.0.0.1:8787 --db ./sync-server.db
```

正式（HTTPS，自签证书）：

```bash
sync-server --token 你的密钥 \
  --listen 0.0.0.0:8787 \
  --db /opt/tasktong/sync-server.db \
  --tls-cert /opt/tasktong/cert.pem \
  --tls-key /opt/tasktong/key.pem
```

也可用环境变量：`SYNC_TOKEN` / `SYNC_LISTEN` / `SYNC_DB` / `SYNC_TLS_CERT` / `SYNC_TLS_KEY`。

## API

契约见 `../HTTP-API契约.md`。核心端点：

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/health` | 健康检查（无需 token） |
| POST | `/v1/auth/verify` | 验证 token |
| GET | `/v1/snapshot` | 全量快照（首连） |
| GET | `/v1/sync?since=&limit=` | 拉取变更 |
| POST | `/v1/sync` | 推送变更 |
| POST | `/v1/import` | 从 WebDAV 快照导入 |
| GET | `/v1/backups` | 列出数据库备份 |
| POST | `/v1/backups` | 立即备份（当天已有则不重复） |
| DELETE | `/v1/backups/:name` | 删除指定备份 |

除 `/health` 外均需 `Authorization: Bearer <token>`。

## 数据库备份

- 服务**启动即备份一次**，之后**每 24 小时**备份一次；文件名为 `sync-server-YYYY-MM-DD.db`，同一天不重复生成。
- 备份使用 SQLite `VACUUM INTO` 生成一致性快照，默认存放在数据库同目录的 `backups/`，可用 `SYNC_BACKUP_DIR` / `--backup-dir` 覆盖。
- **仅保留最近 30 天**，每次备份后自动清理过期文件；可用 `SYNC_BACKUP_RETENTION_DAYS` 调整天数。
- 桌面端与 APP 的设置页提供备份管理界面（查看、立即备份、删除），对应上面三个 API。

## 自签证书生成（示例）

```bash
openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem \
  -days 3650 -subj "/CN=your.domain" \
  -addext "subjectAltName=DNS:your.domain,IP:你的服务器IP"
```

客户端须内置此 `cert.pem` 作为信任根（推荐），或在设置中显式选择跳过校验（不推荐）。

## 数据库

SQLite 单文件，表：`entities`（当前实体）、`changes`（变更日志）、`kv`（全局 rev）。
`server_rev` 单调递增，是唯一权威时序。建议定期备份该文件。

## 测试

```bash
cargo test     # 7 项：幂等、游标、冲突、更新、删除、导入、分页
```
