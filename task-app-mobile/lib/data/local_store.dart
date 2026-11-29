/// SQLite 本地仓：表结构与 `../task-app/src-tauri/src/db.rs` 一一对应。
/// 实体以 JSON 存 `data` 列，索引字段冗余；变更日志驱动 WebDAV 增量同步。
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io' as io;

import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';
import 'package:uuid/uuid.dart';

import '../domain/models.dart';

class LocalStore {
  final Database db;
  final String deviceId;

  LocalStore._(this.db, this.deviceId);

  static Future<LocalStore> open({String? path}) async {
    DatabaseFactory factory = databaseFactory;
    if (io.Platform.isWindows || io.Platform.isLinux || io.Platform.isMacOS) {
      sqfliteFfiInit();
      factory = databaseFactoryFfi;
    }
    final dbPath = path ?? await _defaultPath(factory);
    await io.Directory(p.dirname(dbPath)).create(recursive: true);
    final db = await factory.openDatabase(
      dbPath,
      options: OpenDatabaseOptions(
        version: 2,
        onConfigure: (d) async {
          // Android 的 sqflite 不允许用 execute() 执行 PRAGMA（只接受 query/rawQuery）。
          // WAL 在 Android 上由 SQLiteOpenHelper 默认使用，无需手动设置；
          // 桌面 FFI 路径则显式开启以提升并发读写表现。
          if (factory == databaseFactoryFfi) {
            await d.execute('PRAGMA journal_mode=WAL');
          }
        },
        onUpgrade: (d, old, neo) async {
          // v2：HTTP 单权威源需要记录每个实体的服务端 rev（base_rev）。
          if (old < 2) {
            await d.execute('''CREATE TABLE IF NOT EXISTS entity_revs (
              entity_type TEXT NOT NULL, entity_id TEXT NOT NULL, rev INTEGER NOT NULL DEFAULT 0,
              PRIMARY KEY (entity_type, entity_id))''');
          }
        },
        onCreate: (d, _) async {
          // sqflite 的 execute() 不保证能可靠执行多语句批处理；
          // Android 上实测只建了第一张表就中断，必须逐句执行。
          for (final stmt in _schema.split(';')) {
            final sql = stmt.trim();
            if (sql.isNotEmpty) await d.execute(sql);
          }
        },
      ),
    );
    final store = LocalStore._(db, '');
    final id = await store._kv('device_id');
    if (id == null || id.isEmpty) {
      final generated = const Uuid().v4();
      await store._setKv('device_id', generated);
      return LocalStore._(db, generated);
    }
    return LocalStore._(db, id);
  }

  static Future<String> _defaultPath(DatabaseFactory factory) async {
    final dir = await getApplicationDocumentsDirectory();
    return p.join(dir.path, 'task-app.db');
  }

  static const _schema = '''
    CREATE TABLE IF NOT EXISTS directories (
      id TEXT PRIMARY KEY, parent_id TEXT, updated_at TEXT NOT NULL,
      deleted INTEGER NOT NULL DEFAULT 0, sort_order INTEGER NOT NULL DEFAULT 0, data TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS idx_dir_parent ON directories(parent_id);
    CREATE TABLE IF NOT EXISTS categories (
      id TEXT PRIMARY KEY, updated_at TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0,
      sort_order INTEGER NOT NULL DEFAULT 0, data TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS templates (
      id TEXT PRIMARY KEY, updated_at TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0,
      sort_order INTEGER NOT NULL DEFAULT 0, data TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS tasks (
      id TEXT PRIMARY KEY, directory_id TEXT, category_id TEXT, status TEXT, due_date TEXT,
      updated_at TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0,
      sort_order INTEGER NOT NULL DEFAULT 0, data TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS idx_task_dir ON tasks(directory_id);
    CREATE INDEX IF NOT EXISTS idx_task_due ON tasks(due_date);
    CREATE INDEX IF NOT EXISTS idx_task_status ON tasks(status);
    CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS entity_revs (
      entity_type TEXT NOT NULL, entity_id TEXT NOT NULL, rev INTEGER NOT NULL DEFAULT 0,
      PRIMARY KEY (entity_type, entity_id));
    CREATE TABLE IF NOT EXISTS change_logs (
      seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL, entity_type TEXT NOT NULL,
      entity_id TEXT NOT NULL, op TEXT NOT NULL, payload TEXT NOT NULL, timestamp TEXT NOT NULL,
      origin TEXT NOT NULL DEFAULT 'local');
    CREATE INDEX IF NOT EXISTS idx_changelog_ts ON change_logs(timestamp);
    CREATE UNIQUE INDEX IF NOT EXISTS idx_changelog_id ON change_logs(id);
    CREATE TABLE IF NOT EXISTS conflicts (
      id TEXT PRIMARY KEY, entity_type TEXT NOT NULL, entity_id TEXT NOT NULL,
      local TEXT NOT NULL, remote TEXT NOT NULL, detected_at TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS idx_conflict_entity ON conflicts(entity_type, entity_id);
    CREATE TABLE IF NOT EXISTS notifications (
      id TEXT PRIMARY KEY, task_id TEXT NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL,
      body TEXT NOT NULL, created_at TEXT NOT NULL, read INTEGER NOT NULL DEFAULT 0);
    CREATE INDEX IF NOT EXISTS idx_notify_read ON notifications(read, created_at);
  ''';

