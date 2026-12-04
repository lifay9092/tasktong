/// HTTP 单权威源同步传输层。
/// 与 `../sync-server` 的 API v1 契约严格对齐（见 HTTP-API契约.md）。
/// WebDAV 传输保留在 sync_engine.dart 中作为 legacy，两者互不影响。
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io' as io;

import 'package:http/http.dart' as http;
import 'package:http/io_client.dart' as io_client;

import 'app_logger.dart';
import '../domain/models.dart';
import 'local_store.dart';

/// HTTP 同步配置（与 WebdavConfig 并列，存在安全存储里的 token）。
class HttpSyncConfig {
  final String baseUrl;
  final String token;
  final bool insecure;

  const HttpSyncConfig({
    this.baseUrl = '',
    this.token = '',
    this.insecure = false,
  });

  bool get isConfigured => baseUrl.trim().isNotEmpty && token.isNotEmpty;

  HttpSyncConfig copyWith({String? baseUrl, String? token, bool? insecure}) =>
      HttpSyncConfig(
        baseUrl: baseUrl ?? this.baseUrl,
        token: token ?? this.token,
        insecure: insecure ?? this.insecure,
      );

  Map<String, dynamic> toJson() => {
        'base_url': baseUrl,
        'insecure': insecure,
        // token 不落库
      };

  factory HttpSyncConfig.fromJson(Map<String, dynamic> j) => HttpSyncConfig(
        baseUrl: j['base_url']?.toString() ?? '',
        insecure: j['insecure'] == true,
      );
}

class _ServerConflict {
  final String entityType;
  final String entityId;
  final String serverRev;
  final Map<String, dynamic> serverPayload;

  _ServerConflict(this.entityType, this.entityId, this.serverRev, this.serverPayload);
}

class HttpSyncTransport {
  final LocalStore store;
  final HttpSyncConfig cfg;
  late final http.Client _client;
  late final Map<String, String> _headers;

  HttpSyncTransport(this.store, this.cfg) {
    if (!cfg.isConfigured) throw ArgumentError('HTTP 同步未配置完整（需要地址和 token）');
    var base = cfg.baseUrl.trim().replaceAll(RegExp(r'/+$'), '');
    _base = '$base/';
    if (cfg.insecure) {
      final inner = io.HttpClient()..badCertificateCallback = (_, _, _) => true;
      _client = io_client.IOClient(inner);
    } else {
      _client = http.Client();
    }
    _headers = {
      'Authorization': 'Bearer ${cfg.token}',
      'Content-Type': 'application/json; charset=utf-8',
    };
  }

  late final String _base;

  void close() => _client.close();

  String _url(String path) => '$_base${path.replaceAll(RegExp(r'^/+'), '')}';

  /// 统一网络异常诊断（尤其模拟器访问宿主机的地址陷阱）。
  Future<http.Response> _request(Future<http.Response> Function() send) async {
    try {
      return await send();
    } catch (e) {
      logError('http', '网络请求异常: $e');
      final url = _url('health');
      final host = Uri.tryParse(url)?.host ?? '';
      final isLoopback = host == 'localhost' || host == '127.0.0.1' || host == '::1';
      if (isLoopback) {
        throw '无法连接 $host：模拟器中 127.0.0.1 指的是模拟器自身，不是电脑。'
            '请把服务地址改成 http://10.0.2.2:<端口>/（Android 模拟器访问宿主机的地址）'
            '或电脑的局域网 IP。原始错误：$e';
      }
      throw '无法连接 $host：$e（请确认服务已启动、端口正确、电脑防火墙允许）';
    }
  }

