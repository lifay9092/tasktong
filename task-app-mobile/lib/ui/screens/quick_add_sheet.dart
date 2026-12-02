/// 快速录入：默认只有任务名，回车即建；展开后支持目录/分类/优先级/到期/提醒。
library;

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../domain/models.dart';
import '../../state/app_state.dart';
import '../widgets/common.dart';

class QuickAddSheet extends ConsumerStatefulWidget {
  const QuickAddSheet({super.key});

  @override
  ConsumerState<QuickAddSheet> createState() => _QuickAddSheetState();
}

class _QuickAddSheetState extends ConsumerState<QuickAddSheet> {
  final _name = TextEditingController();
  final _desc = TextEditingController();
  bool _expanded = false;
  String? _directoryId;
  String? _categoryId;
  String _priority = 'medium';
  DateTime? _dueDate;
  TimeOfDay? _dueTime;
  int? _remindBefore;
  bool _remindEnabled = false;
  String? _recurrence;

  @override
  void dispose() {
    _name.dispose();
    _desc.dispose();
    super.dispose();
  }

  Future<void> _submit({bool close = true}) async {
    final name = _name.text.trim();
    if (name.isEmpty) return;
    final date = _dueDate == null
        ? null
        : '${_dueDate!.year.toString().padLeft(4, '0')}-'
            '${_dueDate!.month.toString().padLeft(2, '0')}-'
            '${_dueDate!.day.toString().padLeft(2, '0')}';
    final time = _dueTime == null
        ? null
        : '${_dueTime!.hour.toString().padLeft(2, '0')}:'
            '${_dueTime!.minute.toString().padLeft(2, '0')}';
    await ref.read(actionsProvider).saveTask(Task(
          name: name,
          description: _desc.text.trim().isEmpty ? null : _desc.text.trim(),
          directoryId: _directoryId,
          categoryId: _categoryId,
          priority: _priority,
          dueDate: date,
          dueTime: time,
          remindEnabled: _remindEnabled,
          remindBefore: _remindBefore,
          recurrence: _recurrence,
        ));
    _name.clear();
    _desc.clear();
    setState(() {
      _dueDate = null;
      _dueTime = null;
      _recurrence = null;
    });
    if (close && mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final dirs = ref.watch(directoriesProvider).value ?? const [];
    final cats = ref.watch(categoriesProvider).value ?? const [];
    final bottom = MediaQuery.viewInsetsOf(context).bottom;

    return Padding(
      padding: EdgeInsets.only(bottom: bottom),
      child: SingleChildScrollView(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(20, 20, 20, 28),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  const Icon(Icons.add_task, size: 22),
                  const SizedBox(width: 8),
                  const Text('快速录入', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w600)),
                  const Spacer(),
                  IconButton(
                    icon: const Icon(Icons.close),
                    onPressed: () => Navigator.pop(context),
                  ),
                ],
              ),
              TextField(
                controller: _name,
                autofocus: true,
                decoration: const InputDecoration(
                  hintText: '任务名称，回车即可创建',
                  border: OutlineInputBorder(),
                ),
                onSubmitted: (_) => _submit(),
              ),
              const SizedBox(height: 8),
              Row(
                children: [
                  TextButton.icon(
                    onPressed: () => setState(() => _expanded = !_expanded),
                    icon: Icon(_expanded ? Icons.expand_less : Icons.expand_more),
                    label: Text(_expanded ? '收起' : '更多选项'),
                  ),
                  const Spacer(),
                  FilledButton(onPressed: () => _submit(), child: const Text('创建')),
                ],
              ),
              if (_expanded) ...[
                const SizedBox(height: 8),
                TextField(
                  controller: _desc,
                  decoration: const InputDecoration(
                    labelText: '描述',
                    border: OutlineInputBorder(),
                  ),
                  maxLines: 2,
                ),
                const SizedBox(height: 12),
                Wrap(
                  spacing: 8,
                  children: [
                    DropdownButton<String?>(
                      value: _directoryId,
                      hint: const Text('目录'),
                      items: [
                        const DropdownMenuItem<String?>(value: null, child: Text('无目录')),
                        ...dirs.map((d) => DropdownMenuItem(value: d.id, child: Text(d.name))),
                      ],
                      onChanged: (v) => setState(() => _directoryId = v),
                    ),
                    DropdownButton<String?>(
                      value: _categoryId,
                      hint: const Text('分类'),
                      items: [
                        const DropdownMenuItem<String?>(value: null, child: Text('无分类')),
                        ...cats.map((c) =>
                            DropdownMenuItem(value: c.id, child: Text(c.name))),
                      ],
                      onChanged: (v) => setState(() => _categoryId = v),
                    ),
                    DropdownButton<String>(
                      value: _priority,
                      items: ['low', 'medium', 'high']
                          .map((p) => DropdownMenuItem(
                              value: p, child: Text(priorityLabel(p))))
                          .toList(),
                      onChanged: (v) => setState(() => _priority = v ?? 'medium'),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  children: [
                    OutlinedButton.icon(
                      onPressed: () async {
                        final d = await showDatePicker(
                          context: context,
                          initialDate: _dueDate ?? DateTime.now(),
                          firstDate: DateTime(2000),
                          lastDate: DateTime(2100),
                        );
                        if (d != null) setState(() => _dueDate = d);
                      },
                      icon: const Icon(Icons.event),
                      label: Text(_dueDate == null
                          ? '到期日期'
                          : '${_dueDate!.month}/${_dueDate!.day}'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      onPressed: () async {
                        final t = await showTimePicker(
                          context: context,
                          initialTime: _dueTime ?? const TimeOfDay(hour: 18, minute: 0),
                        );
                        if (t != null) setState(() => _dueTime = t);
                      },
                      icon: const Icon(Icons.schedule),
                      label: Text(_dueTime == null
                          ? '到期时间'
                          : '${_dueTime!.hour.toString().padLeft(2, '0')}:'
                              '${_dueTime!.minute.toString().padLeft(2, '0')}'),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  children: [
                    Checkbox(
                      value: _remindEnabled,
                      onChanged: (v) => setState(() => _remindEnabled = v ?? false),
                    ),
                    const Text('提醒'),
                    const SizedBox(width: 12),
                    DropdownButton<int?>(
                      value: _remindBefore,
                      hint: const Text('默认提前 10 分钟'),
                      items: const [
                        DropdownMenuItem(value: null, child: Text('跟随全局')),
                        DropdownMenuItem(value: 10, child: Text('提前 10 分钟')),
                        DropdownMenuItem(value: 60, child: Text('提前 1 小时')),
                        DropdownMenuItem(value: 1440, child: Text('提前 1 天')),
                      ],
                      onChanged: (v) => setState(() => _remindBefore = v),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  children: [
                    const Icon(Icons.repeat, size: 20),
                    const SizedBox(width: 8),
                    const Text('重复'),
                    const SizedBox(width: 12),
                    DropdownButton<String?>(
                      value: _recurrence,
                      hint: const Text('不重复'),
                      items: const [
                        DropdownMenuItem(value: null, child: Text('不重复')),
                        DropdownMenuItem(value: 'daily', child: Text('每天')),
                        DropdownMenuItem(value: 'weekly', child: Text('每周')),
                        DropdownMenuItem(value: 'monthly', child: Text('每月')),
                        DropdownMenuItem(value: 'yearly', child: Text('每年')),
                      ],
                      onChanged: (v) => setState(() => _recurrence = v),
                    ),
                    if (_dueDate == null && _recurrence != null) ...[
                      const SizedBox(width: 8),
                      const Flexible(
                        child: Text('需先设到期日期才会滚动',
                            style: TextStyle(fontSize: 11, color: Colors.grey)),
                      ),
                    ],
                  ],
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
