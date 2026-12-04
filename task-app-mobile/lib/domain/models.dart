/// 跨端同步协议 v1.0 的 Dart 数据模型。
/// 字段顺序/命名严格对齐 `../task-app/src-tauri/src/models.rs`。
library;

import 'dart:convert';

import 'package:uuid/uuid.dart';

/// RFC3339 UTC 时间戳，输出与 chrono::Utc::now().to_rfc3339() 兼容。
String nowIso() => DateTime.now().toUtc().toIso8601String();

DateTime? parseDate(String? s) {
  if (s == null || s.isEmpty) return null;
  return DateTime.tryParse(s)?.toLocal();
}

String enumValue(Object? v, List<String> allowed, String fallback) {
  final s = v?.toString() ?? '';
  return allowed.contains(s) ? s : fallback;
}

Map<String, dynamic> asMap(Object? value) =>
    value is Map ? Map<String, dynamic>.from(value) : <String, dynamic>{};

List<Map<String, dynamic>> asMapList(Object? value) {
  if (value is! List) return const [];
  return value.whereType<Map>().map((e) => Map<String, dynamic>.from(e)).toList();
}

int asInt(Object? v, [int fallback = 0]) {
  if (v is int) return v;
  if (v is num) return v.toInt();
  if (v is String) return int.tryParse(v) ?? fallback;
  return fallback;
}

bool asBool(Object? v, [bool fallback = false]) {
  if (v is bool) return v;
  if (v is String) return v == 'true' || v == '1';
  if (v is num) return v != 0;
  return fallback;
}

String? asString(Object? v) => v?.toString();

class Attachment {
  final String kind;
  final String path;
  final String name;
  final String? remote;

  const Attachment({
    this.kind = 'file',
    this.path = '',
    this.name = '',
    this.remote,
  });

  factory Attachment.fromJson(Map<String, dynamic> j) => Attachment(
        kind: j['kind']?.toString() ?? 'file',
        path: j['path']?.toString() ?? '',
        name: j['name']?.toString() ?? '',
        remote: asString(j['remote']),
      );

  Map<String, dynamic> toJson() => {
        'kind': kind,
        'path': path,
        'name': name,
        'remote': remote,
      };
}

class Subtask {
  final String id;
  final String name;
  final bool done;
  final int sortOrder;
  final String? taskId;

  const Subtask({
    this.id = '',
    this.name = '',
    this.done = false,
    this.sortOrder = 0,
    this.taskId,
  });

  factory Subtask.fromJson(Map<String, dynamic> j) => Subtask(
        id: j['id']?.toString() ?? '',
        name: j['name']?.toString() ?? '',
        done: asBool(j['done']),
        sortOrder: asInt(j['sort_order']),
        taskId: asString(j['task_id']),
      );

  Map<String, dynamic> toJson() => {
        'id': id,
        'name': name,
        'done': done,
        'sort_order': sortOrder,
        'task_id': taskId,
      };

  Subtask copyWith({String? id, String? name, bool? done, int? sortOrder, String? taskId}) =>
      Subtask(
        id: id ?? this.id,
        name: name ?? this.name,
        done: done ?? this.done,
        sortOrder: sortOrder ?? this.sortOrder,
        taskId: taskId ?? this.taskId,
      );
}

class Task {
  final String id;
  final String name;
  final String? description;
  final List<Attachment> attachments;
  final String? directoryId;
  final String? categoryId;
  final String priority;
  final String? dueDate;
  final String? dueTime;
  final int? remindBefore;
  final bool remindEnabled;
  /// 重复规则：null = 不重复；daily | weekly | monthly | yearly（完成时生成下一周期实例）
  final String? recurrence;
  final List<Subtask> subtasks;
  final String status;
  final List<String> tags;
  final int sortOrder;
  final String? completedAt;
  final String createdAt;
  final String updatedAt;
  final bool deleted;

  const Task({
    this.id = '',
    this.name = '',
    this.description,
    this.attachments = const [],
    this.directoryId,
    this.categoryId,
    this.priority = 'medium',
    this.dueDate,
    this.dueTime,
    this.remindBefore,
    this.remindEnabled = false,
    this.recurrence,
    this.subtasks = const [],
    this.status = 'todo',
    this.tags = const [],
    this.sortOrder = 0,
    this.completedAt,
    this.createdAt = '',
    this.updatedAt = '',
    this.deleted = false,
  });

