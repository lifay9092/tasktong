import 'package:flutter_test/flutter_test.dart';

import 'package:task_app_mobile/domain/models.dart';

DateTime _d(int y, int m, int day) => DateTime(y, m, day);

void main() {
  test('recurrence 字段协议 roundtrip', () {
    final task = Task.fromJson({
      'name': '交房租',
      'recurrence': 'monthly',
      'due_date': '2026-12-01',
    });
    expect(task.recurrence, 'monthly');
    final back = Task.fromJson(task.toJson());
    expect(back.recurrence, 'monthly');
    // 旧协议（无 recurrence 字段）→ null
    expect(Task.fromJson({'name': '旧任务'}).recurrence, isNull);
  });

  test('nextDueDate daily/weekly', () {
    final now = _d(2026, 12, 2);
    expect(nextDueDate('2026-12-01', 'daily', now), '2026-12-03');
    expect(nextDueDate('2026-12-01', 'weekly', now), '2026-12-08');
  });

  test('nextDueDate monthly 固定原始日 + 年末跨年', () {
    final now = _d(2026, 12, 2);
    // 1 月 31 → 2 月 28（截断）→ 3 月 31 → … → 12 月 31
    expect(nextDueDate('2026-01-31', 'monthly', now), '2026-12-31');
    // 年末跨年：12 月 1 日已过期（now=12-02）→ 推进到明年 1 月 1 日
    expect(nextDueDate('2026-11-01', 'monthly', now), '2027-01-01');
  });

  test('nextDueDate yearly + 闰年截断', () {
    final now = _d(2026, 12, 2);
    expect(nextDueDate('2026-01-31', 'yearly', now), '2027-01-31');
    // 闰年 2 月 29 → 平年 2 月 28
    expect(nextDueDate('2024-02-29', 'yearly', now), '2027-02-28');
  });

  test('nextDueDate 跳过错过的周期', () {
    // daily 已过期 5 天 → 推进到未来第一天
    expect(nextDueDate('2026-11-20', 'daily', _d(2026, 11, 25)), '2026-11-26');
    // monthly 已过期 2 个周期 → 推进到下月
    expect(nextDueDate('2026-08-10', 'monthly', _d(2026, 11, 25)), '2026-12-10');
  });

  test('nextDueDate 非法日期/未知规则返回 null', () {
    final now = _d(2026, 12, 2);
    expect(nextDueDate('not-a-date', 'daily', now), isNull);
    expect(nextDueDate('2026-12-01', 'biweekly', now), isNull);
  });

  test('nextOccurrenceTask 保留内容并重置状态/子任务', () {
    final prev = Task.fromJson({
      'id': 't1',
      'name': '交房租',
      'recurrence': 'monthly',
      'due_date': '2026-11-01',
      'due_time': '09:00',
      'remind_enabled': true,
      'remind_before': 60,
      'subtasks': [
        {'id': 's1', 'name': '转账', 'done': true},
      ],
    }).copyWith(status: 'done', completedAt: '2026-11-01T09:05:00Z');

    final next = nextOccurrenceTask(prev, _d(2026, 11, 5))!;
    expect(next.id, isNot('t1'));
    expect(next.id, isNotEmpty);
    expect(next.name, '交房租');
    expect(next.dueDate, '2026-12-01');
    expect(next.dueTime, '09:00');
    expect(next.remindBefore, 60);
    expect(next.remindEnabled, isTrue);
    expect(next.status, 'todo');
    expect(next.completedAt, isNull);
    expect(next.subtasks.length, 1);
    expect(next.subtasks.first.done, isFalse);
    expect(next.subtasks.first.id, isNot('s1'));
    expect(next.recurrence, 'monthly');
  });

  test('nextOccurrenceTask 无规则/无到期日返回 null', () {
    final now = _d(2026, 12, 2);
    expect(
        nextOccurrenceTask(const Task(name: '普通任务', dueDate: '2026-12-01'), now), isNull);
    expect(
        nextOccurrenceTask(const Task(name: '重复但无日期', recurrence: 'daily'), now), isNull);
  });
}
