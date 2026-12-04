/// Riverpod 3.x 全局状态：数据仓库、设置、同步状态与 UI 筛选。
library;

import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/legacy.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import '../data/app_logger.dart';
import '../data/http_transport.dart';
import '../data/local_store.dart';
import '../data/notification_service.dart';
import '../data/sync_engine.dart';
import '../domain/models.dart';

/// WebDAV 密码只存系统安全存储，SQLite/快照中始终为空。
/// 与设置页、main() 启动注入共用同一个 key。
const webdavPasswordKey = 'webdav_password';
/// HTTP 单权威源的 API token。
const httpTokenKey = 'http_sync_token';
final secureStorageProvider = Provider<FlutterSecureStorage>((ref) =>
    const FlutterSecureStorage(aOptions: AndroidOptions()));

final storeProvider = Provider<LocalStore>((ref) {
  throw UnimplementedError('LocalStore 需在 main() 中通过 ProviderScope.overrides 注入');
});

final syncEngineProvider = Provider<SyncEngine>((ref) => SyncEngine(ref.watch(storeProvider)));

final notificationServiceProvider =
    Provider<NotificationService>((ref) => NotificationService(ref.watch(storeProvider)));

/// 数据版本：每次本地写入 / 远端合并后递增，驱动所有列表 provider 刷新。
final dataVersionProvider = StateProvider<int>((ref) => 0);

final tasksProvider = FutureProvider<List<Task>>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).listTasks();
});

final directoriesProvider = FutureProvider<List<Directory>>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).listDirectories();
});

final categoriesProvider = FutureProvider<List<Category>>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).listCategories();
});

final templatesProvider = FutureProvider<List<TaskTemplate>>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).listTemplates();
});

final conflictsProvider = FutureProvider<List<ConflictRecord>>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).listConflicts();
});

final deletedTasksProvider = FutureProvider<List<Task>>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).listDeletedTasks();
});

final notificationsProvider = FutureProvider<List<AppNotification>>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).listNotifications();
});

final unreadCountProvider = FutureProvider<int>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).unreadCount();
});

final settingsProvider = FutureProvider<AppSettings>((ref) {
  ref.watch(dataVersionProvider);
  return ref.watch(storeProvider).settings();
});

enum HomeView { list, calendar, board }

final homeViewProvider = StateProvider<HomeView>((ref) => HomeView.list);
final selectedDirectoryProvider = StateProvider<String?>((ref) => null);
final selectedCategoryProvider = StateProvider<String?>((ref) => null);
final searchQueryProvider = StateProvider<String>((ref) => '');
final showCompletedProvider = StateProvider<bool>((ref) => true);

final syncStatusProvider = StateProvider<String>((ref) => '就绪');
final lastSyncProvider = StateProvider<String>((ref) => '');

final filteredTasksProvider = FutureProvider<List<Task>>((ref) async {
  final tasks = await ref.watch(tasksProvider.future);
  final dir = ref.watch(selectedDirectoryProvider);
  final cat = ref.watch(selectedCategoryProvider);
  final query = ref.watch(searchQueryProvider).trim().toLowerCase();
  final showDone = ref.watch(showCompletedProvider);

  return tasks.where((t) {
    if (!showDone && t.isDone) return false;
    if (dir != null && t.directoryId != dir) return false;
    if (cat != null && t.categoryId != cat) return false;
    if (query.isNotEmpty &&
        !t.name.toLowerCase().contains(query) &&
        !(t.description?.toLowerCase().contains(query) ?? false)) {
      return false;
    }
    return true;
  }).toList();
});

/// 所有 UI 写入都经过这里：落库 → 递增数据版本 → 触发同步与提醒刷新。
class AppActions {
  final Ref ref;

  AppActions(this.ref);

  LocalStore get _store => ref.read(storeProvider);

  void _changed() {
    ref.read(dataVersionProvider.notifier).state++;
    unawaited(ref.read(notificationServiceProvider).refresh());
  }