  factory Task.fromJson(Map<String, dynamic> j) => Task(
        id: j['id']?.toString() ?? '',
        name: j['name']?.toString() ?? '',
        description: asString(j['description']),
        attachments: asMapList(j['attachments']).map(Attachment.fromJson).toList(),
        directoryId: asString(j['directory_id']),
        categoryId: asString(j['category_id']),
        priority: enumValue(j['priority'], const ['low', 'medium', 'high'], 'medium'),
        dueDate: asString(j['due_date']),
        dueTime: asString(j['due_time']),
        remindBefore: j['remind_before'] == null ? null : asInt(j['remind_before']),
        remindEnabled: asBool(j['remind_enabled']),
        recurrence: asString(j['recurrence']),
        subtasks: asMapList(j['subtasks']).map(Subtask.fromJson).toList(),
        status: enumValue(j['status'], const ['todo', 'doing', 'done', 'expired'], 'todo'),
        tags: (j['tags'] as List?)?.map((e) => e.toString()).toList() ?? const [],
        sortOrder: asInt(j['sort_order']),
        completedAt: asString(j['completed_at']),
        createdAt: j['created_at']?.toString() ?? '',
        updatedAt: j['updated_at']?.toString() ?? '',
        deleted: asBool(j['deleted']),
      );

  factory Task.fromEncoded(String source) => Task.fromJson(asMap(jsonDecode(source)));

  Map<String, dynamic> toJson() => {
        'id': id,
        'name': name,
        'description': description,
        'attachments': attachments.map((e) => e.toJson()).toList(),
        'directory_id': directoryId,
        'category_id': categoryId,
        'priority': priority,
        'due_date': dueDate,
        'due_time': dueTime,
        'remind_before': remindBefore,
        'remind_enabled': remindEnabled,
        'recurrence': recurrence,
        'subtasks': subtasks.map((e) => e.toJson()).toList(),
        'status': status,
        'tags': tags,
        'sort_order': sortOrder,
        'completed_at': completedAt,
        'created_at': createdAt,
        'updated_at': updatedAt,
        'deleted': deleted,
      };

  String encode() => jsonEncode(toJson());

  bool get isDone => status == 'done';

  DateTime? get dueDateTime {
    if (dueDate == null || dueDate!.isEmpty) return null;
    final d = DateTime.tryParse(dueDate!);
    if (d == null) return null;
    final t = dueTime;
    if (t == null || t.isEmpty) return DateTime(d.year, d.month, d.day, 23, 59);
    final parts = t.split(':');
    if (parts.length < 2) return DateTime(d.year, d.month, d.day, 23, 59);
    return DateTime(
      d.year,
      d.month,
      d.day,
      int.tryParse(parts[0]) ?? 23,
      int.tryParse(parts[1]) ?? 59,
    );
  }

  Task copyWith({
    String? id,
    String? name,
    Object? description = _sentinel,
    List<Attachment>? attachments,
    Object? directoryId = _sentinel,
    Object? categoryId = _sentinel,
    String? priority,
    Object? dueDate = _sentinel,
    Object? dueTime = _sentinel,
    Object? remindBefore = _sentinel,
    bool? remindEnabled,
    Object? recurrence = _sentinel,
    List<Subtask>? subtasks,
    String? status,
    List<String>? tags,
    int? sortOrder,
    Object? completedAt = _sentinel,
    String? createdAt,
    String? updatedAt,
    bool? deleted,
  }) {
    String? nullable(Object? v) => identical(v, _sentinel) ? null : v?.toString();
    return Task(
      id: id ?? this.id,
      name: name ?? this.name,
      description: identical(description, _sentinel)
          ? this.description
          : nullable(description),
      attachments: attachments ?? this.attachments,
      directoryId: identical(directoryId, _sentinel) ? this.directoryId : nullable(directoryId),
      categoryId: identical(categoryId, _sentinel) ? this.categoryId : nullable(categoryId),
      priority: priority ?? this.priority,
      dueDate: identical(dueDate, _sentinel) ? this.dueDate : nullable(dueDate),
      dueTime: identical(dueTime, _sentinel) ? this.dueTime : nullable(dueTime),
      remindBefore: identical(remindBefore, _sentinel)
          ? this.remindBefore
          : (remindBefore == null ? null : asInt(remindBefore)),
      remindEnabled: remindEnabled ?? this.remindEnabled,
      recurrence: identical(recurrence, _sentinel) ? this.recurrence : nullable(recurrence),
      subtasks: subtasks ?? this.subtasks,
      status: status ?? this.status,
      tags: tags ?? this.tags,
      sortOrder: sortOrder ?? this.sortOrder,
      completedAt: identical(completedAt, _sentinel) ? this.completedAt : nullable(completedAt),
      createdAt: createdAt ?? this.createdAt,
      updatedAt: updatedAt ?? this.updatedAt,
      deleted: deleted ?? this.deleted,
    );
  }
}