  Future<void> close() => db.close();

  // ==================== KV ====================

  Future<String?> _kv(String key) async {
    final rows = await db.query('kv', columns: ['value'], where: 'key = ?', whereArgs: [key]);
    return rows.isEmpty ? null : rows.first['value'] as String;
  }

  Future<String?> kv(String key) => _kv(key);

  Future<void> _setKv(String key, String value) =>
      db.insert('kv', {'key': key, 'value': value}, conflictAlgorithm: ConflictAlgorithm.replace);

  Future<void> setKv(String key, String value) => _setKv(key, value);

  // ==================== 通用读取 ====================

  Future<List<T>> _list<T>(
    String table,
    T Function(Map<String, dynamic>) fromJson, {
    bool includeDeleted = false,
    String orderBy = 'sort_order ASC, updated_at DESC',
  }) async {
    final rows = await db.query(
      table,
      columns: ['data'],
      where: includeDeleted ? null : 'deleted = 0',
      orderBy: orderBy,
    );
    return rows.map((r) => fromJson(asMap(jsonDecode(r['data'] as String)))).toList();
  }

  Future<List<Task>> listTasks() => _list('tasks', Task.fromJson);

  Future<List<Task>> listDeletedTasks() =>
      _list('tasks', Task.fromJson, includeDeleted: true, orderBy: 'updated_at DESC')
          .then((all) => all.where((t) => t.deleted).toList());

  Future<List<Directory>> listDirectories() => _list('directories', Directory.fromJson);

  Future<List<Category>> listCategories() => _list('categories', Category.fromJson);

  Future<List<TaskTemplate>> listTemplates() => _list('templates', TaskTemplate.fromJson);

  Future<Task?> getTask(String id) async {
    final rows = await db.query('tasks', columns: ['data'], where: 'id = ?', whereArgs: [id]);
    if (rows.isEmpty) return null;
    return Task.fromEncoded(rows.first['data'] as String);
  }

  Future<int> countActive() async {
    final r = await db.rawQuery('SELECT COUNT(*) AS n FROM tasks WHERE deleted = 0');
    return (r.first['n'] as num?)?.toInt() ?? 0;
  }

  // ==================== 写入（本地 + 变更日志） ====================

  Future<Task> saveTask(Task task) async {
    final now = nowIso();
    final saved = task.copyWith(
      id: task.id.isEmpty ? const Uuid().v4() : task.id,
      createdAt: task.createdAt.isEmpty ? now : task.createdAt,
      completedAt: task.status == 'done'
          ? (task.completedAt ?? now)
          : null,
      updatedAt: now,
    );
    await _writeEntity('tasks', saved.toJson(), {
      'directory_id': saved.directoryId,
      'category_id': saved.categoryId,
      'status': saved.status,
      'due_date': saved.dueDate,
      'sort_order': saved.sortOrder,
    });
    await _log('task', saved.id, 'update', saved.toJson());
    return saved;
  }

