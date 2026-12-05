/// 本地通知调度：与桌面端 notify.rs 对齐（多档提前提醒 + 到期提醒）。
/// Android 使用精确闹钟；iOS/桌面使用系统允许的本地通知能力。
library;

import 'dart:async';
import 'dart:io' as io;

import 'package:flutter/foundation.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:timezone/timezone.dart' as tz;

import 'app_logger.dart';
import '../data/local_store.dart';
import '../domain/models.dart';

class NotificationService {
  final LocalStore store;
  final FlutterLocalNotificationsPlugin _plugin = FlutterLocalNotificationsPlugin();
  Timer? _timer;
  final Set<String> _scheduled = {};

  NotificationService(this.store);

  static const _channelId = 'task_reminders';
  static const _channelName = '任务提醒';
  static const _channelDesc = '任务到期与提前提醒';

  bool get _supported => !kIsWeb &&
      (io.Platform.isAndroid || io.Platform.isIOS || io.Platform.isMacOS);

  Future<void> init() async {
    if (!_supported) return;
    const android = AndroidInitializationSettings('@mipmap/ic_launcher');
    const darwin = DarwinInitializationSettings(
      requestAlertPermission: true,
      requestBadgePermission: true,
      requestSoundPermission: true,
    );
    await _plugin.initialize(
      settings: const InitializationSettings(android: android, iOS: darwin, macOS: darwin),
      onDidReceiveNotificationResponse: (details) {
        // 点击通知 payload 为 taskId，由上层路由处理
        final taskId = details.payload;
        if (taskId != null && taskId.isNotEmpty) {
          debugPrint('打开任务: $taskId');
        }
      },
    );
    await _requestPermissions();
  }

  /// 是否允许精确闹钟（Android 12+）。其他平台/旧系统视为允许。
  Future<bool> get canScheduleExact async {
    if (!io.Platform.isAndroid) return true;
    final android = _plugin.resolvePlatformSpecificImplementation<
        AndroidFlutterLocalNotificationsPlugin>();
    if (android == null) return true;
    final granted = await android.canScheduleExactNotifications();
    return granted ?? false;
  }

  Future<void> _requestPermissions() async {
    if (io.Platform.isAndroid) {
      // 关键：不要每次启动都直接拉起系统「闹钟与提醒」页面。
      // 只有尚未授权时才请求；已授权时静默跳过，避免打断用户（且部分 ROM 上该页面开关不可操作）。
      final exact = _plugin.resolvePlatformSpecificImplementation<
          AndroidFlutterLocalNotificationsPlugin>();
      if (exact != null && !(await (canScheduleExact))) {
        logWarn('notify', '精确闹钟权限未授予，后续使用非精确定时作为兜底');
      }
      await exact?.requestNotificationsPermission();
    } else if (io.Platform.isIOS) {
      await _plugin.resolvePlatformSpecificImplementation<
          IOSFlutterLocalNotificationsPlugin>()?.requestPermissions(
              alert: true, badge: true, sound: true);
    }
  }

  /// 由用户手动触发：打开系统「闹钟与提醒」页授予精确闹钟权限。
  /// 不在启动时调用，避免无差别跳转。
  Future<bool> requestExactAlarmsManually() async {
    if (!io.Platform.isAndroid) return true;
    if (await canScheduleExact) return true;
    final granted = await _plugin.resolvePlatformSpecificImplementation<
        AndroidFlutterLocalNotificationsPlugin>()?.requestExactAlarmsPermission();
    final ok = granted ?? false;
    logInfo('notify', '手动请求精确闹钟权限结果: $ok');
    return ok;
  }

  /// 启动调度循环：立即刷新一次，之后每分钟检查。
  void startLoop() {
    _timer?.cancel();
    refresh();
    _timer = Timer.periodic(const Duration(minutes: 1), (_) => refresh());
  }

  void stopLoop() => _timer?.cancel();

  Future<void> refresh() async {
    final settings = await store.settings();
    final tasks = await store.listTasks();
    final now = DateTime.now();

    for (final task in tasks) {
      if (task.deleted || task.isDone || !task.remindEnabled) continue;
      final due = task.dueDateTime;
      if (due == null) continue;

      final offsets = <int>{
        ...settings.reminder.offsets,
        if (task.remindBefore != null) task.remindBefore!,
      };
      // 到期提醒固定包含
      offsets.add(0);

      for (final offset in offsets) {
        final fireAt = due.subtract(Duration(minutes: offset));
        if (!fireAt.isAfter(now)) continue;
        if (fireAt.difference(now).inDays > 30) continue; // 过长周期不预排
        final key = _scheduleKey(task.id, offset);
        if (_scheduled.contains(key)) continue;
        await _schedule(task, offset, fireAt);
        _scheduled.add(key);
      }
    }
  }

  String _scheduleKey(String taskId, int offset) => '$taskId|$offset';

  int _notificationId(String taskId, int offset) {
    final base = taskId.isEmpty ? 0 : taskId.hashCode;
    return (base ^ ((offset + 1000) & 0x7fffffff)) & 0x7fffffff;
  }

  Future<void> _schedule(Task task, int offset, DateTime fireAt) async {
    final title = offset == 0 ? '任务到期' : '任务即将到期';
    final body = offset == 0
        ? '「${task.name}」已到期'
        : '「${task.name}」将在 $offset 分钟后到期';

    // 记录到通知中心（历史）
    await store.addNotification(AppNotification(
      id: '${task.id}-$offset-${fireAt.microsecondsSinceEpoch}',
      taskId: task.id,
      kind: offset == 0 ? 'due' : 'upcoming',
      title: title,
      body: body,
      createdAt: nowIso(),
      read: false,
    ));

    if (!_supported) return;
    final id = _notificationId(task.id, offset);
    final tzTime = tz.TZDateTime.from(fireAt, tz.local);
    final android = AndroidNotificationDetails(
      _channelId, _channelName,
      channelDescription: _channelDesc,
      importance: Importance.max,
      priority: Priority.high,
      category: AndroidNotificationCategory.alarm,
      fullScreenIntent: true,
    );
    const darwin = DarwinNotificationDetails(
      presentAlert: true, presentBadge: true, presentSound: true,
    );
    // 无精确闹钟权限时用 inexact 兜底：可能延迟几分钟，但提醒仍会触发，
    // 且不会因 exactAllowWhileIdle 被系统拒绝而完全丢失。
    final allowExact = await canScheduleExact;
    final mode = allowExact
        ? AndroidScheduleMode.exactAllowWhileIdle
        : AndroidScheduleMode.inexactAllowWhileIdle;
    try {
      await _plugin.zonedSchedule(
        id: id,
        title: title,
        body: body,
        scheduledDate: tzTime,
        notificationDetails:
            NotificationDetails(android: android, iOS: darwin, macOS: darwin),
        androidScheduleMode: mode,
        payload: task.id,
      );
    } catch (e) {
      debugPrint('安排通知失败: $e');
    }
  }

  Future<void> cancelForTask(String taskId) async {
    final offsets = <String>{'0', '10', '60', '1440'};
    for (final entry in _scheduled.where((e) => e.startsWith('$taskId|'))) {
      offsets.add(entry.split('|').last);
    }
    for (final offset in offsets) {
      final id = _notificationId(taskId, int.tryParse(offset) ?? 0);
      if (_supported) await _plugin.cancel(id: id);
      _scheduled.remove(_scheduleKey(taskId, int.tryParse(offset) ?? 0));
    }
  }
}