const Object _sentinel = Object();

class Directory {
  final String id;
  final String name;
  final String? parentId;
  final String? color;
  final int sortOrder;
  final String createdAt;
  final String updatedAt;
  final bool deleted;

  const Directory({
    this.id = '',
    this.name = '',
    this.parentId,
    this.color,
    this.sortOrder = 0,
    this.createdAt = '',
    this.updatedAt = '',
    this.deleted = false,
  });

  factory Directory.fromJson(Map<String, dynamic> j) => Directory(
        id: j['id']?.toString() ?? '',
        name: j['name']?.toString() ?? '',
        parentId: asString(j['parent_id']),
        color: asString(j['color']),
        sortOrder: asInt(j['sort_order']),
        createdAt: j['created_at']?.toString() ?? '',
        updatedAt: j['updated_at']?.toString() ?? '',
        deleted: asBool(j['deleted']),
      );

  factory Directory.fromEncoded(String s) => Directory.fromJson(asMap(jsonDecode(s)));

  Map<String, dynamic> toJson() => {
        'id': id,
        'name': name,
        'parent_id': parentId,
        'color': color,
        'sort_order': sortOrder,
        'created_at': createdAt,
        'updated_at': updatedAt,
        'deleted': deleted,
      };

  String encode() => jsonEncode(toJson());

  Directory copyWith({String? id, String? name, String? parentId, String? color, int? sortOrder,
      String? createdAt, String? updatedAt, bool? deleted}) => Directory(
        id: id ?? this.id,
        name: name ?? this.name,
        parentId: parentId ?? this.parentId,
        color: color ?? this.color,
        sortOrder: sortOrder ?? this.sortOrder,
        createdAt: createdAt ?? this.createdAt,
        updatedAt: updatedAt ?? this.updatedAt,
        deleted: deleted ?? this.deleted,
      );
}

class Category {
  final String id;
  final String name;
  final String? color;
  final String? icon;
  final int sortOrder;
  final String createdAt;
  final String updatedAt;
  final bool deleted;

  const Category({
    this.id = '',
    this.name = '',
    this.color,
    this.icon,
    this.sortOrder = 0,
    this.createdAt = '',
    this.updatedAt = '',
    this.deleted = false,
  });

  factory Category.fromJson(Map<String, dynamic> j) => Category(
        id: j['id']?.toString() ?? '',
        name: j['name']?.toString() ?? '',
        color: asString(j['color']),
        icon: asString(j['icon']),
        sortOrder: asInt(j['sort_order']),
        createdAt: j['created_at']?.toString() ?? '',
        updatedAt: j['updated_at']?.toString() ?? '',
        deleted: asBool(j['deleted']),
      );

  factory Category.fromEncoded(String s) => Category.fromJson(asMap(jsonDecode(s)));

  Map<String, dynamic> toJson() => {
        'id': id,
        'name': name,
        'color': color,
        'icon': icon,
        'sort_order': sortOrder,
        'created_at': createdAt,
        'updated_at': updatedAt,
        'deleted': deleted,
      };

  String encode() => jsonEncode(toJson());
}

class TaskTemplate {
  final String id;
  final String name;
  final String? description;
  final String? directoryId;
  final String? categoryId;
  final String priority;
  final bool remindEnabled;
  final int? remindBefore;
  final List<Subtask> subtasks;
  final List<String> tags;
  final int sortOrder;
  final String createdAt;
  final String updatedAt;
  final bool deleted;

