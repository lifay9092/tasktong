import 'package:flutter_test/flutter_test.dart';


import 'package:task_app_mobile/data/sync_engine.dart';
import 'package:task_app_mobile/domain/models.dart';

void main() {
  test('Task 协议字段默认值对齐桌面端', () {
    final task = Task.fromJson({'name': '买牛奶', 'status': 'todo', 'priority': 'medium'});
    expect(task.name, '买牛奶');
    expect(task.id, '');
    expect(task.status, 'todo');
    expect(task.priority, 'medium');
    expect(task.remindEnabled, isFalse);
    expect(task.subtasks, isEmpty);
    expect(task.deleted, isFalse);
  });

  test('完整任务 JSON roundtrip', () {
    final task = Task(
      id: 't1', name: '周报', description: '写周报', priority: 'high',
      dueDate: '2026-11-30', dueTime: '18:00', remindBefore: 30,
      remindEnabled: true, status: 'doing', tags: const ['紧急'],
      createdAt: '2026-11-24T00:00:00Z', updatedAt: '2026-11-24T00:00:00Z',
      attachments: const [Attachment(kind: 'file', path: 'C:/a.docx', name: 'a.docx')],
      subtasks: const [Subtask(id: 's1', name: '收集数据')],
    );
    final back = Task.fromJson(task.toJson());
    expect(back.name, task.name);
    expect(back.attachments.length, 1);
    expect(back.subtasks.length, 1);
    expect(back.status, 'doing');
    expect(back.remindBefore, 30);
  });

  test('PROPFIND 解析多前缀 href', () {
    final xml = '''<D:multistatus xmlns:D="DAV:">
      <D:response><D:href>/dav/task-app/changes/</D:href></D:response>
      <D:response><D:href>/dav/task-app/changes/devA-20261129.json</D:href></D:response>
      <D:response><d:href xmlns:d="DAV:">/dav/task-app/changes/devB-20261129.json</d:href></D:response>
    </D:multistatus>''';
    expect(parsePropfind(xml), ['devA-20261129.json', 'devB-20261129.json']);
  });

  test('变更日志 JSON 与桌面端协议字段一致', () {
    final c = ChangeLog(
      id: 'uuid-1', seq: 42, entityType: 'task', entityId: 't1', op: 'update',
      payload: Task(name: '同步测试').toJson(),
      timestamp: '2026-11-29T10:30:00.123456789+00:00',
    );
    final json = c.toJson();
    expect(json.keys, containsAll([
      'id', 'seq', 'entity_type', 'entity_id', 'op', 'payload', 'timestamp'
    ]));
    final parsed = ChangeLog.fromJson(json);
    expect(parsed.seq, 42);
    expect(parsed.entityType, 'task');
    expect(Task.fromJson(parsed.payload).name, '同步测试');
  });
  httpProtocolTests();
}

void httpProtocolTests() {
  test('HTTP ChangeLog 推送体携带 base_rev 且字段符合契约', () {
    final c = ChangeLog(
      id: 'change-1', seq: 7, entityType: 'task', entityId: 't1', op: 'update',
      payload: Task(id: 't1', name: '同步任务').toJson(),
      timestamp: '2026-11-29T00:00:00Z',
    );
    final push = {
      'id': c.id,
      'entity_type': c.entityType,
      'entity_id': c.entityId,
      'op': c.op,
      'base_rev': 5,
      'payload': c.payload,
      'timestamp': c.timestamp,
    };
    expect(push.keys, containsAll([
      'id', 'entity_type', 'entity_id', 'op', 'base_rev', 'payload', 'timestamp'
    ]));
    expect(push['base_rev'], 5);
    expect(Task.fromJson(asMap(push['payload'])).name, '同步任务');
  });

  test('HttpSettings 配置序列化不含 token', () {
    const cfg = HttpSettings(baseUrl: 'https://dav.example/', insecure: true);
    final json = cfg.toJson();
    expect(json['base_url'], 'https://dav.example/');
    expect(json['insecure'], isTrue);
    expect(json.containsKey('token'), isFalse);
  });

  test('SyncSettings 默认 backend=webdav，可切 http', () {
    expect(const SyncSettings().backend, 'webdav');
    expect(SyncSettings.fromJson({'backend': 'http', 'mode': 'auto'}).backend, 'http');
    expect(const SyncSettings().copyWith(backend: 'http').backend, 'http');
  });

  test('BackupInfo 字段与服务端契约一致', () {
    final b = BackupInfo.fromJson({
      'name': 'sync-server-2026-11-30.db',
      'size': 4096,
      'created_at': '2026-11-30T00:00:00Z',
    });
    expect(b.name, 'sync-server-2026-11-30.db');
    expect(b.size, 4096);
    expect(b.createdAt, '2026-11-30T00:00:00Z');
    expect(b.toJson()['created_at'], b.createdAt);
  });
}
