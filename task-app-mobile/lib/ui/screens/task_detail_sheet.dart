/// 任务详情：编辑全字段、子任务勾选、删除/恢复、模板另存。
library;

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../domain/models.dart';
import '../../state/app_state.dart';
import '../widgets/common.dart';

class TaskDetailSheet extends ConsumerStatefulWidget {
  const TaskDetailSheet({super.key, required this.taskId});

  final String taskId;

  @override
  ConsumerState<TaskDetailSheet> createState() => _TaskDetailSheetState();
}

class _TaskDetailSheetState extends ConsumerState<TaskDetailSheet> {
  late final TextEditingController _name;
  late final TextEditingController _desc;
  late Task _task;
  bool _loaded = false;

  @override
  void initState() {
    super.initState();
    _name = TextEditingController();
    _desc = TextEditingController();
  }

  @override
  void dispose() {
    _name.dispose();
    _desc.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final updated = _task.copyWith(
      name: _name.text.trim().isEmpty ? _task.name : _name.text.trim(),
      description: _desc.text.trim().isEmpty ? null : _desc.text.trim(),
    );
    await ref.read(actionsProvider).saveTask(updated);
    if (mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final tasks = ref.watch(tasksProvider).value ?? const [];
    final found = tasks.where((t) => t.id == widget.taskId).firstOrNull;
    if (found == null) {
      return const SizedBox(height: 200, child: Center(child: Text('任务不存在')));
    }
    if (!_loaded || _task.id != found.id) {
      _task = found;
      _name.text = found.name;
      _desc.text = found.description ?? '';
      _loaded = true;
    }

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
                  const Text('任务详情', style: TextStyle(fontSize: 18, fontWeight: FontWeight.w600)),
                  const Spacer(),
                  IconButton(icon: const Icon(Icons.close), onPressed: () => Navigator.pop(context)),
                ],
              ),
              TextField(controller: _name, decoration: const InputDecoration(labelText: '任务名称')),
              const SizedBox(height: 12),
              TextField(
                controller: _desc,
                decoration: const InputDecoration(labelText: '描述', alignLabelWithHint: true),
                maxLines: 4,
              ),
              const SizedBox(height: 12),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  DropdownButton<String?>(
                    value: _task.directoryId,
                    hint: const Text('目录'),
                    items: [
                      const DropdownMenuItem<String?>(value: null, child: Text('无目录')),
                      ...dirs.map((d) => DropdownMenuItem(value: d.id, child: Text(d.name))),
                    ],
                    onChanged: (v) => setState(() => _task = _task.copyWith(directoryId: v)),
                  ),
                  DropdownButton<String?>(
                    value: _task.categoryId,
                    hint: const Text('分类'),
                    items: [
                      const DropdownMenuItem<String?>(value: null, child: Text('无分类')),
                      ...cats.map((c) => DropdownMenuItem(value: c.id, child: Text(c.name))),
                    ],
                    onChanged: (v) => setState(() => _task = _task.copyWith(categoryId: v)),
                  ),
                  DropdownButton<String>(
                    value: _task.status,
                    items: ['todo', 'doing', 'done', 'expired']
                        .map((s) => DropdownMenuItem(value: s, child: Text(statusLabel(s))))
                        .toList(),
                    onChanged: (v) => setState(() => _task = _task.copyWith(status: v)),
                  ),
                  DropdownButton<String>(
                    value: _task.priority,
                    items: ['low', 'medium', 'high']
                        .map((p) => DropdownMenuItem(value: p, child: Text('优先级：${priorityLabel(p)}')))
                        .toList(),
                    onChanged: (v) => setState(() => _task = _task.copyWith(priority: v)),
                  ),
                ],
              ),
              const SizedBox(height: 8),
              Row(
                children: [
                  OutlinedButton.icon(
                    icon: const Icon(Icons.event),
                    label: Text(_task.dueDate ?? '设置到期日期'),
                    onPressed: () async {
                      final d = await showDatePicker(
                        context: context,
                        initialDate: DateTime.tryParse(_task.dueDate ?? '') ?? DateTime.now(),
                        firstDate: DateTime(2000),
                        lastDate: DateTime(2100),
                      );
                      if (d != null) {
                        setState(() => _task = _task.copyWith(
                              dueDate: '${d.year.toString().padLeft(4, '0')}-'
                                  '${d.month.toString().padLeft(2, '0')}-'
                                  '${d.day.toString().padLeft(2, '0')}',
                            ));
                      }
                    },
                  ),
                  const SizedBox(width: 8),
                  OutlinedButton.icon(
                    icon: const Icon(Icons.schedule),
                    label: Text(_task.dueTime ?? '设置时间'),
                    onPressed: () async {
                      final parts = _task.dueTime?.split(':');
                      final t = await showTimePicker(
                        context: context,
                        initialTime: TimeOfDay(
                          hour: int.tryParse(parts?.first ?? '') ?? 18,
                          minute: int.tryParse(parts?.elementAt(1) ?? '') ?? 0,
                        ),
                      );
                      if (t != null) {
                        setState(() => _task = _task.copyWith(
                              dueTime: '${t.hour.toString().padLeft(2, '0')}:'
                                  '${t.minute.toString().padLeft(2, '0')}',
                            ));
                      }
                    },
                  ),
                ],
              ),
              const SizedBox(height: 12),
              SwitchListTile(
                value: _task.remindEnabled,
                title: const Text('开启提醒'),
                subtitle: Text(_task.remindBefore == null
                    ? '提前 10 分钟（跟随全局）'
                    : '提前 ${_task.remindBefore} 分钟'),
                onChanged: (v) => setState(() => _task = _task.copyWith(remindEnabled: v)),
              ),
              ListTile(
                dense: true,
                contentPadding: EdgeInsets.zero,
                leading: const Icon(Icons.repeat),
                title: const Text('重复'),
                trailing: DropdownButton<String?>(
                  value: _task.recurrence,
                  hint: const Text('不重复'),
                  items: const [
                    DropdownMenuItem<String?>(value: null, child: Text('不重复')),
                    DropdownMenuItem<String?>(value: 'daily', child: Text('每天')),
                    DropdownMenuItem<String?>(value: 'weekly', child: Text('每周')),
                    DropdownMenuItem<String?>(value: 'monthly', child: Text('每月')),
                    DropdownMenuItem<String?>(value: 'yearly', child: Text('每年')),
                  ],
                  onChanged: (v) => setState(() => _task = _task.copyWith(recurrence: v)),
                ),
                subtitle: _task.recurrence == null
                    ? null
                    : const Text('完成后自动生成下一周期实例（需先设置到期日期）'),
              ),
              const SizedBox(height: 8),
              Text('子任务 (${_task.subtasks.length})',
                  style: Theme.of(context).textTheme.titleSmall),
              ..._task.subtasks.map((s) => CheckboxListTile(
                    value: s.done,
                    title: Text(s.name),
                    dense: true,
                    onChanged: (v) => setState(() => _task = _task.copyWith(
                          subtasks: _task.subtasks
                              .map((x) => x.id == s.id ? x.copyWith(done: v ?? false) : x)
                              .toList(),
                        )),
                  )),
              Row(
                children: [
                  Expanded(
                    child: OutlinedButton.icon(
                      icon: const Icon(Icons.copy_all_outlined),
                      label: const Text('复制任务'),
                      onPressed: () async {
                        final messenger = ScaffoldMessenger.of(context);
                        final navigator = Navigator.of(context);
                        await ref.read(actionsProvider).saveTask(duplicateTask(_task));
                        if (mounted) {
                          messenger.showSnackBar(
                              const SnackBar(content: Text('已复制任务')));
                          navigator.pop();
                        }
                      },
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: OutlinedButton.icon(
                      icon: const Icon(Icons.playlist_add),
                      label: const Text('存为模板'),
                      onPressed: () async {
                        final messenger = ScaffoldMessenger.of(context);
                        await ref.read(actionsProvider).saveTemplate(TaskTemplate(
                              name: _name.text.trim(),
                              description: _task.description,
                              directoryId: _task.directoryId,
                              categoryId: _task.categoryId,
                              priority: _task.priority,
                              remindEnabled: _task.remindEnabled,
                              remindBefore: _task.remindBefore,
                              subtasks: _task.subtasks,
                              tags: _task.tags,
                            ));
                        if (mounted) {
                          messenger.showSnackBar(
                              const SnackBar(content: Text('已保存为模板')));
                        }
                      },
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: OutlinedButton.icon(
                      icon: const Icon(Icons.delete_outline),
                      label: const Text('删除'),
                      style: OutlinedButton.styleFrom(foregroundColor: Colors.red),
                      onPressed: () async {
                        final navigator = Navigator.of(context);
                        final ok = await confirmAction(context, '删除任务', '删除后可在回收站恢复');
                        if (!ok) return;
                        await ref.read(actionsProvider).deleteTask(_task.id);
                        if (mounted) navigator.pop();
                      },
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 12),
              FilledButton(onPressed: _save, child: const Text('保存')),
            ],
          ),
        ),
      ),
    );
  }
}