  const TaskTemplate({
    this.id = '',
    this.name = '',
    this.description,
    this.directoryId,
    this.categoryId,
    this.priority = 'medium',
    this.remindEnabled = false,
    this.remindBefore,
    this.subtasks = const [],
    this.tags = const [],
    this.sortOrder = 0,
    this.createdAt = '',
    this.updatedAt = '',
    this.deleted = false,
  });

  factory TaskTemplate.fromJson(Map<String, dynamic> j) => TaskTemplate(
        id: j['id']?.toString() ?? '',
        name: j['name']?.toString() ?? '',
        description: asString(j['description']),
        directoryId: asString(j['directory_id']),
        categoryId: asString(j['category_id']),
        priority: enumValue(j['priority'], const ['low', 'medium', 'high'], 'medium'),
        remindEnabled: asBool(j['remind_enabled']),
        remindBefore: j['remind_before'] == null ? null : asInt(j['remind_before']),
        subtasks: asMapList(j['subtasks']).map(Subtask.fromJson).toList(),
        tags: (j['tags'] as List?)?.map((e) => e.toString()).toList() ?? const [],
        sortOrder: asInt(j['sort_order']),
        createdAt: j['created_at']?.toString() ?? '',
        updatedAt: j['updated_at']?.toString() ?? '',
        deleted: asBool(j['deleted']),
      );

  factory TaskTemplate.fromEncoded(String s) => TaskTemplate.fromJson(asMap(jsonDecode(s)));

  Map<String, dynamic> toJson() => {
        'id': id,
        'name': name,
        'description': description,
        'directory_id': directoryId,
        'category_id': categoryId,
        'priority': priority,
        'remind_enabled': remindEnabled,
        'remind_before': remindBefore,
        'subtasks': subtasks.map((e) => e.toJson()).toList(),
        'tags': tags,
        'sort_order': sortOrder,
        'created_at': createdAt,
        'updated_at': updatedAt,
        'deleted': deleted,
      };

  String encode() => jsonEncode(toJson());
}

class WebdavConfig {
  final String url;
  final String username;
  final String password;
  final String dir;
  final bool insecure;

  const WebdavConfig({
    this.url = '',
    this.username = '',
    this.password = '',
    this.dir = '',
    this.insecure = false,
  });

  factory WebdavConfig.fromJson(Map<String, dynamic> j) => WebdavConfig(
        url: j['url']?.toString() ?? '',
        username: j['username']?.toString() ?? '',
        password: j['password']?.toString() ?? '',
        dir: j['dir']?.toString() ?? '',
        insecure: asBool(j['insecure']),
      );

  Map<String, dynamic> toJson({bool includePassword = true}) => {
        'url': url,
        'username': username,
        'password': includePassword ? password : '',
        'dir': dir,
        'insecure': insecure,
      };

  WebdavConfig copyWith({String? url, String? username, String? password, String? dir, bool? insecure}) =>
      WebdavConfig(
        url: url ?? this.url,
        username: username ?? this.username,
        password: password ?? this.password,
        dir: dir ?? this.dir,
        insecure: insecure ?? this.insecure,
      );

  bool get isConfigured => url.trim().isNotEmpty;
}

class SyncSettings {
  final String mode;
  final int pollIntervalSec;
  final String conflict;
  /// 同步后端：webdav(legacy) | http(单权威源)
  final String backend;

  const SyncSettings({
    this.mode = 'auto',
    this.pollIntervalSec = 20,
    this.conflict = 'lastWrite',
    this.backend = 'webdav',
  });

  factory SyncSettings.fromJson(Map<String, dynamic> j) => SyncSettings(
        mode: enumValue(j['mode'], const ['auto', 'manual'], 'auto'),
        pollIntervalSec: asInt(j['poll_interval_sec'], 20),
        conflict: enumValue(j['conflict'], const ['lastWrite', 'ask'], 'lastWrite'),
        backend: enumValue(j['backend'], const ['webdav', 'http'], 'webdav'),
      );

  Map<String, dynamic> toJson() => {
        'mode': mode,
        'poll_interval_sec': pollIntervalSec,
        'conflict': conflict,
        'backend': backend,
      };

