# 任务通 · 项目指令（AGENTS.md）

> 本文件为开发代理（及未来协作者）提供项目级约束，随项目持续演进。

## 项目结构

```
LerverWork/
├── task-app/          # 桌面端（Tauri + Vue 3 + TS）
│   ├── src/           #   Vue 前端
│   └── src-tauri/     #   Rust 后端（SQLite / 同步 / 通知 / 悬浮窗）
├── task-app-mobile/   # 移动端（Flutter）
│   └── lib/           #   domain / data / state / ui
├── sync-server/       # 同步服务（Rust + Axum + SQLite，HTTP 单权威源）
└── *.md               # 文档（见下）
```

## 文档体系与维护约定（重要）

项目根目录的 Markdown 文档各司其职，**改代码必须同步更新对应文档，同一提交内完成**：

| 文档 | 职责 | 何时更新 |
|------|------|----------|
| `需求文档.md` | PRD：产品"要什么"（功能清单、非功能需求） | 需求变更/冻结时 |
| **`业务逻辑文档.md`** | **功能模块的业务逻辑实现描述**：数据来源、处理规则、关键交互、边界行为（如悬浮窗提醒列表来源、快捷功能；任务/提醒/同步/设置等） | **每次功能迭代或行为变更**（本文档重点） |
| `HTTP-API契约.md` | HTTP 单权威源接口契约 | API 变更时 |
| `同步协议.md` | 跨端数据模型与同步协议 v1 | 协议变更时 |
| `自动更新方案.md` | 三端自动更新/发版方案 | 发版机制变更时 |

**更新规则**：
1. 新增功能 → 在 `业务逻辑文档.md` 对应模块章节补充数据来源/处理规则/边界行为。
2. 行为变更 → 修改对应段落描述（不要只改代码不改文档）。
3. 字段新增/重命名 → 同步更新三处模型（`task-app/src-tauri/src/models.rs`、`task-app-mobile/lib/domain/models.dart`、`sync-server/src/models.rs`）+ `业务逻辑文档.md` §2 字段表 + 相关契约文档。
4. `业务逻辑文档.md` 顶部「版本/日期」与「变更记录」每次实质变更后更新，版本对齐最近发版 tag。

## 跨端一致性约束

- 数据模型字段在 `models.rs` / `models.dart` / 服务端 `models.rs` **三处严格对齐**（字段名、命名、语义）。
- 同步协议变更必须先冻结协议文档，再改两端实现。

## 常用命令

- 桌面端：`cd task-app && npm run tauri dev` / `npm run tauri build`
- 移动端：`cd task-app-mobile && flutter run` / `flutter build apk`
- 同步服务：`cd sync-server && cargo run -- --token <TOKEN> --listen 0.0.0.0:8787`
