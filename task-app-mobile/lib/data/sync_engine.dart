/// WebDAV 客户端与同步引擎：与 Tauri 桌面端 `src-tauri/src/{webdav,sync}.rs` 严格对齐。
library;

import 'dart:convert';
import 'dart:io' as io;

import 'package:http/http.dart' as http;
import 'package:http/io_client.dart' as io_client;

import '../data/local_store.dart';
import '../domain/models.dart';

class WebdavClient {
  final WebdavConfig cfg;
  late final String base;
  late final http.Client _client;
  late final Map<String, String> _auth;

  WebdavClient(this.cfg) {
    if (cfg.url.trim().isEmpty) throw ArgumentError('未配置 WebDAV 地址');
    var b = cfg.url.trim().replaceAll(RegExp(r'/+$'), '');
    if (cfg.dir.trim().isNotEmpty) {
      b = '$b/${cfg.dir.trim().replaceAll(RegExp(r'^/+|/+$'), '')}';
    }
    base = '$b/';
    if (cfg.insecure) {
      // 与桌面端 reqwest 的 danger_accept_invalid_certs(true) 对齐：
      // 允许局域网自签名 HTTPS 证书。仅当用户显式勾选时启用。
      final inner = io.HttpClient()
        ..badCertificateCallback = (_, _, _) => true;
      _client = io_client.IOClient(inner);
    } else {
      _client = http.Client();
    }
    final basic = base64Encode(utf8.encode('${cfg.username}:${cfg.password}'));
    _auth = {'Authorization': 'Basic $basic'};
  }

  String url(String rel) => base + rel.replaceAll(RegExp(r'^/+'), '');

  void close() => _client.close();

  /// 把底层异常翻译成用户可读的诊断信息（证书错误、超时、DNS 等）。
  String _explain(Object e) {
    final text = e.toString();
    if (text.contains('CERTIFICATE') || text.contains('Bad certificate') ||
        text.contains('HandshakeException') || text.contains('certificate')) {
      return '证书校验失败：$text（请确认已勾选"跳过 TLS 证书校验"）';
    }
    if (text.contains('Connection refused') || text.contains('Failed host lookup')) {
      return '无法连接服务器：$text';
    }
    if (text.contains('TimeoutException') || text.contains('timed out')) {
      return '连接超时：$text';
    }
    return '网络错误：$text';
  }

  Future<String> getText(String rel) async {
    final r = await _client.get(Uri.parse(url(rel)), headers: _auth).catchError(
        (Object e) => throw _explain(e));
    if (r.statusCode == 404) return '';
    if (r.statusCode < 200 || r.statusCode >= 300) {
      throw 'GET $rel 返回 ${r.statusCode}';
    }
    return utf8.decode(r.bodyBytes);
  }

  Future<void> putText(String rel, String content) async {
    final r = await _client.put(
      Uri.parse(url(rel)),
      headers: {..._auth, 'Content-Type': 'application/json; charset=utf-8'},
      body: utf8.encode(content),
    ).catchError((Object e) => throw _explain(e));
    if ((r.statusCode < 200 || r.statusCode >= 300) && r.statusCode != 204) {
      throw 'PUT $rel 返回 ${r.statusCode}';
    }
  }

  /// 创建集合；405/409 时 PROPFIND 确认存在即视为成功。
  Future<void> mkcol(String rel) async {
    var path = url(rel);
    if (!path.endsWith('/')) path += '/';
    final r = await _client
        .send(http.Request('MKCOL', Uri.parse(path))..headers.addAll(_auth))
        .catchError((Object e) => throw _explain(e));
    final status = r.statusCode;
    await r.stream.drain<void>();
    if (status >= 200 && status < 300) return;
    if (status == 405 || status == 409) {
      if (await exists(rel)) return;
      throw 'MKCOL $rel 返回 $status（请检查写权限/父目录）';
    }
    throw 'MKCOL $rel 返回 $status';
  }