  SyncSettings copyWith({String? mode, int? pollIntervalSec, String? conflict, String? backend}) =>
      SyncSettings(
        mode: mode ?? this.mode,
        pollIntervalSec: pollIntervalSec ?? this.pollIntervalSec,
        conflict: conflict ?? this.conflict,
        backend: backend ?? this.backend,
      );
}

/// 服务端数据库备份信息（GET /v1/backups 返回）。
class BackupInfo {
  final String name;
  final int size;
  final String createdAt;

  const BackupInfo({this.name = '', this.size = 0, this.createdAt = ''});

  factory BackupInfo.fromJson(Map<String, dynamic> j) => BackupInfo(
        name: asString(j['name']) ?? '',
        size: asInt(j['size']),
        createdAt: asString(j['created_at']) ?? '',
      );

  Map<String, dynamic> toJson() => {
        'name': name,
        'size': size,
        'created_at': createdAt,
      };
}

/// HTTP 单权威源连接设置；token 不落库，存安全存储。
class HttpSettings {
  final String baseUrl;
  final bool insecure;

  const HttpSettings({this.baseUrl = '', this.insecure = false});

  factory HttpSettings.fromJson(Map<String, dynamic> j) => HttpSettings(
        baseUrl: j['base_url']?.toString() ?? '',
        insecure: asBool(j['insecure']),
      );

  Map<String, dynamic> toJson() => {
        'base_url': baseUrl,
        'insecure': insecure,
      };

  HttpSettings copyWith({String? baseUrl, bool? insecure}) => HttpSettings(
        baseUrl: baseUrl ?? this.baseUrl,
        insecure: insecure ?? this.insecure,
      );

  bool get isConfigured => baseUrl.trim().isNotEmpty;
}

class ReminderSettings {
  final List<int> offsets;
  final bool defaultEnabled;
  final bool dndEnabled;
  final String dndStart;
  final String dndEnd;

  const ReminderSettings({
    this.offsets = const [10],
    this.defaultEnabled = false,
    this.dndEnabled = false,
    this.dndStart = '22:00',
    this.dndEnd = '08:00',
  });

  factory ReminderSettings.fromJson(Map<String, dynamic> j) => ReminderSettings(
        offsets: (j['offsets'] as List?)?.map((e) => asInt(e, 10)).toList() ?? const [10],
        defaultEnabled: asBool(j['default_enabled']),
        dndEnabled: asBool(j['dnd_enabled']),
        dndStart: j['dnd_start']?.toString() ?? '22:00',
        dndEnd: j['dnd_end']?.toString() ?? '08:00',
      );

  Map<String, dynamic> toJson() => {
        'offsets': offsets,
        'default_enabled': defaultEnabled,
        'dnd_enabled': dndEnabled,
        'dnd_start': dndStart,
        'dnd_end': dndEnd,
      };
}

class AppSettings {
  final WebdavConfig webdav;
  final SyncSettings sync;
  final HttpSettings http;
  final ReminderSettings reminder;
  final String shortcut;
  final String theme;
  final Map<String, dynamic> viewPrefs;

  const AppSettings({
    this.webdav = const WebdavConfig(),
    this.sync = const SyncSettings(),
    this.http = const HttpSettings(),
    this.reminder = const ReminderSettings(),
    this.shortcut = 'CmdOrCtrl+Shift+N',
    this.theme = 'system',
    this.viewPrefs = const {},
  });

  factory AppSettings.fromJson(Map<String, dynamic> j) => AppSettings(
        webdav: WebdavConfig.fromJson(asMap(j['webdav'])),
        sync: SyncSettings.fromJson(asMap(j['sync'])),
        http: HttpSettings.fromJson(asMap(j['http'])),
        reminder: ReminderSettings.fromJson(asMap(j['reminder'])),
        shortcut: j['shortcut']?.toString() ?? 'CmdOrCtrl+Shift+N',
        theme: j['theme']?.toString() ?? 'system',
        viewPrefs: asMap(j['view_prefs']),
      );

  factory AppSettings.fromEncoded(String s) => AppSettings.fromJson(asMap(jsonDecode(s)));

  Map<String, dynamic> toJson({bool includePassword = true}) => {
        'webdav': webdav.toJson(includePassword: includePassword),
        'sync': sync.toJson(),
        'http': http.toJson(),
        'reminder': reminder.toJson(),
        'shortcut': shortcut,
        'theme': theme,
        'view_prefs': viewPrefs,
      };