  Future<void> deleteTask(String id) async {
    final task = await getTask(id);
    if (task == null) return;
    final soft = task.copyWith(deleted: true, updatedAt: nowIso());
    await _writeEntity('tasks', soft.toJson(), {
      'directory_id': soft.directoryId,
      'category_id': soft.categoryId,
      'status': soft.status,
      'due_date': soft.dueDate,
      'sort_order': soft.sortOrder,
    });
    await _log('task', id, 'delete', soft.toJson());
  }

  Future<Task?> restoreTask(String id) async {
    final task = await getTask(id);
    if (task == null) return null;
    final restored = task.copyWith(deleted: false, updatedAt: nowIso());
    await _writeEntity('tasks', restored.toJson(), {
      'directory_id': restored.directoryId,
      'category_id': restored.categoryId,
      'status': restored.status,
      'due_date': restored.dueDate,
      'sort_order': restored.sortOrder,
    });
    await _log('task', id, 'update', restored.toJson());
    return restored;
  }

  Future<void> purgeTask(String id) async {
    await db.delete('tasks', where: 'id = ? AND deleted = 1', whereArgs: [id]);
  }

  Future<int> emptyTrash() async {
    final rows = await db.query('tasks', columns: ['id'], where: 'deleted = 1');
    for (final r in rows) {
      await db.delete('tasks', where: 'id = ?', whereArgs: [r['id']]);
    }
    return rows.length;
  }

  Future<Directory> saveDirectory(Directory dir) async {
    final now = nowIso();
    final saved = dir.copyWith(
      id: dir.id.isEmpty ? const Uuid().v4() : dir.id,
      createdAt: dir.createdAt.isEmpty ? now : dir.createdAt,
      updatedAt: now,
    );
    await _writeEntity('directories', saved.toJson(), {
      'parent_id': saved.parentId,
      'sort_order': saved.sortOrder,
    });
    await _log('directory', saved.id, 'update', saved.toJson());
    return saved;
  }

  Future<Category> saveCategory(Category cat) async {
    final now = nowIso();
    final saved = Category(
      id: cat.id.isEmpty ? const Uuid().v4() : cat.id,
      name: cat.name,
      color: cat.color,
      icon: cat.icon,
      sortOrder: cat.sortOrder,
      createdAt: cat.createdAt.isEmpty ? now : cat.createdAt,
      updatedAt: now,
      deleted: cat.deleted,
    );
    await _writeEntity('categories', saved.toJson(), {'sort_order': saved.sortOrder});
    await _log('category', saved.id, 'update', saved.toJson());
    return saved;
  }

  Future<TaskTemplate> saveTemplate(TaskTemplate tpl) async {
    final now = nowIso();
    final saved = TaskTemplate(
      id: tpl.id.isEmpty ? const Uuid().v4() : tpl.id,
      name: tpl.name,
      description: tpl.description,
      directoryId: tpl.directoryId,
      categoryId: tpl.categoryId,
      priority: tpl.priority,
      remindEnabled: tpl.remindEnabled,
      remindBefore: tpl.remindBefore,
      subtasks: tpl.subtasks,
      tags: tpl.tags,
      sortOrder: tpl.sortOrder,
      createdAt: tpl.createdAt.isEmpty ? now : tpl.createdAt,
      updatedAt: now,
      deleted: tpl.deleted,
    );
    await _writeEntity('templates', saved.toJson(), {'sort_order': saved.sortOrder});
    await _log('template', saved.id, 'update', saved.toJson());
    return saved;
  }

