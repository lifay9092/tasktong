# 任务通 Sync Server HTTP API 契约 v1（冻结）

> 日期：2026-11-29
> 状态：**冻结**。后端与桌面端/APP 端实现均以本文为准。
> 配套设计：`HTTP同步与共享方案.md`；实体字段沿用 `同步协议.md` v1。

## 通用

- Base URL：`https://<host>:<port>`（自签证书，客户端内置 CA 或显式 insecure）
- 除 `/health` 外所有端点需 `Authorization: Bearer <API_TOKEN>`
- 请求/响应 JSON 使用 UTF-8；实体字段 snake_case
- 时间：RFC3339 UTC（与 `chrono::Utc::now().to_rfc3339()` 兼容）

## 错误响应

```json
{ "error": "unauthorized", "message": "invalid token" }
```

HTTP 状态码：`400` 参数错误 / `401` token 无效 / `409` 冲突（仅 sync 的 conflicts 字段，非 HTTP 409）/ `500` 服务端错误。

## GET /health

```json
{ "status": "ok", "rev": 123, "version": "0.1.0" }
```

## POST /v1/auth/verify

请求：`{ "token": "..." }`
响应：`{ "ok": true }`；401：`{ "error": "unauthorized", "message": "..." }`

## GET /v1/snapshot

首连/全量重建用。

```json
{
  "tasks": [ /* Task v1 */ ],
  "directories": [ /* Directory v1 */ ],
  "categories": [ /* Category v1 */ ],
  "templates": [ /* Template v1 */ ],
  "server_rev": 123
}
```

## GET /v1/sync

参数：
- `since`: int，客户端已应用的最后 `rev`（首次为 0）
- `limit`: int，默认 500，最大 1000

```json
{
  "changes": [
    {
      "id": "uuid",
      "rev": 123,
      "entity_type": "task|directory|category|template",
      "entity_id": "uuid",
      "op": "add|update|delete",
      "payload": { /* 完整实体 v1 */ },
      "timestamp": "2026-11-29T..."
    }
  ],
  "next_rev": 123,
  "has_more": false,
  "server_time": "2026-11-29T..."
}
```

- `next_rev` = 本批最后一条的 `rev`；无变更时 = 请求的 `since`；
- 客户端持久化 `next_rev` 到 `kv.server_rev`，下次从这里继续。

## POST /v1/sync

```json
{
  "device_id": "uuid",
  "changes": [
    {
      "id": "uuid",
      "entity_type": "task|directory|category|template",
      "entity_id": "uuid",
      "op": "add|update|delete",
      "base_rev": 120,
      "payload": { /* 完整实体 v1 */ },
      "timestamp": "2026-11-29T..."
    }
  ]
}
```

响应：

```json
{
  "applied": 2,
  "server_rev": 125,
  "conflicts": [
    {
      "id": "uuid",
      "entity_type": "task",
      "entity_id": "uuid",
      "reason": "base_rev_mismatch",
      "server_payload": { /* 服务端当前实体 */ },
      "server_rev": 124
    }
  ],
  "applied_revs": [
    { "change_id": "uuid", "entity_type": "task", "entity_id": "uuid", "rev": 125 }
  ]
}
```

> `applied_revs`（2026-12-03 增补，前向兼容字段，旧客户端忽略）：每条**被接受的变更**写入后的实体级 rev。
> 客户端必须按它逐条更新本地 `entity_rev`，**不能用全局 `server_rev` 覆盖所有实体**——批量推送时各实体 rev 不同，
> 错误赋值会导致后续推送 `base_rev` 偏大、被判冲突且用户解决后仍反复冲突。
> 冲突实体不出现在 `applied_revs` 中，其 `entity_rev` 保持推送前的值。

服务端规则：
1. 整个请求在单个 SQLite 事务内处理；
2. 变更 `id` 已存在 → 幂等跳过（计入 `applied`）；
3. `base_rev == entities.rev`（或实体不存在且 `base_rev == 0`）→ 接受：
   - `rev = ++global_rev`；
   - upsert `entities(type,id,rev,deleted,data)`；
   - insert `changes(rev,id,type,entity_id,op,payload,timestamp)`；
   - 将该实体的 `(change_id, entity_type, entity_id, rev)` 追加到 `applied_revs`；
4. `base_rev` 不匹配 → 不覆盖，加入 `conflicts`；
5. `server_rev` = 事务结束后的全局 `rev`。