  Future<bool> exists(String rel) async {
    var path = url(rel);
    if (!path.endsWith('/')) path += '/';
    final req = http.Request('PROPFIND', Uri.parse(path))..headers.addAll({..._auth, 'Depth': '0'});
    final r = await _client.send(req).catchError((Object e) => throw _explain(e));
    await r.stream.drain<void>();
    return (r.statusCode >= 200 && r.statusCode < 300) || r.statusCode == 207;
  }

  /// PROPFIND Depth:1，返回文件名（去掉自身）。
  Future<List<String>> list(String rel) async {
    const body = '''<?xml version="1.0" encoding="utf-8" ?>
<D:propfind xmlns:D="DAV:"><D:prop><D:getlastmodified/><D:getcontentlength/></D:prop></D:propfind>''';
    final req = http.Request('PROPFIND', Uri.parse(url(rel)))
      ..headers.addAll({..._auth, 'Depth': '1', 'Content-Type': 'application/xml; charset=utf-8'})
      ..bodyBytes = utf8.encode(body);
    final r = await _client.send(req).catchError((Object e) => throw _explain(e));
    final text = utf8.decode(await r.stream.toList().then((parts) => parts.expand((x) => x).toList()));
    if (r.statusCode == 404) return const [];
    if ((r.statusCode < 200 || r.statusCode >= 300) && r.statusCode != 207) {
      throw 'PROPFIND $rel 返回 ${r.statusCode}';
    }
    return parsePropfind(text);
  }

  /// 逐步确保 `cfg.dir` 各级目录存在，然后创建 changes。
  Future<void> ensureRemoteDirs() async {
    var root = cfg.copyWith(dir: '');
    final rootClient = WebdavClient(root);
    final acc = <String>[];
    for (final seg in cfg.dir.split('/').where((s) => s.trim().isNotEmpty)) {
      acc.add(seg.trim());
      await rootClient.mkcol(acc.join('/'));
    }
    rootClient.close();
    await mkcol('changes');
  }

  Future<String> testConnection() async {
    final lines = <String>[];
    await ensureRemoteDirs();
    lines.add('✔ 目录已就绪');
    await putText('changes/_probe.json', '[]');
    lines.add('✔ 可写入（PUT 成功）');
    final probe = await getText('changes/_probe.json');
    if (probe.isEmpty) throw '写入后读取不到测试文件';
    lines.add('✔ 可读取（GET 成功）');
    final files = await list('changes');
    lines.add('✔ 可列举（changes 下 ${files.length} 个文件）');
    return lines.join('\n');
  }
}

/// 解析 PROPFIND 响应中的 `<href>`，兼容任意命名空间前缀。
List<String> parsePropfind(String xml) {
  final out = <String>[];
  // WebDAV 服务端可能用 D:/d:/ns0: 等任意前缀，大小写也不统一。
  // 用不区分大小写的通用正则匹配 <任意前缀:href ...>值</任意前缀:href>。
  final re = RegExp(
    r'<[A-Za-z0-9_-]*:?href\b[^>]*>([^<]*)</[A-Za-z0-9_-]*:?href\s*>',
    caseSensitive: false,
  );
  for (final m in re.allMatches(xml)) {
    var href = m.group(1)?.trim() ?? '';
    if (href.isEmpty) continue;
    try {
      href = Uri.decodeFull(href);
    } catch (_) {}
    final name = href.replaceAll(RegExp(r'/+$'), '').split('/').last;
    if (name.isNotEmpty) out.add(name);
  }
  if (out.length > 1) out.removeAt(0);
  return out;
}
class SyncEngine {
  final LocalStore store;

  SyncEngine(this.store);

