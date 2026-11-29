# 任务通 · Flutter 移动端

与 `../task-app`（Tauri 桌面端）通过自建 WebDAV 多端协同，纯 WebDAV 零后端。

## 运行

```bash
flutter pub get
flutter run              # 选择 Android 设备 / Chrome / Windows 桌面
flutter build apk --debug
flutter test
flutter analyze
```

产物：`build/app/outputs/flutter-apk/app-debug.apk`

### 在模拟器运行

直接双击 `运行APP.bat`：它会自动检测已运行的 Android 模拟器；若没有，则启动 `Pixel_6_Pro_API_32`（x86_64 镜像，兼容 x86_64 主机），等待开机后执行 `flutter run -d <serial>`。

> 注意：另一个 AVD `Medium_Phone_API_34` 使用 arm64 系统镜像，在 x86_64 主机上无法启动，请勿选用。

## 架构

```
lib/
├── domain/models.dart        # 协议 v1.0 实体（与 models.rs 逐字段对齐）
├── data/
│   ├── local_store.dart      # sqflite 本地仓 + 变更日志 + LWW
│   ├── sync_engine.dart      # WebDAV 客户端 + 推/拉/冲突
│   └── notification_service.dart
├── state/app_state.dart      # Riverpod providers + 写入动作 + 轮询控制器
└── ui/screens/               # 首页(列表/日历/看板)、快速录入、详情、设置等
```

## 关键约束

- 同步协议见 [`../同步协议.md`](../同步协议.md)，字段/时间格式/变更文件名规则不得偏离。
- WebDAV 密码只写 `flutter_secure_storage`，不落 SQLite / 快照。
- Android 要求 `minSdk 23` + core library desugaring（`flutter_local_notifications` 依赖）。
- Flutter 3.41.5 / Dart 3.11.3；依赖版本已针对该 SDK 固定，升级 SDK 前不要随意升版本。

## 已实现功能

P0：快速录入、目录、任务字段、分类、到期提醒、通知中心、日历/列表/看板、WebDAV 同步、多端协同。
P1：搜索过滤、子任务、回收站、离线操作、模板、通知历史。
P2：主题、提醒规则、冲突手动合并。

未实现（移动端 P2）：语音/OCR、多 WebDAV 配置、附件上传、锁屏快捷添加。