  String encode({bool includePassword = true}) => jsonEncode(toJson(includePassword: includePassword));

  AppSettings copyWith({
    WebdavConfig? webdav,
    SyncSettings? sync,
    HttpSettings? http,
    ReminderSettings? reminder,
    String? shortcut,
    String? theme,
    Map<String, dynamic>? viewPrefs,
  }) =>
      AppSettings(
        webdav: webdav ?? this.webdav,
        sync: sync ?? this.sync,
        http: http ?? this.http,
        reminder: reminder ?? this.reminder,
        shortcut: shortcut ?? this.shortcut,
        theme: theme ?? this.theme,
        viewPrefs: viewPrefs ?? this.viewPrefs,
      );
}

class ChangeLog {
  final String id;
  final int seq;
  final String entityType;
  final String entityId;
  final String op;
  final Map<String, dynamic> payload;
  final String timestamp;

  const ChangeLog({
    required this.id,
    required this.seq,
    required this.entityType,
    required this.entityId,
    required this.op,
    required this.payload,
    required this.timestamp,
  });

  factory ChangeLog.fromJson(Map<String, dynamic> j) => ChangeLog(
        id: j['id']?.toString() ?? '',
        seq: asInt(j['seq']),
        entityType: enumValue(j['entity_type'], const ['task', 'directory', 'category', 'setting', 'template'], 'task'),
        entityId: j['entity_id']?.toString() ?? '',
        op: enumValue(j['op'], const ['add', 'update', 'delete'], 'update'),
        payload: asMap(j['payload']),
        timestamp: j['timestamp']?.toString() ?? '',
      );

  Map<String, dynamic> toJson() => {
        'id': id,
        'seq': seq,
        'entity_type': entityType,
        'entity_id': entityId,
        'op': op,
        'payload': payload,
        'timestamp': timestamp,
      };

  String encode() => jsonEncode(toJson());
}

class ConflictRecord {
  final String id;
  final String entityType;
  final String entityId;
  final Map<String, dynamic> local;
  final Map<String, dynamic> remote;
  final String detectedAt;

  const ConflictRecord({
    required this.id,
    required this.entityType,
    required this.entityId,
    required this.local,
    required this.remote,
    required this.detectedAt,
  });

  factory ConflictRecord.fromJson(Map<String, dynamic> j) => ConflictRecord(
        id: j['id']?.toString() ?? '',
        entityType: j['entity_type']?.toString() ?? 'task',
        entityId: j['entity_id']?.toString() ?? '',
        local: asMap(j['local']),
        remote: asMap(j['remote']),
        detectedAt: j['detected_at']?.toString() ?? '',
      );

  Map<String, dynamic> toJson() => {
        'id': id,
        'entity_type': entityType,
        'entity_id': entityId,
        'local': local,
        'remote': remote,
        'detected_at': detectedAt,
      };
}

class AppNotification {
  final String id;
  final String taskId;
  final String kind;
  final String title;
  final String body;
  final String createdAt;
  final bool read;

  const AppNotification({
    required this.id,
    required this.taskId,
    required this.kind,
    required this.title,
    required this.body,
    required this.createdAt,
    required this.read,
  });

  factory AppNotification.fromJson(Map<String, dynamic> j) => AppNotification(
        id: j['id']?.toString() ?? '',
        taskId: j['task_id']?.toString() ?? '',
        kind: j['kind']?.toString() ?? 'due',
        title: j['title']?.toString() ?? '',
        body: j['body']?.toString() ?? '',
        createdAt: j['created_at']?.toString() ?? '',
        read: asBool(j['read']),
      );

  Map<String, dynamic> toJson() => {
        'id': id,
        'task_id': taskId,
        'kind': kind,
        'title': title,
        'body': body,
        'created_at': createdAt,
        'read': read,
      };
}

class SyncResult {
  final int pulled;
  final int pushed;
  final int conflicts;
  final String lastSyncAt;
  final String? error;

  const SyncResult({
    this.pulled = 0,
    this.pushed = 0,
    this.conflicts = 0,
    this.lastSyncAt = '',
    this.error,
  });

