/// 设置页：WebDAV 配置（密码存系统安全存储）、同步、提醒规则、主题、目录/分类/模板管理入口。
library;

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import '../../data/http_transport.dart';
import '../../data/local_store.dart';
import '../../data/sync_engine.dart';
import '../../domain/models.dart';
import '../../state/app_state.dart';
import '../widgets/common.dart';

// 密码 key 统一在 state/app_state.dart 定义

class SettingsScreen extends ConsumerStatefulWidget {
  const SettingsScreen({super.key});

  @override
  ConsumerState<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends ConsumerState<SettingsScreen> {
  static const _storage = FlutterSecureStorage(aOptions: AndroidOptions());

  final _url = TextEditingController();
  final _username = TextEditingController();
  final _password = TextEditingController();
  final _dir = TextEditingController();
  final _httpUrl = TextEditingController();
  final _httpToken = TextEditingController();
  bool _insecure = false;
  String _backend = 'webdav';
  bool _httpInsecure = false;
  bool _autoSync = true;
  int _interval = 20;
  bool _dnd = false;
  String _dndStart = '22:00';
  String _dndEnd = '08:00';
  String _theme = 'system';
  bool _loaded = false;
  List<BackupInfo> _backups = [];
  bool _backupLoading = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final settings = await ref.read(settingsProvider.future);
    final password = await _storage.read(key: webdavPasswordKey) ?? '';
    final token = await _storage.read(key: httpTokenKey) ?? '';
    if (!mounted) return;
    setState(() {
      _backend = settings.sync.backend;
      _url.text = settings.webdav.url;
      _username.text = settings.webdav.username;
      _password.text = password;
      _httpToken.text = token;
      _dir.text = settings.webdav.dir;
      _insecure = settings.webdav.insecure;
      _httpUrl.text = settings.http.baseUrl;
      _httpInsecure = settings.http.insecure;
      _autoSync = settings.sync.mode == 'auto';
      _interval = settings.sync.pollIntervalSec;
      _dnd = settings.reminder.dndEnabled;
      _dndStart = settings.reminder.dndStart;
      _dndEnd = settings.reminder.dndEnd;
      _theme = settings.theme;
      _loaded = true;
    });
  }

  @override
  void dispose() {
    _url.dispose();
    _username.dispose();
    _password.dispose();
    _dir.dispose();
    _httpUrl.dispose();
    _httpToken.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final settings = await ref.read(settingsProvider.future);
    final updated = settings.copyWith(
      webdav: WebdavConfig(
        url: _url.text.trim(),
        username: _username.text.trim(),
        password: '', // 密码不写入数据库/快照
        dir: _dir.text.trim(),
        insecure: _insecure,
      ),
      sync: SyncSettings(
        mode: _autoSync ? 'auto' : 'manual',
        pollIntervalSec: _interval,
        backend: _backend,
      ),
      http: HttpSettings(
        baseUrl: _httpUrl.text.trim(),
        insecure: _httpInsecure,
      ),
      reminder: ReminderSettings(
        offsets: settings.reminder.offsets,
        defaultEnabled: settings.reminder.defaultEnabled,
        dndEnabled: _dnd,
        dndStart: _dndStart,
        dndEnd: _dndEnd,
      ),
      theme: _theme,
    );
    await ref.read(actionsProvider).saveSettings(updated);
    await _storage.write(key: webdavPasswordKey, value: _password.text);
    await _storage.write(key: httpTokenKey, value: _httpToken.text);
    if (!mounted) return;
    final navigator = Navigator.of(context);
    navigator.pop();
    await ref.read(syncControllerProvider.notifier).startPolling();
  }