## GET /v1/events (SSE, 可选)

```
event: change
data: {"rev":125,"entity_type":"task","entity_id":"uuid"}

event: heartbeat
data: {}
```

- `?since=<rev>`：连接后先补发 since 之后的事件，再持续推送；
- 每 30 秒 heartbeat 保活；
- 客户端收到 `change` → 立即 `GET /v1/sync?since=本地rev`；
- 断线 → 降级为 30 秒轮询。

## POST /v1/import

从 WebDAV 快照导入（保留原 ID），一次性操作。

```json
{
  "tasks": [], "directories": [], "categories": [], "templates": []
}
→ { "imported": 123, "server_rev": 130 }
```

- 每条实体作为一次 `add` 变更写入，分配新 `rev`；
- 若实体已存在则跳过（幂等）；
- 密码 / 设置不导入。


## GET /v1/report

周报/月报日志统计。基于服务端 `changes` 表（全端共享的权威变更时间线）按天聚合任务的新建/修改/完成/删除，供桌面端生成周报/月报。

参数：

| 参数 | 类型 | 说明 |
|---|---|---|
| `start` | string | 开始日期 `YYYY-MM-DD`（客户端当地日期，闭区间，必填） |
| `end` | string | 结束日期 `YYYY-MM-DD`（客户端当地日期，闭区间，必填） |
| `tz_offset_minutes` | int | 客户端时区相对 UTC 的偏移分钟数（东八区 = 480），默认 `480` |
| `category_id` | string? | 按分类过滤（可选） |
| `directory_id` | string? | 按目录过滤（可选） |
| `keyword` | string? | 按任务名/描述关键字过滤（可选） |

响应：

```json
{
  "start_date": "2026-12-15",
  "end_date": "2026-12-21",
  "totals": {
    "created": 5, "updated": 12, "completed": 3, "deleted": 1,
    "tasks": 8, "active_days": 4
  },
  "days": [
    {
      "date": "2026-12-15",
      "created": 2, "updated": 3, "completed": 1, "deleted": 0,
      "items": [
        {
          "id": "change-uuid",
          "entity_id": "task-uuid",
          "timestamp": "2026-12-15T01:00:00Z",
          "action": "created",
          "task_name": "写周报",
          "category_id": null,
          "directory_id": null,
          "priority": "medium",
          "origin": "all",
          "changes": []
        }
      ]
    }
  ],
  "earliest_log_at": "2026-11-29T08:00:00Z"
}
```

说明：
- `action`：`created` / `updated` / `completed` / `deleted` / `restored`，按 `entity_id` 历史顺序判定（窗口前的旧任务被修改仍判 `updated`）；
- `changes`：与同实体上一条 payload 对比的关键字段变化摘要（如「优先级 中→高」「状态 待办→已完成」）；
- `timestamp` 为发起变更的设备本地时刻（UTC RFC3339），按 `tz_offset_minutes` 换算为当地日期分组；
- `origin` 恒为 `all`（服务端 `changes` 表不区分来源设备，覆盖所有端）；
- `earliest_log_at` 为服务端最早任务变更时刻，用于界面提示历史完整性。

## 备份管理（管理端点，需 Bearer token）

服务端每天自动备份一次数据库（`sync-server-YYYY-MM-DD.db`，VACUUM INTO 一致性快照），仅保留最近 30 天。备份目录默认在数据库同目录 `backups/`，可用 `SYNC_BACKUP_DIR` / `--backup-dir` 覆盖，`SYNC_BACKUP_RETENTION_DAYS` 调整保留天数。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/v1/backups` | 列出备份 → `{ "backups": [{ "name": "sync-server-2026-11-30.db", "size": 4194304, "created_at": "..." }] }`（最新在前） |
| POST | `/v1/backups` | 立即备份（当天已有则直接返回已有备份）→ `BackupInfo` |
| DELETE | `/v1/backups/:name` | 删除指定备份（文件名严格校验，防目录穿越）→ `{ "deleted": "..." }` |

- 三个端点均需 `Authorization: Bearer <token>`；
- `name` 必须严格匹配 `sync-server-YYYY-MM-DD.db`，否则返回 500 错误。

## 实体格式

沿用 `同步协议.md` v1 的 Task / Directory / Category / Template / Attachment / Subtask。
唯一差异：ChangeLog 多 `rev`（服务端分配），推送请求多 `base_rev`（客户端基准版本）。
