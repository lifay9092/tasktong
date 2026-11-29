# 多端数据存储 / 同步方案 v2.1（HTTP API · 单权威源）

> 提出日期：2026-11-29
> 状态：**阶段 0/1/2/3/4 全部完成**
> 本版取代 PRD v0.2 中"纯 WebDAV、零后端"的决策，以及 v2.0 草案中的多用户/空间模型。

---

## 0. 已确认决策

| # | 决策 | 结果 |
|---|---|---|
| 1 | WebDAV | **保留为 legacy 可切换**，不立即删除 |
| 2 | 后端技术栈 | **Rust + Axum** |
| 3 | 部署 | **用户自建服务器** |
| 4 | "共享"的含义 | **所有端共享同一个服务端 + 数据库，服务端是唯一权威数据源**；桌面端/APP 端本地只做临时缓存，全部从服务端推拉。**不是多用户协作** |
| 5 | TLS | 已有**自签名证书** |

> 关键澄清：本方案中的"共享" = 单一权威源（single source of truth），不是多人协作空间。
> 因此**不需要** Space / 成员角色 / 邀请 / 任务负责人等概念。数据模型保持单用户。

---

## 1. 为什么改（回顾）

真机联调暴露的问题是 WebDAV 作为同步后端的**结构性缺陷**，而非实现 bug：

- 自签名/过期证书 → 客户端被迫全局放行 TLS 校验（安全隐患）
- 凭据无账号体系 → 密码在安全存储与 SQLite 间不一致导致 401
- 靠 PROPFIND 解析各家 XML 发现变更（前缀/大小写/编码各异）
- 靠文件名时间戳排序回放 → 设备时钟漂移即乱序
- `seen_files` 无限增长，无服务端游标
- 冲突用客户端 `updated_at` 判定 → 无权威时序
- 各端都写 `tasks.json` 快照 → 互相覆盖
- 盲轮询 20~120 秒，无推送

**新方案的根本改变**：服务端持有唯一权威数据库，分配单调递增 `rev`；客户端本地降级为缓存。

---

## 2. 架构

```
        ┌────────────────┐      ┌──────────────────┐
        │ Tauri 桌面端    │      │ Flutter APP 端    │
        │ 本地 SQLite=缓存│      │ 本地 SQLite=缓存  │
        └───────┬────────┘      └────────┬─────────┘
                │   HTTPS (自签名证书)     │
                │   Bearer Token 认证      │
                └────────┬────────────────┘
                         ▼
          ┌──────────────────────────────┐
          │  任务通 Sync Server (Axum)   │
          │  ─ 唯一权威数据源             │
          │  ─ SQLite: 实体表 + 变更日志  │
          │  ─ 分配 rev / 判冲突 / SSE    │
          └──────────────┬───────────────┘
                         ▼
                  server.db（权威库）
                  定期备份 / 可迁移
```

**端侧定位变化**：
- 本地 SQLite 不再是"数据源"，而是**离线缓存 + 未推送变更队列**；
- 任何读取优先查本地（快），但权威以服务端为准；
- 启动时、轮询时、SSE 事件时从服务端拉取并覆盖本地；
- 本地修改进变更队列，推送到服务端成功后才清除。

---

## 3. 自签名证书处理（重要）

不能用"全局放行所有证书"（当前 APP 的 `badCertificateCallback => true` 是临时补丁，不安全）。正确做法：

**方案 A（推荐）：客户端内置自签 CA**
1. 用 openssl 生成私有 CA，再用该 CA 签发服务器证书（SAN 含域名/IP）；
2. 服务端只配服务器证书 + 私钥；
3. 桌面端（reqwest）用 `add_root_certificate(ca)`；
4. APP 端用 `SecurityContext()` + `setTrustedCertificatesBytes(caBytes)`；
5. 客户端随安装包内置 CA 证书，或首次使用时导入。

**方案 B（简单）：保留 `insecure` 开关**
- 服务端仍用自签证书；客户端显式勾选"跳过证书校验"才放行；
- 与现有 WebDAV legacy 行为一致，但仅对新 API 客户端生效。

首版**两者都支持**：默认走方案 A（内置 CA），配置里可切到方案 B（insecure）。

---

## 4. 认证（单用户 token）

无多用户，用一个静态 API Token 即可：

```
POST /v1/auth/verify   {token}  → 200 {ok:true} / 401
```

- 服务端配置 `API_TOKEN`（环境变量或配置文件）；
- 客户端登录后填一次 token，存 keyring / 安全存储；
- 所有 API 带 `Authorization: Bearer <token>`；
- 后续可扩展为 JWT，接口不变。

---

## 5. HTTP API 契约（v1）

### 5.1 拉取变更
```
GET /v1/sync?since=<rev>&limit=500
Authorization: Bearer <token>
→ 200 {
    "changes": [
      {"id":"uuid","rev":123,"entity_type":"task","entity_id":"...",
       "op":"update","payload":{...完整实体...},"timestamp":"..."}
    ],
    "next_rev": 123,
    "has_more": false,
    "server_time": "2026-11-29T..."
  }
```

### 5.2 推送变更
```
POST /v1/sync
Authorization: Bearer <token>
Content-Type: application/json
{
  "device_id": "uuid",
  "changes": [
    {"id":"uuid","entity_type":"task","entity_id":"...",
     "op":"update","base_rev":120,"payload":{...完整实体...},
     "timestamp":"..."}
  ]
}
→ 200 {
    "applied": 2,
    "server_rev": 125,
    "conflicts": [
      {"entity_type":"task","entity_id":"...",
       "server_payload":{...},"reason":"base_rev_mismatch"}
    ]
  }
```