  Future<Map<String, dynamic>> _get(String path) async {
    final r = await _request(() => _client.get(Uri.parse(_url(path)), headers: _headers));
    if (r.statusCode == 401) {
      logError('http', 'GET $path 认证失败（401，token 无效或过期）');
      throw '认证失败：token 无效或已过期';
    }
    if (r.statusCode < 200 || r.statusCode >= 300) {
      final body = utf8.decode(r.bodyBytes);
      logError('http', 'GET $path 返回 ${r.statusCode}: $body');
      throw 'GET $path 返回 ${r.statusCode}: $body';
    }
    try {
      return asMap(jsonDecode(utf8.decode(r.bodyBytes)));
    } catch (e) {
      logError('http', 'GET $path 响应解析失败: $e');
      rethrow;
    }
  }

  Future<Map<String, dynamic>> _post(String path, Object body) async {
    final r = await _request(() => _client.post(
      Uri.parse(_url(path)),
      headers: _headers,
      body: utf8.encode(jsonEncode(body)),
    ));
    if (r.statusCode == 401) {
      logError('http', 'POST $path 认证失败（401，token 无效或过期）');
      throw '认证失败：token 无效或已过期';
    }
    if (r.statusCode < 200 || r.statusCode >= 300) {
      final respBody = utf8.decode(r.bodyBytes);
      logError('http', 'POST $path 返回 ${r.statusCode}: $respBody');
      throw 'POST $path 返回 ${r.statusCode}: $respBody';
    }
    try {
      return asMap(jsonDecode(utf8.decode(r.bodyBytes)));
    } catch (e) {
      logError('http', 'POST $path 响应解析失败: $e');
      rethrow;
    }
  }

  /// 删除请求（备份管理等管理端点）。
  Future<Map<String, dynamic>> _delete(String path) async {
    final r = await _request(() => _client.delete(Uri.parse(_url(path)), headers: _headers));
    if (r.statusCode == 401) {
      logError('http', 'DELETE $path 认证失败（401，token 无效或过期）');
      throw '认证失败：token 无效或已过期';
    }
    if (r.statusCode < 200 || r.statusCode >= 300) {
      final body = utf8.decode(r.bodyBytes);
      logError('http', 'DELETE $path 返回 ${r.statusCode}: $body');
      throw 'DELETE $path 返回 ${r.statusCode}: $body';
    }
    try {
      return asMap(jsonDecode(utf8.decode(r.bodyBytes)));
    } catch (e) {
      logError('http', 'DELETE $path 响应解析失败: $e');
      rethrow;
    }
  }

  /// 健康/认证检查。
  Future<Map<String, dynamic>> checkConnection() async {
    final health = await _get('health');
    final verify = await _post('v1/auth/verify', {'token': cfg.token});
    if (verify['ok'] != true) throw 'token 验证失败';
    return health;
  }

  /// 首次连接：全量快照覆盖本地缓存。
  Future<int> bootstrap() async {
    final data = await _get('v1/snapshot');
    final tasks = (data['tasks'] as List?)?.map((e) => Task.fromJson(asMap(e))).toList() ?? [];
    final dirs = (data['directories'] as List?)?.map((e) => Directory.fromJson(asMap(e))).toList() ?? [];
    final cats = (data['categories'] as List?)?.map((e) => Category.fromJson(asMap(e))).toList() ?? [];
    final tpls = (data['templates'] as List?)?.map((e) => TaskTemplate.fromJson(asMap(e))).toList() ?? [];
    final rev = asInt(data['server_rev']);
    await store.replaceSnapshot(tasks, dirs, cats, tpls, rev);
    return tasks.length + dirs.length + cats.length + tpls.length;
  }

  /// 增量拉取：since 游标 + 逐条应用服务端 rev。
  Future<(int, int)> pull() async {
    final since = await store.serverRev();
    final data = await _get('v1/sync?since=$since&limit=500');
    final raw = data['changes'] as List? ?? const [];
    if (raw.isEmpty) return (0, since);

    final changes = raw.map((e) {
      final m = asMap(e);
      final rev = asInt(m['rev']);
      final payload = asMap(m['payload']);
      payload['_rev'] = rev; // 携带服务端版本供 store 写入 entity_revs
      return ChangeLog(
        id: m['id']?.toString() ?? '',
        seq: rev,
        entityType: m['entity_type']?.toString() ?? 'task',
        entityId: m['entity_id']?.toString() ?? '',
        op: m['op']?.toString() ?? 'update',
        payload: payload,
        timestamp: m['timestamp']?.toString() ?? '',
      );
    }).toList();
    final nextRev = asInt(data['next_rev'], since);
    final applied = await store.applyServerChanges(changes, nextRev);
    return (applied, nextRev);
  }