  Future<void> deleteTemplate(String id) async {
    final rows = await db.query('templates', columns: ['data'], where: 'id = ?', whereArgs: [id]);
    if (rows.isEmpty) return;
    final tpl = TaskTemplate.fromEncoded(rows.first['data'] as String);
    final deleted = TaskTemplate(
      id: tpl.id, name: tpl.name, description: tpl.description, directoryId: tpl.directoryId,
      categoryId: tpl.categoryId, priority: tpl.priority, remindEnabled: tpl.remindEnabled,
      remindBefore: tpl.remindBefore, subtasks: tpl.subtasks, tags: tpl.tags,
      sortOrder: tpl.sortOrder, createdAt: tpl.createdAt, updatedAt: nowIso(), deleted: true,
    );
    await _writeEntity('templates', deleted.toJson(), {'sort_order': deleted.sortOrder});
    await _log('template', id, 'delete', deleted.toJson());
  }

  Future<Task> createFromTemplate(String templateId) async {
    final rows = await db.query('templates', columns: ['data'], where: 'id = ?', whereArgs: [templateId]);
    if (rows.isEmpty) throw StateError('模板不存在');
    final tpl = TaskTemplate.fromEncoded(rows.first['data'] as String);
    return saveTask(Task(
      name: tpl.name,
      description: tpl.description,
      directoryId: tpl.directoryId,
      categoryId: tpl.categoryId,
      priority: tpl.priority,
      remindEnabled: tpl.remindEnabled,
      remindBefore: tpl.remindBefore,
      subtasks: tpl.subtasks,
      tags: tpl.tags,
    ));
  }

  Future<void> _writeEntity(String table, Map<String, dynamic> json, Map<String, dynamic> columns) async {
    final row = <String, dynamic>{
      'id': json['id'],
      'updated_at': json['updated_at'],
      'deleted': (json['deleted'] as bool?) == true ? 1 : 0,
      'sort_order': json['sort_order'] ?? 0,
      'data': jsonEncode(json),
      ...columns,
    };
    await db.insert(table, row, conflictAlgorithm: ConflictAlgorithm.replace);
  }

  /// 写本地变更日志；`seq` 自增由 SQLite 负责。
  Future<int> _log(String entityType, String entityId, String op, Map<String, dynamic> payload) async {
    return db.insert('change_logs', {
      'id': const Uuid().v4(),
      'entity_type': entityType,
      'entity_id': entityId,
      'op': op,
      'payload': jsonEncode(payload),
      'timestamp': nowIso(),
      'origin': 'local',
    });
  }

  // ==================== HTTP 单权威源状态 ====================

  Future<int> serverRev() async => int.tryParse(await _kv('server_rev') ?? '') ?? 0;
  Future<void> setServerRev(int rev) => _setKv('server_rev', rev.toString());

  /// 本地记录的某实体服务端版本（推送时作为 base_rev）。
  Future<int> entityRev(String entityType, String entityId) async {
    final rows = await db.query('entity_revs',
        columns: ['rev'], where: 'entity_type = ? AND entity_id = ?',
        whereArgs: [entityType, entityId]);
    return rows.isEmpty ? 0 : (rows.first['rev'] as num).toInt();
  }

  Future<void> setEntityRev(String entityType, String entityId, int rev) => db.insert(
        'entity_revs',
        {'entity_type': entityType, 'entity_id': entityId, 'rev': rev},
        conflictAlgorithm: ConflictAlgorithm.replace,
      );

  /// 本地未推送变更（HTTP 模式：seq > last_pushed_seq）。
  Future<List<ChangeLog>> pendingChanges() async => localChangesSince(await lastPushedSeq());

  /// HTTP 模式推送成功：清游标并更新每个实体的 base_rev。
  Future<void> markHttpPushed(int maxSeq, Map<String, int> entityRevs) async {
    await _setKv('last_pushed_seq', maxSeq.toString());
    for (final entry in entityRevs.entries) {
      // key 格式 "type|id"
      final parts = entry.key.split('|');
      if (parts.length == 2) await setEntityRev(parts[0], parts[1], entry.value);
    }
  }