  Future<void> _test() async {
    final messenger = ScaffoldMessenger.of(context);
    final cfg = WebdavConfig(
      url: _url.text.trim(),
      username: _username.text.trim(),
      password: _password.text,
      dir: _dir.text.trim(),
      insecure: _insecure,
    );
    try {
      final report = await _testConnection(cfg);
      messenger.showSnackBar(SnackBar(content: Text(report)));
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text('连接失败：$e')));
    }
  }

  /// 测试 HTTP 单权威源连接（health + token 验证）。
  Future<void> _testHttp() async {
    final messenger = ScaffoldMessenger.of(context);
    if (_httpUrl.text.trim().isEmpty || _httpToken.text.isEmpty) {
      messenger.showSnackBar(const SnackBar(content: Text('请填写服务地址和 token')));
      return;
    }
    final transport = HttpSyncTransport(_refStore(), HttpSyncConfig(
      baseUrl: _httpUrl.text.trim(),
      token: _httpToken.text,
      insecure: _httpInsecure,
    ));
    try {
      final health = await transport.checkConnection();
      messenger.showSnackBar(SnackBar(
        content: Text('连接成功 ✔ 服务端 rev=${health['rev'] ?? '?'}'),
      ));
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text('连接失败：$e')));
    } finally {
      transport.close();
    }
  }

  /// 首次接入：从服务端全量快照覆盖本地缓存。
  Future<void> _bootstrapHttp() async {
    final messenger = ScaffoldMessenger.of(context);
    if (_httpUrl.text.trim().isEmpty || _httpToken.text.isEmpty) {
      messenger.showSnackBar(const SnackBar(content: Text('请填写服务地址和 token')));
      return;
    }
    final transport = HttpSyncTransport(_refStore(), HttpSyncConfig(
      baseUrl: _httpUrl.text.trim(),
      token: _httpToken.text,
      insecure: _httpInsecure,
    ));
    try {
      final n = await transport.bootstrap();
      if (mounted) {
        ref.read(dataVersionProvider.notifier).state++;
        messenger.showSnackBar(SnackBar(content: Text('已拉取全量快照：$n 条实体')));
      }
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text('拉取失败：$e')));
    } finally {
      transport.close();
    }
  }

  /// 从 WebDAV legacy 迁移：把本地缓存全量导入服务端。
  Future<void> _importToServer() async {
    final messenger = ScaffoldMessenger.of(context);
    if (_httpUrl.text.trim().isEmpty || _httpToken.text.isEmpty) {
      messenger.showSnackBar(const SnackBar(content: Text('请填写服务地址和 token')));
      return;
    }
    final transport = HttpSyncTransport(_refStore(), HttpSyncConfig(
      baseUrl: _httpUrl.text.trim(), token: _httpToken.text, insecure: _httpInsecure));
    try {
      final n = await transport.importLocalData();
      if (mounted) messenger.showSnackBar(SnackBar(content: Text('已导入 $n 条实体到服务端')));
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text('导入失败：$e')));
    } finally {
      transport.close();
    }
  }

  LocalStore _refStore() => ref.read(storeProvider);

  /// 构造已配置的 HTTP transport；未配置时提示并返回 null。
  HttpSyncTransport? _httpTransportOrNull() {
    if (_httpUrl.text.trim().isEmpty || _httpToken.text.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('请填写服务地址和 token')));
      return null;
    }
    return HttpSyncTransport(_refStore(), HttpSyncConfig(
      baseUrl: _httpUrl.text.trim(),
      token: _httpToken.text,
      insecure: _httpInsecure,
    ));
  }

  Future<void> _refreshBackups() async {
    final transport = _httpTransportOrNull();
    if (transport == null) return;
    setState(() => _backupLoading = true);
    try {
      final list = await transport.listBackups();
      if (mounted) setState(() => _backups = list);
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('加载备份失败：$e')));
      }
    } finally {
      transport.close();
      if (mounted) setState(() => _backupLoading = false);
    }
  }

  Future<void> _createBackup() async {
    final transport = _httpTransportOrNull();
    if (transport == null) return;
    try {
      final info = await transport.createBackup();
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('已备份：${info.name}')));
      }
      await _refreshBackups();
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('备份失败：$e')));
      }
    } finally {
      transport.close();
    }
  }

  Future<void> _deleteBackup(String name) async {
    final ok = await confirmAction(context, '删除备份', '确定删除 $name？此操作不可恢复。');
    if (!ok) return;
    final transport = _httpTransportOrNull();
    if (transport == null) return;
    try {
      await transport.deleteBackup(name);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('已删除：$name')));
      }
      await _refreshBackups();
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('删除失败：$e')));
      }
    } finally {
      transport.close();
    }
  }

  Future<String> _testConnection(WebdavConfig cfg) async {
    // 直接实例化客户端做连接测试，不写本地库
    final client = WebdavClient(cfg);
    try {
      return await client.testConnection();
    } finally {
      client.close();
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!_loaded) {
      return Scaffold(
          appBar: AppBar(title: const Text('设置')),
          body: const Center(child: CircularProgressIndicator()));
    }
    return Scaffold(
      appBar: AppBar(title: const Text('设置')),
      body: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          Text('同步后端', style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: 8),
          SegmentedButton<String>(
            segments: const [
              ButtonSegment(value: 'http', label: Text('任务通云'), icon: Icon(Icons.cloud_outlined)),
              ButtonSegment(value: 'webdav', label: Text('WebDAV(旧)'), icon: Icon(Icons.folder_outlined)),
            ],
            selected: {_backend},
            onSelectionChanged: (v) => setState(() => _backend = v.first),
          ),
          const SizedBox(height: 8),
          Text('单权威源：所有端共享同一个服务端数据库，本地仅作缓存（推荐）',
              style: Theme.of(context).textTheme.bodySmall),
          if (_backend == 'http') ...[
            const Divider(),
            TextField(
              controller: _httpUrl,
              decoration: const InputDecoration(
                labelText: '服务地址',
                hintText: 'https://your.domain:8787/',
                border: OutlineInputBorder(),
              ),
            ),
            const SizedBox(height: 10),
            TextField(
              controller: _httpToken,
              obscureText: true,
              decoration: const InputDecoration(
                labelText: 'API Token（存系统安全存储）',
                border: OutlineInputBorder(),
              ),
            ),
            SwitchListTile(
              value: _httpInsecure,
              title: const Text('跳过 TLS 证书校验'),
              subtitle: const Text('自签证书且未内置 CA 时开启'),
              onChanged: (v) => setState(() => _httpInsecure = v),
            ),
            Row(
              children: [
                OutlinedButton.icon(
                  onPressed: _testHttp,
                  icon: const Icon(Icons.network_check),
                  label: const Text('测试连接'),
                ),
                const SizedBox(width: 8),
                OutlinedButton.icon(
                  onPressed: _bootstrapHttp,
                  icon: const Icon(Icons.download),
                  label: const Text('拉取全量'),
                ),
                OutlinedButton.icon(
                  onPressed: _importToServer,
                  icon: const Icon(Icons.upload),
                  label: const Text('上传本地'),
                ),
              ],
            ),
            const SizedBox(height: 6),
            Text('首次接入点「拉取全量」从服务端重建本地缓存；日常同步会自动增量推拉。',
                style: Theme.of(context).textTheme.bodySmall),
            const SizedBox(height: 16),
            Text('备份管理（服务端）',
                style: Theme.of(context).textTheme.titleMedium),
            const SizedBox(height: 6),
            Text('服务端每天自动备份一次，仅保留最近 30 天。',
                style: Theme.of(context).textTheme.bodySmall),
            const SizedBox(height: 8),
            Row(
              children: [
                OutlinedButton.icon(
                  onPressed: _backupLoading ? null : _refreshBackups,
                  icon: const Icon(Icons.refresh),
                  label: const Text('刷新列表'),
                ),
                const SizedBox(width: 8),
                OutlinedButton.icon(
                  onPressed: _backupLoading ? null : _createBackup,
                  icon: const Icon(Icons.backup),
                  label: const Text('立即备份'),
                ),
              ],
            ),
            if (_backupLoading)
              const Padding(
                padding: EdgeInsets.symmetric(vertical: 12),
                child: Center(child: CircularProgressIndicator()),
              )
            else if (_backups.isEmpty)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 8),
                child: Text('暂无备份（点「刷新列表」查看）',
                    style: Theme.of(context).textTheme.bodySmall),
              )
            else
              ..._backups.map((b) => Card(
                    child: ListTile(
                      leading: const Icon(Icons.storage_outlined),
                      title: Text(b.name,
                          style: const TextStyle(fontFamily: 'monospace')),
                      subtitle: Text('${(b.size / 1024).toStringAsFixed(1)} KB · '
                          '${b.createdAt.length >= 19 ? b.createdAt.substring(0, 19).replaceAll('T', ' ') : b.createdAt}'),
                      trailing: IconButton(
                        icon: const Icon(Icons.delete_outline, color: Colors.red),
                        tooltip: '删除备份',
                        onPressed: _backupLoading ? null : () => _deleteBackup(b.name),
                      ),
                    ),
                  )),
          ],
          const Divider(height: 32),
          Text('WebDAV（legacy，仅当上方选择 WebDAV 时生效）',
              style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: 8),
          TextField(
            controller: _url,
            decoration: const InputDecoration(
              labelText: '服务器地址',
              hintText: 'https://dav.example.com/remote.php/dav/files/user/',
              border: OutlineInputBorder(),
            ),
          ),
          const SizedBox(height: 10),
          TextField(
            controller: _username,
            decoration: const InputDecoration(
                labelText: '用户名', border: OutlineInputBorder()),
          ),
          const SizedBox(height: 10),
          TextField(
            controller: _password,
            obscureText: true,
            decoration: const InputDecoration(
                labelText: '密码（存系统安全存储）', border: OutlineInputBorder()),
          ),
          const SizedBox(height: 10),
          TextField(
            controller: _dir,
            decoration: const InputDecoration(
              labelText: '数据目录（可选）',
              hintText: 'task-app',
              border: OutlineInputBorder(),
            ),
          ),
          SwitchListTile(
            value: _insecure,
            title: const Text('跳过 TLS 证书校验'),
            subtitle: const Text('局域网自签名证书时开启'),
            onChanged: (v) => setState(() => _insecure = v),
          ),
          OutlinedButton.icon(
            onPressed: _test,
            icon: const Icon(Icons.network_check),
            label: const Text('测试连接'),
          ),
          const Divider(height: 32),
          Text('同步', style: Theme.of(context).textTheme.titleMedium),
          SwitchListTile(
            value: _autoSync,
            title: const Text('自动同步（后台轮询）'),
            onChanged: (v) => setState(() => _autoSync = v),
          ),
          ListTile(
            title: const Text('轮询间隔'),
            trailing: DropdownButton<int>(
              value: _interval,
              items: [10, 20, 30, 60, 120]
                  .map((s) => DropdownMenuItem(value: s, child: Text('$s 秒')))
                  .toList(),
              onChanged: (v) => setState(() => _interval = v ?? 20),
            ),
          ),
          const Divider(height: 32),
          Text('提醒', style: Theme.of(context).textTheme.titleMedium),
          ListTile(
            leading: const Icon(Icons.alarm_on),
            title: const Text('允许设置闹钟与提醒'),
            subtitle: const Text('授权后提醒可准点触发；未授权也会尽量延迟提醒'),
            onTap: () async {
              final messenger = ScaffoldMessenger.of(context);
              final ok = await ref
                  .read(notificationServiceProvider)
                  .requestExactAlarmsManually();
              if (!mounted) return;
              messenger.showSnackBar(SnackBar(
                  content: Text(ok ? '精确闹钟权限已开启' : '未获得精确闹钟权限，将使用普通提醒')));
            },
          ),
          SwitchListTile(
            value: _dnd,
            title: const Text('免打扰时段'),
            onChanged: (v) => setState(() => _dnd = v),
          ),
          ListTile(
            title: const Text('开始 / 结束'),
            trailing: Text('$_dndStart — $_dndEnd'),
            onTap: () async {
              final ctx = context;
              final start = await showTimePicker(
                context: ctx,
                initialTime: _parseTime(_dndStart),
              );
              if (start == null) return;
              final end = await showTimePicker(
                // ignore: use_build_context_synchronously
                context: ctx,
                initialTime: _parseTime(_dndEnd),
              );
              if (end == null) return;
              if (mounted) {
                setState(() {
                  _dndStart = _fmt(start);
                  _dndEnd = _fmt(end);
                });
              }
            },
          ),
          const Divider(height: 32),
          Text('外观', style: Theme.of(context).textTheme.titleMedium),
          ListTile(
            title: const Text('主题'),
            trailing: DropdownButton<String>(
              value: _theme,
              items: const [
                DropdownMenuItem(value: 'light', child: Text('浅色')),
                DropdownMenuItem(value: 'dark', child: Text('深色')),
                DropdownMenuItem(value: 'system', child: Text('跟随系统')),
              ],
              onChanged: (v) => setState(() => _theme = v ?? 'system'),
            ),
          ),
          const Divider(height: 32),
          ListTile(
            leading: const Icon(Icons.folder_outlined),
            title: const Text('目录管理'),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => Navigator.pushNamed(context, '/directories'),
          ),
          ListTile(
            leading: const Icon(Icons.category_outlined),
            title: const Text('分类管理'),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => Navigator.pushNamed(context, '/categories'),
          ),
          ListTile(
            leading: const Icon(Icons.description_outlined),
            title: const Text('模板管理'),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => Navigator.pushNamed(context, '/templates'),
          ),
          ListTile(
            leading: const Icon(Icons.gavel_outlined),
            title: const Text('冲突处理'),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => Navigator.pushNamed(context, '/conflicts'),
          ),
          const SizedBox(height: 24),
          FilledButton(onPressed: _save, child: const Text('保存设置')),
        ],
      ),
    );
  }

  TimeOfDay _parseTime(String s) {
    final parts = s.split(':');
    return TimeOfDay(
        hour: int.tryParse(parts.first) ?? 22,
        minute: int.tryParse(parts.elementAt(1)) ?? 0);
  }

  String _fmt(TimeOfDay t) =>
      '${t.hour.toString().padLeft(2, '0')}:${t.minute.toString().padLeft(2, '0')}';
}