  Future<Task> saveTask(Task task) async {
    // 记录改前状态：重复任务"非 done → done"时需生成下一周期实例
    final prevStatus = task.id.isEmpty ? null : (await _store.getTask(task.id))?.status;
    final saved = await _store.saveTask(task);
    if (prevStatus != null && prevStatus != 'done' && saved.status == 'done') {
      await _spawnNextOccurrence(saved);
    }
    _changed();
    return saved;
  }

  /// 重复任务完成时生成下一周期实例。
  /// 若已存在同名同规则、到期日相同的未完成实例（如撤销后重新完成），则跳过避免重复。
  Future<void> _spawnNextOccurrence(Task done) async {
    final next = nextOccurrenceTask(done, DateTime.now());
    if (next == null) return;
    final tasks = await _store.listTasks();
    final exists = tasks.any((t) =>
        !t.deleted &&
        t.status != 'done' &&
        t.name == done.name &&
        t.recurrence == done.recurrence &&
        t.dueDate == next.dueDate);
    if (exists) return;
    await _store.saveTask(next);
  }

  Future<void> deleteTask(String id) async {
    await ref.read(notificationServiceProvider).cancelForTask(id);
    await _store.deleteTask(id);
    _changed();
  }

  Future<void> restoreTask(String id) async {
    await _store.restoreTask(id);
    _changed();
  }

  Future<void> purgeTask(String id) async {
    await _store.purgeTask(id);
    _changed();
  }

  Future<void> emptyTrash() async {
    await _store.emptyTrash();
    _changed();
  }

  Future<Directory> saveDirectory(Directory dir) async {
    final saved = await _store.saveDirectory(dir);
    _changed();
    return saved;
  }

  Future<Category> saveCategory(Category cat) async {
    final saved = await _store.saveCategory(cat);
    _changed();
    return saved;
  }

  Future<TaskTemplate> saveTemplate(TaskTemplate tpl) async {
    final saved = await _store.saveTemplate(tpl);
    _changed();
    return saved;
  }

  Future<Task> createFromTemplate(String id) async {
    final task = await _store.createFromTemplate(id);
    _changed();
    return task;
  }

  Future<void> saveSettings(AppSettings settings) async {
    await _store.saveSettings(settings);
    _changed();
  }

  Future<void> markRead(List<String> ids) async {
    await _store.markNotificationsRead(ids);
    _changed();
  }

  Future<void> markAllRead() async {
    await _store.markAllRead();
    _changed();
  }

  Future<void> clearNotifications() async {
    await _store.clearNotifications();
    _changed();
  }

  Future<void> resolveConflict(String id, String resolution, Task? merged) async {
    await _store.resolveConflict(id, resolution, merged);
    _changed();
  }
}

final actionsProvider = Provider<AppActions>((ref) => AppActions(ref));

/// 同步控制器：手动同步 + 后台轮询（与桌面端 20 秒默认一致）。
class SyncController extends StateNotifier<bool> {
  SyncController(this._ref) : super(false);

  final Ref _ref;

  Timer? _timer;
  bool _stopSse = false;

  /// 用安全存储中的密码补全配置。设置快照里密码恒为空，
  /// 同步时必须从 flutter_secure_storage 现取，否则会 401。
  Future<WebdavConfig> _cfgWithPassword(WebdavConfig cfg) async {
    if (cfg.password.isNotEmpty) return cfg;
    final password = await _ref.read(secureStorageProvider).read(key: webdavPasswordKey);
    return cfg.copyWith(password: password ?? '');
  }

  /// 构造 HTTP 传输（需要 token 从安全存储现取）。
  Future<HttpSyncTransport?> _httpTransport(AppSettings settings) async {
    if (!settings.http.isConfigured) return null;
    final token = await _ref.read(secureStorageProvider).read(key: httpTokenKey) ?? '';
    if (token.isEmpty) return null;
    return HttpSyncTransport(_ref.read(storeProvider), HttpSyncConfig(
      baseUrl: settings.http.baseUrl,
      token: token,
      insecure: settings.http.insecure,
    ));
  }