  /// 应用服务端变更（带 rev）：写实体 + 更新 entity_revs。
  /// 与 WebDAV 的 apply_remote_changes 不同：版本由服务端 rev 决定，
  /// 本地不再用 updated_at 做 LWW，直接以服务端为准覆盖。
  Future<int> applyServerChanges(List<ChangeLog> changes, int serverRev) async {
    var applied = 0;
    await db.transaction((txn) async {
      for (final c in changes) {
        final revField = c.payload['_rev'];
        final rev = revField is num ? revField.toInt() : serverRev;
        final table = switch (c.entityType) {
          'task' => 'tasks',
          'directory' => 'directories',
          'category' => 'categories',
          'template' => 'templates',
          _ => null,
        };
        if (table == null) continue;
        final json = Map<String, dynamic>.from(c.payload)..remove('_rev');
        final columns = <String, dynamic>{
          'id': c.entityId,
          'updated_at': json['updated_at'] ?? c.timestamp,
          'deleted': (json['deleted'] as bool?) == true ? 1 : 0,
          'sort_order': json['sort_order'] ?? 0,
          'data': jsonEncode(json),
        };
        if (table == 'tasks') {
          columns.addAll({
            'directory_id': json['directory_id'],
            'category_id': json['category_id'],
            'status': json['status'],
            'due_date': json['due_date'],
          });
        } else if (table == 'directories') {
          columns['parent_id'] = json['parent_id'];
        }
        await txn.insert(table, columns, conflictAlgorithm: ConflictAlgorithm.replace);
        await txn.insert('entity_revs', {
          'entity_type': c.entityType,
          'entity_id': c.entityId,
          'rev': rev,
        }, conflictAlgorithm: ConflictAlgorithm.replace);
        applied++;
      }
      await txn.insert('kv', {'key': 'server_rev', 'value': serverRev.toString()},
          conflictAlgorithm: ConflictAlgorithm.replace);
    });
    return applied;
  }

  /// 全量替换本地缓存（首连 snapshot）。
  Future<void> replaceSnapshot(
    List<Task> tasks,
    List<Directory> dirs,
    List<Category> cats,
    List<TaskTemplate> tpls,
    int serverRev,
  ) async {
    await db.transaction((txn) async {
      for (final table in ['tasks', 'directories', 'categories', 'templates', 'entity_revs']) {
        await txn.delete(table);
      }
      for (final t in tasks) {
        await txn.insert('tasks', {
          'id': t.id, 'directory_id': t.directoryId, 'category_id': t.categoryId,
          'status': t.status, 'due_date': t.dueDate,
          'updated_at': t.updatedAt, 'deleted': t.deleted ? 1 : 0,
          'sort_order': t.sortOrder, 'data': t.encode(),
        });
      }
      for (final d in dirs) {
        await txn.insert('directories', {
          'id': d.id, 'parent_id': d.parentId, 'updated_at': d.updatedAt,
          'deleted': d.deleted ? 1 : 0, 'sort_order': d.sortOrder, 'data': d.encode(),
        });
      }
      for (final c in cats) {
        await txn.insert('categories', {
          'id': c.id, 'updated_at': c.updatedAt, 'deleted': c.deleted ? 1 : 0,
          'sort_order': c.sortOrder, 'data': c.encode(),
        });
      }
      for (final t in tpls) {
        await txn.insert('templates', {
          'id': t.id, 'updated_at': t.updatedAt, 'deleted': t.deleted ? 1 : 0,
          'sort_order': t.sortOrder, 'data': t.encode(),
        });
      }
      await txn.insert('kv', {'key': 'server_rev', 'value': serverRev.toString()},
          conflictAlgorithm: ConflictAlgorithm.replace);
      // 快照后本地变更队列清空：服务端已成权威，本地缓存与之对齐
      await txn.delete('change_logs');
    });
  }

  // ==================== 同步状态（WebDAV legacy） ====================

  Future<int> lastPushedSeq() async {
    final raw = await _kv('last_pushed_seq');
    return int.tryParse(raw ?? '') ?? 0;
  }

  Future<void> setLastPushedSeq(int seq) => _setKv('last_pushed_seq', seq.toString());

  Future<void> resetSyncCursor() async {
    await _setKv('last_pushed_seq', '0');
    await _setKv('sync_seen_files', '[]');
  }

  Future<List<String>> seenFiles() async {
    final raw = await _kv('sync_seen_files');
    if (raw == null || raw.isEmpty) return const [];
    try {
      return (jsonDecode(raw) as List).map((e) => e.toString()).toList();
    } catch (_) {
      return const [];
    }
  }