  bool get ok => error == null;
}

// ============ 重复规则 ============
// 与桌面端 task-app/src-tauri/src/models.rs 的同名逻辑保持一致。

/// 重复任务完成时，计算下一周期的到期日（YYYY-MM-DD）。
/// 从当前到期日起逐周期推进，直到晚于 [now]（补签时跳过错过的周期）。
/// monthly/yearly 固定原始"日"推进：1月31 → 2月28/29 → 3月31（各月按月末截断）。
/// 返回 null 表示日期非法或规则未知。
String? nextDueDate(String dueDate, String recurrence, DateTime now) {
  final DateTime? parsed = DateTime.tryParse(dueDate);
  if (parsed == null) return null;
  DateTime cur = parsed;
  final today = DateTime(now.year, now.month, now.day);
  final origDay = cur.day;
  final origMonth = cur.month;
  String fmt(DateTime d) =>
      '${d.year.toString().padLeft(4, '0')}-${d.month.toString().padLeft(2, '0')}-${d.day.toString().padLeft(2, '0')}';

  DateTime? step(DateTime c) {
    switch (recurrence) {
      case 'daily':
        return c.add(const Duration(days: 1));
      case 'weekly':
        return c.add(const Duration(days: 7));
      case 'monthly':
        final ny = c.month == 12 ? c.year + 1 : c.year;
        final nm = c.month == 12 ? 1 : c.month + 1;
        return DateTime(ny, nm, origDay.clamp(1, _daysInMonth(ny, nm)));
      case 'yearly':
        final ny = c.year + 1;
        return DateTime(ny, origMonth, origDay.clamp(1, _daysInMonth(ny, origMonth)));
      default:
        return null; // 未知规则不滚动（前向兼容）
    }
  }

  // 最多推进 1000 个周期，防止异常数据死循环
  for (var i = 0; i < 1000; i++) {
    final n = step(cur);
    if (n == null) return null;
    cur = n;
    if (cur.isAfter(today)) return fmt(cur);
  }
  return null;
}

/// 某年某月的天数
int _daysInMonth(int y, int m) {
  final firstNext = m == 12 ? DateTime(y + 1, 1, 1) : DateTime(y, m + 1, 1);
  return firstNext.subtract(const Duration(days: 1)).day;
}

/// 由已完成的重复任务生成下一实例：保留内容、重置状态/子任务/完成时间。
/// 无重复规则或无到期日时返回 null。
/// 复制任务：保留全部内容（含到期日与重复规则），只重置身份与完成状态。
/// 子任务 id 全部换新，避免两条任务的子任务 id 冲突。原任务不被修改。
Task duplicateTask(Task task) {
  const uuid = Uuid();
  return task.copyWith(
    id: uuid.v4(),
    subtasks: task.subtasks
        .map((s) => Subtask(
              id: uuid.v4(),
              name: s.name,
              done: false,
              sortOrder: s.sortOrder,
              taskId: s.taskId,
            ))
        .toList(),
    status: 'todo',
    completedAt: null,
    createdAt: '',
    updatedAt: '',
    deleted: false,
  );
}

Task? nextOccurrenceTask(Task prev, DateTime now) {
  final recurrence = prev.recurrence;
  final due = prev.dueDate;
  if (recurrence == null || recurrence.isEmpty) return null;
  if (due == null || due.isEmpty) return null;
  final nextDue = nextDueDate(due, recurrence, now);
  if (nextDue == null) return null;
  const uuid = Uuid();
  return Task(
    id: uuid.v4(),
    name: prev.name,
    description: prev.description,
    attachments: prev.attachments,
    directoryId: prev.directoryId,
    categoryId: prev.categoryId,
    priority: prev.priority,
    dueDate: nextDue,
    dueTime: prev.dueTime,
    remindBefore: prev.remindBefore,
    remindEnabled: prev.remindEnabled,
    recurrence: prev.recurrence,
    subtasks: prev.subtasks
        .map((s) => Subtask(
              id: uuid.v4(),
              name: s.name,
              done: false,
              sortOrder: s.sortOrder,
              taskId: s.taskId,
            ))
        .toList(),
    status: 'todo',
    tags: prev.tags,
    sortOrder: prev.sortOrder,
  );
}