  /// 增量推送：本地变更 + base_rev（entity_revs）+ 处理服务端冲突。
  Future<({int applied, int serverRev, int conflicts})> push() async {
    final pending = await store.pendingChanges();
    if (pending.isEmpty) {
      final rev = await store.serverRev();
      return (applied: 0, serverRev: rev, conflicts: 0);
    }
    final changes = <Map<String, dynamic>>[];
    for (final c in pending) {
      final baseRev = await store.entityRev(c.entityType, c.entityId);
      changes.add({
        'id': c.id,
        'entity_type': c.entityType,
        'entity_id': c.entityId,
        'op': c.op,
        'base_rev': baseRev,
        'payload': c.payload,
        'timestamp': c.timestamp,
      });
    }
    logInfo('http', '推送 ${pending.length} 条变更到 v1/sync');
    final data = await _post('v1/sync', {
      'device_id': store.deviceId,
      'changes': changes,
    });
    final applied = asInt(data['applied']);
    final newRev = asInt(data['server_rev']);
    logInfo('http', '推送结果：成功=$applied server_rev=$newRev 冲突=${(data['conflicts'] as List? ?? const []).length}');

    // 冲突：服务端版本生效，本地被覆盖版本存入 conflicts 表供手动合并
    final conflicts = <_ServerConflict>[];
    for (final item in (data['conflicts'] as List? ?? const [])) {
      final m = asMap(item);
      conflicts.add(_ServerConflict(
        m['entity_type']?.toString() ?? 'task',
        m['entity_id']?.toString() ?? '',
        '${m['server_rev'] ?? 0}',
        asMap(m['server_payload']),
      ));
    }
    if (conflicts.isNotEmpty) {
      for (final c in conflicts) {
        final local = await store.getTask(c.entityId);
        if (local != null) {
          await store.saveConflictRecord(
            c.entityType, c.entityId, local.encode(), jsonEncode(c.serverPayload));
        }
      }
    }

    // 推送成功后：按服务端返回的"实体级 rev"逐条更新 base_rev。
    // 不能用全局 newRev 覆盖所有实体：批量推送时各实体 rev 不同，会导致
    // 后续推送 base_rev 偏大、被判冲突且无法收敛。
    final maxSeq = pending.map((c) => c.seq).reduce((a, b) => a > b ? a : b);
    await store.setLastPushedSeq(maxSeq);
    await store.setServerRev(newRev);
    final appliedRevsRaw = data['applied_revs'];
    if (appliedRevsRaw is List) {
      // 新服务端：按实体级 rev 精确设置（批量推送时各实体 rev 不同）
      for (final item in appliedRevsRaw) {
        final m = asMap(item);
        final type = m['entity_type']?.toString() ?? 'task';
        final entityId = m['entity_id']?.toString() ?? '';
        final rev = asInt(m['rev']);
        if (rev > 0) await store.setEntityRev(type, entityId, rev);
      }
      // 冲突实体不在 applied_revs 中，其 base_rev 保持推送前的值
    } else {
      // 兼容旧服务端（未返回 applied_revs）：退化为全局 rev，但跳过冲突实体
      for (final c in pending) {
        final isConflict = conflicts.any(
          (x) => x.entityId == c.entityId && x.entityType == c.entityType);
        if (!isConflict) await store.setEntityRev(c.entityType, c.entityId, newRev);
      }
    }
    return (applied: applied, serverRev: newRev, conflicts: conflicts.length);
  }