  Future<void> setSeenFiles(List<String> files) =>
      _setKv('sync_seen_files', jsonEncode(files));

  Future<List<ChangeLog>> localChangesSince(int seq) async {
    final rows = await db.query(
      'change_logs',
      where: "origin = 'local' AND seq > ?",
      whereArgs: [seq],
      orderBy: 'seq ASC',
    );
    return rows.map((r) => _rowToChange(r)).toList();
  }

  ChangeLog _rowToChange(Map<String, dynamic> r) => ChangeLog(
        id: r['id'] as String,
        seq: (r['seq'] as num).toInt(),
        entityType: r['entity_type'] as String,
        entityId: r['entity_id'] as String,
        op: r['op'] as String,
        payload: asMap(jsonDecode(r['payload'] as String)),
        timestamp: r['timestamp'] as String,
      );

  /// 应用远端变更（幂等 + LWW）。返回 (应用条数, 真冲突数)。
  Future<(int, int)> applyRemoteChanges(List<ChangeLog> changes) async {
    var applied = 0;
    var conflicts = 0;
    await db.transaction((txn) async {
      for (final c in changes) {
        final exists = await txn.query('change_logs', columns: ['seq'], where: 'id = ?', whereArgs: [c.id]);
        if (exists.isNotEmpty) continue;
        await txn.insert('change_logs', {
          'id': c.id,
          'entity_type': c.entityType,
          'entity_id': c.entityId,
          'op': c.op,
          'payload': jsonEncode(c.payload),
          'timestamp': c.timestamp,
          'origin': 'remote',
        });
        final conflict = await _applyEntityLww(txn, c);
        applied++;
        if (conflict) conflicts++;
      }
    });
    return (applied, conflicts);
  }

  Future<bool> _applyEntityLww(DatabaseExecutor txn, ChangeLog c) async {
    final table = switch (c.entityType) {
      'task' => 'tasks',
      'directory' => 'directories',
      'category' => 'categories',
      'template' => 'templates',
      _ => null,
    };
    if (table == null) return false;

    final localRows = await txn.query(table, columns: ['data', 'updated_at'], where: 'id = ?', whereArgs: [c.entityId]);
    final remoteUpdatedAt = c.payload['updated_at']?.toString() ?? c.timestamp;
    final hadLocal = localRows.isNotEmpty;
    if (hadLocal) {
      final localUpdatedAt = localRows.first['updated_at']?.toString() ?? '';
      if (remoteUpdatedAt.compareTo(localUpdatedAt) <= 0) return false;
    }

    final hasUnpushed = await _hasUnpushed(txn, c.entityId);
    if (hadLocal && hasUnpushed) {
      await txn.insert('conflicts', {
        'id': const Uuid().v4(),
        'entity_type': c.entityType,
        'entity_id': c.entityId,
        'local': localRows.first['data'],
        'remote': jsonEncode(c.payload),
        'detected_at': nowIso(),
      }, conflictAlgorithm: ConflictAlgorithm.replace);
    }

    final json = c.payload;
    final columns = <String, dynamic>{
      'id': c.entityId,
      'updated_at': remoteUpdatedAt,
      'deleted': (json['deleted'] as bool?) == true ? 1 : 0,
      'sort_order': json['sort_order'] ?? 0,
      'data': jsonEncode(json),
    };
    if (table == 'tasks') {
      columns.addAll({
        'directory_id': json['directory_id'],
        'category_id': json['category_id'],
        'status': json['status'],
        'due_date': json['due_date'],
      });
    } else if (table == 'directories') {
      columns['parent_id'] = json['parent_id'];
    }
    await txn.insert(table, columns, conflictAlgorithm: ConflictAlgorithm.replace);
    return hadLocal && hasUnpushed;
  }

  Future<bool> _hasUnpushed(DatabaseExecutor txn, String entityId) async {
    final last = await _kv('last_pushed_seq');
    final rows = await txn.query(
      'change_logs',
      columns: ['seq'],
      where: "origin = 'local' AND entity_id = ? AND seq > ?",
      whereArgs: [entityId, int.tryParse(last ?? '') ?? 0],
      limit: 1,
    );
    return rows.isNotEmpty;
  }

