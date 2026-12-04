import 'package:flutter_test/flutter_test.dart';

import 'package:task_app_mobile/domain/models.dart';

void main() {
  test('duplicateTask 保留内容/到期/重复规则，重置身份与完成状态', () {
    final original = Task(
      id: 'original-id',
      name: '周报',
      description: '整理本周数据',
      directoryId: 'dir-1',
      categoryId: 'cat-1',
      priority: 'high',
      dueDate: '2026-12-04',
      dueTime: '09:30',
      remindEnabled: true,
      remindBefore: 10,
      recurrence: 'weekly',
      tags: const ['工作'],
      status: 'done',
      completedAt: '2026-12-04T01:00:00Z',
      createdAt: '2026-11-01T00:00:00Z',
      updatedAt: '2026-12-04T01:00:00Z',
      subtasks: [
        Subtask(id: 'sub-1', name: '收集数据', done: true, sortOrder: 0),
        Subtask(id: 'sub-2', name: '写结论', done: false, sortOrder: 1, taskId: 'ref-1'),
      ],
    );

    final copy = duplicateTask(original);

    // 内容原样保留
    expect(copy.name, original.name);
    expect(copy.description, original.description);
    expect(copy.directoryId, original.directoryId);
    expect(copy.categoryId, original.categoryId);
    expect(copy.priority, original.priority);
    expect(copy.dueDate, '2026-12-04');
    expect(copy.dueTime, '09:30');
    expect(copy.remindEnabled, isTrue);
    expect(copy.remindBefore, 10);
    expect(copy.recurrence, 'weekly');
    expect(copy.tags, ['工作']);

    // 身份与完成状态重置
    expect(copy.id, isNot(original.id));
    expect(copy.id, isNotEmpty);
    expect(copy.status, 'todo');
    expect(copy.completedAt, isNull);
    expect(copy.createdAt, isEmpty);
    expect(copy.updatedAt, isEmpty);
    expect(copy.deleted, isFalse);

    // 子任务新建 id、未完成，但保留关联引用
    expect(copy.subtasks, hasLength(2));
    expect(copy.subtasks.map((s) => s.id), isNot(contains('sub-1')));
    expect(copy.subtasks.map((s) => s.id), isNot(contains('sub-2')));
    expect(copy.subtasks.first.id, isNot(copy.subtasks.last.id));
    expect(copy.subtasks.every((s) => !s.done), isTrue);
    expect(copy.subtasks.last.taskId, 'ref-1');

    // 原任务不被修改
    expect(original.id, 'original-id');
    expect(original.status, 'done');
    expect(original.subtasks.first.done, isTrue);
  });
}