  Future<void> startPolling() async {
    _timer?.cancel();
    _stopSse = true; // 取消上一轮 SSE
    final settings = await _ref.read(settingsProvider.future);
    if (settings.sync.mode != 'auto') return;
    final configured = settings.sync.backend == 'http'
        ? settings.http.isConfigured
        : (await _cfgWithPassword(settings.webdav)).isConfigured;
    if (!configured) return;
    final seconds = settings.sync.pollIntervalSec < 10 ? 10 : settings.sync.pollIntervalSec;
    // 轮询始终保留：SSE 断线时作为兜底
    _timer = Timer.periodic(Duration(seconds: seconds), (_) => pullOnly());
    if (settings.sync.backend == 'http') {
      _stopSse = false;
      unawaited(_startSse());
    }
  }

  /// SSE 收到变更事件立即同步（推送 + 拉取）。
  Future<void> _startSse() async {
    final settings = await _ref.read(settingsProvider.future);
    final transport = await _httpTransport(settings);
    if (transport == null) return;
    await transport.listenEvents(
      (_) => pullOnly(),
      shouldStop: () async => _stopSse,
    );
  }

  void stopPolling() {
    _timer?.cancel();
    _stopSse = true;
  }

  Future<void> pullOnly() async {
    final settings = await _ref.read(settingsProvider.future);
    if (settings.sync.backend == 'http') {
      final transport = await _httpTransport(settings);
      if (transport == null) return;
      try {
        final result = await transport.syncOnce();
        if (!result.ok && result.error != null) {
          logError('sync', 'HTTP 定时拉取失败：${result.error}');
        }
        if (result.ok && (result.pulled > 0 || result.pushed > 0)) {
          _ref.read(dataVersionProvider.notifier).state++;
          _ref.read(syncStatusProvider.notifier).state =
              '已同步：↑${result.pushed} ↓${result.pulled}';
          _ref.read(lastSyncProvider.notifier).state = result.lastSyncAt;
        }
      } finally {
        transport.close();
      }
      return;
    }
    final cfg = await _cfgWithPassword(settings.webdav);
    if (!cfg.isConfigured) return;
    final result = await _ref.read(syncEngineProvider).pullOnly(cfg);
    if (result.ok && result.pulled > 0) {
      _ref.read(dataVersionProvider.notifier).state++;
      _ref.read(syncStatusProvider.notifier).state =
          '已拉取 ${result.pulled} 条变更';
      _ref.read(lastSyncProvider.notifier).state = result.lastSyncAt;
    }
  }

  Future<SyncResult> syncNow() async {
    if (state) return const SyncResult(error: '同步进行中');
    final settings = await _ref.read(settingsProvider.future);
    state = true;
    _ref.read(syncStatusProvider.notifier).state = '同步中…';
    try {
      late final SyncResult result;
      if (settings.sync.backend == 'http') {
        final transport = await _httpTransport(settings);
        if (transport == null) {
          logError('sync', '同步失败：未配置 HTTP 服务地址和 token');
          return const SyncResult(error: '请先配置 HTTP 服务地址和 token');
        }
        try {
          result = await transport.syncOnce();
        } finally {
          transport.close();
        }
      } else {
        final cfg = await _cfgWithPassword(settings.webdav);
        if (!cfg.isConfigured) {
          return const SyncResult(error: '请先配置 WebDAV');
        }
        result = await _ref.read(syncEngineProvider).sync(cfg);
      }
      if (result.ok) {
        _ref.read(dataVersionProvider.notifier).state++;
        _ref.read(syncStatusProvider.notifier).state =
            '同步完成：↑${result.pushed} ↓${result.pulled}'
            '${result.conflicts > 0 ? ' ⚠${result.conflicts} 冲突' : ''}';
        _ref.read(lastSyncProvider.notifier).state = result.lastSyncAt;
      } else {
        _ref.read(syncStatusProvider.notifier).state = '同步失败';
        logError('sync', '同步失败：${result.error ?? '未知错误'}');
      }
      return result;
    } finally {
      state = false;
    }
  }
}

final syncControllerProvider =
    StateNotifierProvider<SyncController, bool>((ref) => SyncController(ref));