  // ==================== 冲突 / 通知 ====================

  Future<void> saveConflictRecord(
    String entityType,
    String entityId,
    String localJson,
    String remoteJson,
  ) => db.insert('conflicts', {
        'id': const Uuid().v4(),
        'entity_type': entityType,
        'entity_id': entityId,
        'local': localJson,
        'remote': remoteJson,
        'detected_at': nowIso(),
      }, conflictAlgorithm: ConflictAlgorithm.replace);

  Future<List<ConflictRecord>> listConflicts() async {
    final rows = await db.query('conflicts', orderBy: 'detected_at DESC');
    return rows.map((r) => ConflictRecord(
          id: r['id'] as String,
          entityType: r['entity_type'] as String,
          entityId: r['entity_id'] as String,
          local: asMap(jsonDecode(r['local'] as String)),
          remote: asMap(jsonDecode(r['remote'] as String)),
          detectedAt: r['detected_at'] as String,
        )).toList();
  }

  Future<void> resolveConflict(String id, String resolution, Task? merged) async {
    final rows = await db.query('conflicts', where: 'id = ?', whereArgs: [id]);
    if (rows.isEmpty) return;
    final c = rows.first;
    if (resolution == 'local' || resolution == 'merged') {
      final chosen = resolution == 'merged' && merged != null
          ? merged
          : Task.fromJson(asMap(jsonDecode(c['local'] as String)));
      final saved = await saveTask(chosen.copyWith(updatedAt: nowIso()));
      await _log('task', saved.id, 'update', saved.toJson());
    }
    // remote：远端版本已在 LWW 阶段落库，无需额外写入
    await db.delete('conflicts', where: 'id = ?', whereArgs: [id]);
  }

  Future<void> addNotification(AppNotification n) => db.insert(
        'notifications', n.toJson(), conflictAlgorithm: ConflictAlgorithm.replace);

  Future<List<AppNotification>> listNotifications({int limit = 100}) async {
    final rows = await db.query('notifications', orderBy: 'created_at DESC', limit: limit);
    return rows.map((r) => AppNotification(
          id: r['id'] as String,
          taskId: r['task_id'] as String,
          kind: r['kind'] as String,
          title: r['title'] as String,
          body: r['body'] as String,
          createdAt: r['created_at'] as String,
          read: (r['read'] as num?) == 1,
        )).toList();
  }

  Future<int> unreadCount() async {
    final r = await db.rawQuery('SELECT COUNT(*) AS n FROM notifications WHERE read = 0');
    return (r.first['n'] as num?)?.toInt() ?? 0;
  }

  Future<void> markNotificationsRead(List<String> ids) async {
    for (final id in ids) {
      await db.update('notifications', {'read': 1}, where: 'id = ?', whereArgs: [id]);
    }
  }

  Future<void> markAllRead() async =>
      db.update('notifications', {'read': 1}, where: 'read = 0');

  Future<void> clearNotifications() async => db.delete('notifications');

  // ==================== 设置 / 快照 ====================

  Future<AppSettings> settings() async {
    final raw = await _kv('settings');
    return raw == null || raw.isEmpty ? const AppSettings() : AppSettings.fromEncoded(raw);
  }

  Future<void> saveSettings(AppSettings settings) =>
      _setKv('settings', settings.encode());

  Future<void> seedDefaults() async {
    if (await _kv('seeded') != null) return;
    final cats = await listCategories();
    if (cats.isEmpty) {
      final defaults = [
        ('工作', '#4F8EF7', '💼'),
        ('生活', '#10B981', '🏠'),
        ('学习', '#F59E0B', '📚'),
      ];
      for (var i = 0; i < defaults.length; i++) {
        final (name, color, icon) = defaults[i];
        await saveCategory(Category(
          name: name, color: color, icon: icon, sortOrder: i));
      }
    }
    await _setKv('seeded', '1');
  }
}