- 服务端为每条变更**原子分配 `rev`**（单调递增）；
- `base_rev` = 客户端修改时看到的该实体版本：
  - `base_rev == 服务端当前 rev` → 接受；
  - 不等 → 记为冲突，返回服务端版本，由客户端按 LWW 或手动合并；
- 冲突不做静默覆盖（避免丢数据），返回给端侧处理。

### 5.3 首连 / 全量
```
GET /v1/snapshot
→ { "tasks":[...], "directories":[...], "categories":[...],
    "templates":[...], "server_rev": 123 }
```
新设备首次接入或本地库丢失时，一次性拉全量重建缓存。

### 5.4 实时事件（SSE，可选）
```
GET /v1/events?since=<rev>   (text/event-stream)
event: change
data: {"rev":125,"entity_type":"task","entity_id":"..."}
```
收到事件 → 立即 `GET /v1/sync?since=本地rev`；断开降级为 30 秒轮询。

### 5.5 导入（WebDAV 迁移）
```
POST /v1/import
{ "tasks":[...], "directories":[...], "categories":[...], "templates":[...] }
→ { "imported": 123, "server_rev": 130 }
```
从 WebDAV 的 `tasks.json` 等快照一次性导入，保留原 ID。

### 5.6 健康检查
```
GET /health  → 200 {"status":"ok","rev":123}
```

---

## 6. 冲突语义

- 权威时序 = **服务端 `rev`**，不再用客户端时间戳；
- 真并发 = 客户端 `base_rev` 落后于服务端；
- 服务端**不静默覆盖**，把冲突连同服务端版本返回；
- 端侧策略：
  - 默认 LWW：接受服务端版本，本地被覆盖版本存 `conflicts` 表供手动合并；
  - 用户在冲突页选"保留本地 / 保留服务端 / 合并" → 作为新变更推送（`base_rev` = 最新服务端 rev）。

---

## 7. 实体格式

与 `同步协议.md` v1 **完全一致**，仅新增服务端字段：

- ChangeLog 增加 `rev`（服务端分配）；
- 推送时增加 `base_rev`（客户端基准版本）。

Task / Directory / Category / Template / Attachment / Subtask 的 JSON 字段不变，两端模型层无需重写。

---

## 8. 服务端实现要点

- **Rust + Axum + tokio + rusqlite(bundled)**；
- 权威库表：
  ```
  entities(type, id, rev, deleted, data JSON)   -- 当前实体状态
  changes(rev INTEGER PRIMARY KEY AUTOINCREMENT, id, type, entity_id, op, payload, timestamp)
  kv(key, value)                                -- server_rev 等
  ```
- 推送在**单个 SQLite 事务**内完成：校验 base_rev → 分配 rev → 写 entities + changes；
- 幂等：变更 `id` 唯一索引，重复推送跳过；
- 单用户静态 token 中间件；
- TLS：rustls + 自签证书（axum-server）；
- 单二进制部署，配置文件指定 db 路径 / 端口 / token / 证书路径。

---

## 9. 迁移与兼容路径（不做硬切）

1. **阶段 1（本轮）**：后端可运行，API 冻结，curl 验证推拉；
2. **阶段 2**：两端抽象 `SyncTransport`，新增 `HttpTransport`；设置页选"WebDAV(legacy) / 任务通云(HTTP)"；
3. **阶段 3**：`/v1/import` 导入现有 WebDAV 数据；
4. **阶段 4**：默认切到 HTTP，WebDAV 保留为 legacy；
5. **阶段 5**：SSE 实时推送。

阶段 2 之前两端继续用 WebDAV，零风险。

### 当前进度（2026-11-29）

- ✅ 阶段 1：后端 `sync-server/` 完成，7 项测试 + curl 端到端验证
- ✅ 阶段 2：
  - APP 端 `lib/data/http_transport.dart`：bootstrap / push(base_rev) / pull(since) / 冲突记录；设置页新增「任务通云 / WebDAV」切换 + 地址/token 配置；token 存安全存储；本地库 v2 增加 `entity_revs`
  - 桌面端 `src-tauri/src/http_sync.rs`：同样接入 API v1；命令层 `sync_now` 按 backend 分发，新增 `test_http_connection` / `http_bootstrap` / `save_http_token`；Vue 设置页同步新增切换与 token 配置
- ✅ 阶段 3：WebDAV 数据一键导入 —— 两端设置页「上传本地数据」按钮 → `POST /v1/import`，保留原 ID 幂等导入
- ✅ 阶段 4：SSE 实时推送 —— 服务端 `/v1/events`（since 补发 + 广播 + 心跳）；两端监听事件立即同步，断线自动重连且轮询始终兜底
  - APP：纯 Dart SSE 流解析（`HttpSyncTransport.listenEvents`），零新依赖
  - 桌面：reqwest `bytes_stream()` + watch 通道取消

最终验证（2026-11-29）：后端 7/7、桌面 36/36、Dart 7/7 测试通过；`flutter analyze` 干净；APK debug 构建成功；Tauri MSI + NSIS 构建成功。

---

## 10. 工作量

| 阶段 | 内容 | 预估 |
|---|---|---|
| 1 | Rust/Axum 后端（认证+sync+冲突+导入+TLS） | 1~2 周 |
| 2 | 两端 Transport 抽象 + 设置切换 | 各 3~5 天 |
| 3 | 导入工具 | 1~2 天 |
| 4 | SSE + 轮询降级 | 3~5 天 |

---

## 11. 下一步

- 冻结 API 契约（OpenAPI / Markdown）→ 见 `HTTP-API契约.md`
- 实现后端 → `sync-server/`
