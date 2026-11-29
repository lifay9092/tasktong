/// 通知中心、回收站、冲突处理、目录/分类/模板管理。
library;

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../domain/models.dart';
import '../../state/app_state.dart';
import '../widgets/common.dart';

class NotificationsScreen extends ConsumerWidget {
  const NotificationsScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final items = ref.watch(notificationsProvider).value ?? const [];
    return Scaffold(
      appBar: AppBar(
        title: const Text('通知中心'),
        actions: [
          TextButton(
            onPressed: () => ref.read(actionsProvider).markAllRead(),
            child: const Text('全部已读'),
          ),
          IconButton(
            icon: const Icon(Icons.delete_sweep_outlined),
            onPressed: () => ref.read(actionsProvider).clearNotifications(),
          ),
        ],
      ),
      body: items.isEmpty
          ? const EmptyState(icon: Icons.notifications_none, title: '暂无通知')
          : ListView.separated(
              itemCount: items.length,
              separatorBuilder: (_, _) => const Divider(height: 1),
              itemBuilder: (_, i) {
                final n = items[i];
                return ListTile(
                  leading: Icon(
                    n.kind == 'due' ? Icons.alarm : Icons.schedule,
                    color: n.read ? Colors.grey : Colors.orange,
                  ),
                  title: Text(n.title,
                      style: TextStyle(fontWeight: n.read ? FontWeight.normal : FontWeight.bold)),
                  subtitle: Text('${n.body}\n${n.createdAt}'),
                  isThreeLine: true,
                  onTap: () {
                    ref.read(actionsProvider).markRead([n.id]);
                    Navigator.pushNamed(context, '/task', arguments: n.taskId);
                  },
                );
              },
            ),
    );
  }
}

class TrashScreen extends ConsumerWidget {
  const TrashScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final items = ref.watch(deletedTasksProvider).value ?? const [];
    return Scaffold(
      appBar: AppBar(
        title: const Text('回收站'),
        actions: [
          TextButton(
            onPressed: () async {
              final ok = await confirmAction(context, '清空回收站', '将彻底删除所有已回收任务');
              if (ok) ref.read(actionsProvider).emptyTrash();
            },
            child: const Text('清空'),
          ),
        ],
      ),
      body: items.isEmpty
          ? const EmptyState(icon: Icons.delete_outline, title: '回收站为空')
          : ListView.builder(
              itemCount: items.length,
              itemBuilder: (_, i) {
                final t = items[i];
                return ListTile(
                  title: Text(t.name),
                  subtitle: Text('删除于 ${t.updatedAt}'),
                  trailing: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      IconButton(
                        icon: const Icon(Icons.restore),
                        tooltip: '恢复',
                        onPressed: () => ref.read(actionsProvider).restoreTask(t.id),
                      ),
                      IconButton(
                        icon: const Icon(Icons.delete_forever_outlined),
                        tooltip: '彻底删除',
                        onPressed: () async {
                          final ok = await confirmAction(context, '彻底删除', '此操作不可恢复');
                          if (ok) ref.read(actionsProvider).purgeTask(t.id);
                        },
                      ),
                    ],
                  ),
                );
              },
            ),
    );
  }
}

class ConflictsScreen extends ConsumerWidget {
  const ConflictsScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final items = ref.watch(conflictsProvider).value ?? const [];
    if (items.isEmpty) {
      return Scaffold(
        appBar: AppBar(title: const Text('冲突处理')),
        body: const EmptyState(icon: Icons.gavel_outlined, title: '暂无冲突'),
      );
    }
    return Scaffold(
      appBar: AppBar(title: Text('冲突处理 (${items.length})')),
      body: ListView.builder(
        itemCount: items.length,
        itemBuilder: (_, i) {
          final c = items[i];
          final local = Task.fromJson(c.local);
          final remote = Task.fromJson(c.remote);
          return Card(
            margin: const EdgeInsets.all(12),
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(remote.name, style: Theme.of(context).textTheme.titleMedium),
                  const SizedBox(height: 4),
                  Text('检测时间：${c.detectedAt}',
                      style: Theme.of(context).textTheme.bodySmall),
                  const SizedBox(height: 8),
                  Text('本地版本：${local.name} / ${local.status} / ${local.description ?? '无描述'}'),
                  Text('云端版本：${remote.name} / ${remote.status} / ${remote.description ?? '无描述'}'),
                  const SizedBox(height: 12),
                  Row(
                    children: [
                      TextButton(
                        onPressed: () => ref.read(actionsProvider).resolveConflict(c.id, 'local', null),
                        child: const Text('保留本地'),
                      ),
                      TextButton(
                        onPressed: () => ref.read(actionsProvider).resolveConflict(c.id, 'remote', null),
                        child: const Text('保留云端'),
                      ),
                      TextButton(
                        onPressed: () => ref.read(actionsProvider)
                            .resolveConflict(c.id, 'merged', remote.copyWith(
                                description: '${remote.description ?? ''}\n${local.description ?? ''}'.trim())),
                        child: const Text('合并描述'),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          );
        },
      ),
    );
  }
}

class DirectoryManageScreen extends ConsumerWidget {
  const DirectoryManageScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final dirs = ref.watch(directoriesProvider).value ?? const [];
    return Scaffold(
      appBar: AppBar(title: const Text('目录管理')),
      floatingActionButton: FloatingActionButton(
        child: const Icon(Icons.add),
        onPressed: () => _edit(context, ref, null),
      ),
      body: ListView.builder(
        itemCount: dirs.length,
        itemBuilder: (_, i) {
          final d = dirs[i];
          return ListTile(
            leading: Icon(Icons.folder_outlined,
                color: parseColor(d.color, fallback: Colors.blueGrey)),
            title: Text(d.name),
            subtitle: Text(d.parentId == null ? '根目录' : '父目录: ${d.parentId}'),
            trailing: IconButton(
              icon: const Icon(Icons.edit_outlined),
              onPressed: () => _edit(context, ref, d),
            ),
          );
        },
      ),
    );
  }

  Future<void> _edit(BuildContext context, WidgetRef ref, Directory? dir) async {
    final name = TextEditingController(text: dir?.name ?? '');
    final color = TextEditingController(text: dir?.color ?? '#4F8EF7');
    final navigator = Navigator.of(context);
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(dir == null ? '新建目录' : '编辑目录'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(controller: name, decoration: const InputDecoration(labelText: '名称')),
            TextField(controller: color, decoration: const InputDecoration(labelText: '颜色 (#RRGGBB)')),
          ],
        ),
        actions: [
          TextButton(onPressed: () => navigator.pop(false), child: const Text('取消')),
          FilledButton(onPressed: () => navigator.pop(true), child: const Text('保存')),
        ],
      ),
    );
    if (ok != true || name.text.trim().isEmpty) return;
    await ref.read(actionsProvider).saveDirectory((dir ?? const Directory()).copyWith(
          name: name.text.trim(),
          color: color.text.trim(),
        ));
  }
}