  Future<SyncResult> sync(WebdavConfig cfg) async {
    final client = WebdavClient(cfg);
    try {
      await client.ensureRemoteDirs();
      final pushed = await _push(client);
      final (pulled, conflicts) = await _pull(client);
      await _writeSnapshots(client);
      return SyncResult(
        pulled: pulled,
        pushed: pushed,
        conflicts: conflicts,
        lastSyncAt: nowIso(),
      );
    } catch (e) {
      return SyncResult(error: e.toString());
    } finally {
      client.close();
    }
  }

  /// 后台轮询只拉，开销更低。
  Future<SyncResult> pullOnly(WebdavConfig cfg) async {
    final client = WebdavClient(cfg);
    try {
      final (pulled, conflicts) = await _pull(client);
      return SyncResult(
        pulled: pulled,
        conflicts: conflicts,
        lastSyncAt: nowIso(),
      );
    } catch (e) {
      return SyncResult(error: e.toString());
    } finally {
      client.close();
    }
  }

  Future<int> _push(WebdavClient client) async {
    final lastSeq = await store.lastPushedSeq();
    final changes = await store.localChangesSince(lastSeq);
    if (changes.isEmpty) return 0;
    final maxSeq = changes.map((c) => c.seq).reduce((a, b) => a > b ? a : b);
    final now = DateTime.now().toUtc();
    final ts = '${now.year.toString().padLeft(4, '0')}'
        '${now.month.toString().padLeft(2, '0')}'
        '${now.day.toString().padLeft(2, '0')}T'
        '${now.hour.toString().padLeft(2, '0')}'
        '${now.minute.toString().padLeft(2, '0')}'
        '${now.second.toString().padLeft(2, '0')}'
        '${now.millisecond.toString().padLeft(3, '0')}';
    final dev = store.deviceId.substring(0, 8.clamp(0, store.deviceId.length));
    final file = 'changes/$dev-$ts-$maxSeq.json';
    await client.putText(file, jsonEncode(changes.map((c) => c.toJson()).toList()));
    await store.setLastPushedSeq(maxSeq);
    return changes.length;
  }

  Future<(int, int)> _pull(WebdavClient client) async {
    var files = await client.list('changes');
    files.sort();
    final seen = await store.seenFiles();
    final dev = store.deviceId.substring(0, 8.clamp(0, store.deviceId.length));
    final unseen = files.where((f) => !seen.contains(f) && !f.startsWith(dev)).toList();
    if (unseen.isEmpty) return (0, 0);

    var total = 0;
    var conflicts = 0;
    final updatedSeen = <String, String>{for (final f in seen) f: f};
    for (final name in unseen) {
      try {
        final text = await client.getText('changes/$name');
        if (text.isEmpty) {
          updatedSeen[name] = name;
          continue;
        }
        final decoded = jsonDecode(text);
        if (decoded is! List) {
          updatedSeen[name] = name;
          continue;
        }
        final changes = decoded
            .whereType<Map>()
            .map((m) => ChangeLog.fromJson(Map<String, dynamic>.from(m)))
            .toList();
        final (applied, fileConflicts) = await store.applyRemoteChanges(changes);
        total += applied;
        conflicts += fileConflicts;
      } catch (_) {
        // 单个文件失败不影响后续文件；标记已见避免反复重试
      }
      updatedSeen[name] = name;
    }
    await store.setSeenFiles(updatedSeen.values.toList());
    return (total, conflicts);
  }

  Future<void> _writeSnapshots(WebdavClient client) async {
    final tasks = await store.listTasks();
    final dirs = await store.listDirectories();
    final cats = await store.listCategories();
    final tpls = await store.listTemplates();
    final settings = await store.settings();
    await client.putText('tasks.json', jsonEncode(tasks.map((e) => e.toJson()).toList()));
    await client.putText('directories.json', jsonEncode(dirs.map((e) => e.toJson()).toList()));
    await client.putText('categories.json', jsonEncode(cats.map((e) => e.toJson()).toList()));
    await client.putText('templates.json', jsonEncode(tpls.map((e) => e.toJson()).toList()));
    await client.putText('settings.json', settings.encode(includePassword: false));
  }
}