  /// 把本地缓存（原 WebDAV 时代数据）全量导入服务端，保留原 ID。
  /// 用于从 WebDAV legacy 迁移到 HTTP 单权威源。
  Future<int> importLocalData() async {
    final tasks = await store.listTasks();
    final dirs = await store.listDirectories();
    final cats = await store.listCategories();
    final tpls = await store.listTemplates();
    final data = await _post('v1/import', {
      'tasks': tasks.map((e) => e.toJson()).toList(),
      'directories': dirs.map((e) => e.toJson()).toList(),
      'categories': cats.map((e) => e.toJson()).toList(),
      'templates': tpls.map((e) => e.toJson()).toList(),
    });
    final imported = asInt(data['imported']);
    await store.setServerRev(asInt(data['server_rev']));
    return imported;
  }

  /// SSE 实时监听：每收到 change 事件回调一次；断线时抛异常由调用方降级轮询。
  /// [onEvent] 收到服务端 rev；[signal] 用于外部取消。
  Future<void> listenEvents(
    void Function(int rev) onEvent, {
    FutureOr<bool> Function()? shouldStop,
    Duration retryDelay = const Duration(seconds: 5),
  }) async {
    while (true) {
      if (shouldStop != null && await shouldStop()) return;
      final since = await store.serverRev();
      final req = http.Request('GET', Uri.parse(_url('v1/events?since=$since')))
        ..headers.addAll({..._headers, 'Accept': 'text/event-stream'});
      try {
        final resp = await _client.send(req);
        if (resp.statusCode != 200) throw 'SSE 返回 ${resp.statusCode}';
        String eventName = '';
        await for (final chunk in resp.stream.transform(utf8.decoder).transform(const LineSplitter())) {
          final line = chunk.trimRight();
          if (line.startsWith('event:')) {
            eventName = line.substring(6).trim();
          } else if (line.startsWith('data:') && eventName == 'change') {
            final data = asMap(jsonDecode(line.substring(5).trim()));
            final rev = asInt(data['rev']);
            if (rev > 0) onEvent(rev);
            eventName = '';
          } else if (line.isEmpty) {
            eventName = '';
          }
          if (shouldStop != null && await shouldStop()) return;
        }
      } catch (e) {
        // 断线：循环重连；调用方同时保持轮询作为兜底
        logWarn('http', 'SSE 连接断开/异常: $e；${retryDelay.inSeconds} 秒后重连');
      }
      await Future.delayed(retryDelay);
    }
  }

  /// 列出服务端备份。
  Future<List<BackupInfo>> listBackups() async {
    final data = await _get('v1/backups');
    final list = asMapList(data['backups']);
    return list.map((e) => BackupInfo.fromJson(asMap(e))).toList();
  }

  /// 立即生成一个备份（同一天已有则服务端直接返回已有备份）。
  Future<BackupInfo> createBackup() async {
    final data = await _post('v1/backups', const <String, dynamic>{});
    return BackupInfo.fromJson(data);
  }

  /// 删除指定备份。
  Future<void> deleteBackup(String name) async {
    await _delete('v1/backups/${Uri.encodeComponent(name)}');
  }

  /// 一次完整同步：先推后拉。
  Future<SyncResult> syncOnce() async {
    final started = DateTime.now();
    try {
      final pushed = await push();
      final (pulled, rev) = await pull();
      logInfo('sync', 'HTTP 同步完成：推送=${pushed.applied} 拉取=$pulled 冲突=${pushed.conflicts} '
          '耗时=${DateTime.now().difference(started).inMilliseconds}ms');
      return SyncResult(
        pushed: pushed.applied,
        pulled: pulled,
        conflicts: pushed.conflicts,
        lastSyncAt: nowIso(),
      );
    } catch (e) {
      logError('sync', 'HTTP 同步失败：$e（耗时 ${DateTime.now().difference(started).inMilliseconds}ms）');
      return SyncResult(error: e.toString());
    }
  }
}