class CategoryManageScreen extends ConsumerWidget {
  const CategoryManageScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final cats = ref.watch(categoriesProvider).value ?? const [];
    return Scaffold(
      appBar: AppBar(title: const Text('分类管理')),
      floatingActionButton: FloatingActionButton(
        child: const Icon(Icons.add),
        onPressed: () => _edit(context, ref, null),
      ),
      body: ListView.builder(
        itemCount: cats.length,
        itemBuilder: (_, i) {
          final c = cats[i];
          return ListTile(
            leading: CircleAvatar(
              radius: 12,
              backgroundColor: parseColor(c.color),
              child: Text(c.icon ?? '', style: const TextStyle(fontSize: 12)),
            ),
            title: Text(c.name),
            trailing: IconButton(
              icon: const Icon(Icons.edit_outlined),
              onPressed: () => _edit(context, ref, c),
            ),
          );
        },
      ),
    );
  }

  Future<void> _edit(BuildContext context, WidgetRef ref, Category? cat) async {
    final name = TextEditingController(text: cat?.name ?? '');
    final color = TextEditingController(text: cat?.color ?? '#4F8EF7');
    final icon = TextEditingController(text: cat?.icon ?? '');
    final navigator = Navigator.of(context);
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(cat == null ? '新建分类' : '编辑分类'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(controller: name, decoration: const InputDecoration(labelText: '名称')),
            TextField(controller: color, decoration: const InputDecoration(labelText: '颜色')),
            TextField(controller: icon, decoration: const InputDecoration(labelText: '图标 (emoji)')),
          ],
        ),
        actions: [
          TextButton(onPressed: () => navigator.pop(false), child: const Text('取消')),
          FilledButton(onPressed: () => navigator.pop(true), child: const Text('保存')),
        ],
      ),
    );
    if (ok != true || name.text.trim().isEmpty) return;
    await ref.read(actionsProvider).saveCategory(Category(
      id: cat?.id ?? '',
      name: name.text.trim(),
      color: color.text.trim(),
      icon: icon.text.trim().isEmpty ? null : icon.text.trim(),
      sortOrder: cat?.sortOrder ?? 0,
    ));
  }
}

class TemplateManageScreen extends ConsumerWidget {
  const TemplateManageScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tpls = ref.watch(templatesProvider).value ?? const [];
    return Scaffold(
      appBar: AppBar(title: const Text('模板管理')),
      body: tpls.isEmpty
          ? const EmptyState(
              icon: Icons.description_outlined,
              title: '暂无模板',
              subtitle: '在任务详情中可将任务存为模板',
            )
          : ListView.builder(
              itemCount: tpls.length,
              itemBuilder: (_, i) {
                final t = tpls[i];
                return ListTile(
                  title: Text(t.name),
                  subtitle: Text('${t.subtasks.length} 个子任务 · ${priorityLabel(t.priority)}优先级'),
                  trailing: FilledButton.tonal(
                    onPressed: () async {
                      final messenger = ScaffoldMessenger.of(context);
                      await ref.read(actionsProvider).createFromTemplate(t.id);
                      messenger.showSnackBar(
                          SnackBar(content: Text('已从模板创建：${t.name}')));
                    },
                    child: const Text('使用'),
                  ),
                );
              },
            ),
    );
  }
}
