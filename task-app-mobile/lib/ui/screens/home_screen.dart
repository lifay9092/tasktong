/// 首页：任务列表 / 日历 / 看板三视图，侧栏目录与分类筛选，悬浮快速录入。
library;

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../domain/models.dart';
import '../../state/app_state.dart';
import '../widgets/common.dart';
import 'quick_add_sheet.dart';
import 'task_detail_sheet.dart';

class HomeScreen extends ConsumerStatefulWidget {
  const HomeScreen({super.key});

  @override
  ConsumerState<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends ConsumerState<HomeScreen> {
  final _search = TextEditingController();

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final view = ref.watch(homeViewProvider);
    final dirs = ref.watch(directoriesProvider).value ?? const [];
    final cats = ref.watch(categoriesProvider).value ?? const [];
    final tasksAsync = ref.watch(filteredTasksProvider);
    final selectedDir = ref.watch(selectedDirectoryProvider);
    final selectedCat = ref.watch(selectedCategoryProvider);

    return Scaffold(
      appBar: AppBar(
        title: const Text('任务通'),
        actions: [
          IconButton(
            tooltip: '同步',
            icon: const Icon(Icons.sync),
            onPressed: () async {
              final messenger = ScaffoldMessenger.of(context);
              final result = await ref.read(syncControllerProvider.notifier).syncNow();
              if (mounted) {
                messenger.showSnackBar(
                  SnackBar(content: Text(result.ok ? '同步完成' : '同步失败：${result.error}')),
                );
              }
            },
          ),
          IconButton(
            icon: const Icon(Icons.notifications_none),
            onPressed: () => Navigator.pushNamed(context, '/notifications'),
          ),
        ],
        bottom: PreferredSize(
          preferredSize: const Size.fromHeight(96),
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
            child: Column(
              children: [
                TextField(
                  controller: _search,
                  decoration: InputDecoration(
                    hintText: '搜索任务…',
                    prefixIcon: const Icon(Icons.search),
                    isDense: true,
                    border: OutlineInputBorder(borderRadius: BorderRadius.circular(12)),
                  ),
                  onChanged: (v) => ref.read(searchQueryProvider.notifier).state = v,
                ),
                const SizedBox(height: 10),
                Row(
                  children: [
                    Expanded(child: _filterChip('全部目录', selectedDir == null, () =>
                        ref.read(selectedDirectoryProvider.notifier).state = null)),
                    const SizedBox(width: 8),
                    Expanded(child: _filterChip('全部分类', selectedCat == null, () =>
                        ref.read(selectedCategoryProvider.notifier).state = null)),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
      drawer: Drawer(
        child: SafeArea(
          child: Column(
            children: [
              ListTile(
                leading: const Icon(Icons.inbox),
                title: const Text('全部任务'),
                selected: selectedDir == null && selectedCat == null,
                onTap: () {
                  ref.read(selectedDirectoryProvider.notifier).state = null;
                  ref.read(selectedCategoryProvider.notifier).state = null;
                  Navigator.pop(context);
                },
              ),
              const Divider(),
              Expanded(
                child: ListView(
                  children: [
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
                      child: Text('目录', style: Theme.of(context).textTheme.labelLarge),
                    ),
                    ...dirs.map((d) => ListTile(
                          leading: Icon(Icons.folder_outlined,
                              color: parseColor(d.color, fallback: Colors.blueGrey)),
                          title: Text(d.name),
                          selected: selectedDir == d.id,
                          onTap: () {
                            ref.read(selectedDirectoryProvider.notifier).state = d.id;
                            ref.read(selectedCategoryProvider.notifier).state = null;
                            Navigator.pop(context);
                          },
                        )),
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
                      child: Text('分类', style: Theme.of(context).textTheme.labelLarge),
                    ),
                    ...cats.map((c) => ListTile(
                          leading: CircleAvatar(
                            radius: 8,
                            backgroundColor: parseColor(c.color),
                          ),
                          title: Text(c.name),
                          selected: selectedCat == c.id,
                          onTap: () {
                            ref.read(selectedCategoryProvider.notifier).state = c.id;
                            ref.read(selectedDirectoryProvider.notifier).state = null;
                            Navigator.pop(context);
                          },
                        )),
                  ],
                ),
              ),
              const Divider(),
              ListTile(
                leading: const Icon(Icons.delete_sweep_outlined),
                title: const Text('回收站'),
                onTap: () {
                  Navigator.pop(context);
                  Navigator.pushNamed(context, '/trash');
                },
              ),
              ListTile(
                leading: const Icon(Icons.settings_outlined),
                title: const Text('设置'),
                onTap: () {
                  Navigator.pop(context);
                  Navigator.pushNamed(context, '/settings');
                },
              ),
            ],
          ),
        ),
      ),
      body: tasksAsync.when(
        loading: () => const Center(child: CircularProgressIndicator()),
        error: (e, _) => Center(child: Text('加载失败：$e')),
        data: (tasks) => switch (view) {
          HomeView.list => _TaskList(tasks: tasks, categories: cats),
          HomeView.calendar => _CalendarPanel(tasks: tasks),
          HomeView.board => _BoardPanel(tasks: tasks, categories: cats),
        },
      ),
      floatingActionButton: FloatingActionButton(
        onPressed: () => showModalBottomSheet(
          context: context,
          isScrollControlled: true,
          builder: (_) => const QuickAddSheet(),
        ),
        child: const Icon(Icons.add),
      ),
      bottomNavigationBar: NavigationBar(
        selectedIndex: switch (view) {
          HomeView.list => 0,
          HomeView.calendar => 1,
          HomeView.board => 2,
        },
        onDestinationSelected: (i) => ref.read(homeViewProvider.notifier).state =
            HomeView.values[i],
        destinations: const [
          NavigationDestination(icon: Icon(Icons.list_alt), label: '列表'),
          NavigationDestination(icon: Icon(Icons.calendar_month), label: '日历'),
          NavigationDestination(icon: Icon(Icons.dashboard), label: '看板'),
        ],
      ),
    );
  }

  Widget _filterChip(String label, bool selected, VoidCallback onTap) => FilterChip(
        label: Text(label, textAlign: TextAlign.center),
        selected: selected,
        onSelected: (_) => onTap(),
        visualDensity: VisualDensity.compact,
      );
}

class _TaskList extends ConsumerWidget {
  const _TaskList({required this.tasks, required this.categories});

  final List<Task> tasks;
  final List<Category> categories;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (tasks.isEmpty) {
      return const EmptyState(icon: Icons.check_circle_outline, title: '暂无任务', subtitle: '点击右下角 + 快速添加');
    }
    final sorted = [...tasks]..sort((a, b) {
        final ad = a.dueDateTime ?? DateTime(9999);
        final bd = b.dueDateTime ?? DateTime(9999);
        return ad.compareTo(bd);
      });
    return ListView.separated(
      padding: const EdgeInsets.fromLTRB(12, 12, 12, 88),
      itemCount: sorted.length,
      separatorBuilder: (_, _) => const SizedBox(height: 6),
      itemBuilder: (_, i) => _TaskTile(task: sorted[i], categories: categories),
    );
  }
}

class _TaskTile extends ConsumerWidget {
  const _TaskTile({required this.task, required this.categories});

  final Task task;
  final List<Category> categories;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final cat = categories.where((c) => c.id == task.categoryId).firstOrNull;
    final overdue = task.dueDateTime != null &&
        task.dueDateTime!.isBefore(DateTime.now()) &&
        !task.isDone;
    final subtitle = task.dueDate == null
        ? '无到期时间'
        : '${task.dueDate}${task.dueTime == null ? '' : ' ${task.dueTime}'}';

    return Card(
      child: ListTile(
        leading: Checkbox(
          value: task.isDone,
          onChanged: (_) async {
            await ref.read(actionsProvider).saveTask(task.copyWith(
                  status: task.isDone ? 'todo' : 'done',
                ));
          },
        ),
        title: Text(
          task.name,
          style: TextStyle(
            decoration: task.isDone ? TextDecoration.lineThrough : null,
            color: task.isDone ? Theme.of(context).colorScheme.outline : null,
          ),
        ),
        subtitle: Row(
          children: [
            if (cat != null) ...[
              CircleAvatar(radius: 5, backgroundColor: parseColor(cat.color)),
              const SizedBox(width: 6),
              Text(cat.name),
              const SizedBox(width: 10),
            ],
            Text(subtitle,
                style: TextStyle(color: overdue ? Colors.red : null)),
            if (task.recurrence != null) ...[
              const SizedBox(width: 8),
              Icon(Icons.repeat, size: 13, color: Theme.of(context).colorScheme.outline),
            ],
            const Spacer(),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
              decoration: BoxDecoration(
                color: priorityColor(task.priority).withValues(alpha: 0.14),
                borderRadius: BorderRadius.circular(6),
              ),
              child: Text(priorityLabel(task.priority),
                  style: TextStyle(fontSize: 11, color: priorityColor(task.priority))),
            ),
          ],
        ),
        onTap: () => showModalBottomSheet(
          context: context,
          isScrollControlled: true,
          builder: (_) => TaskDetailSheet(taskId: task.id),
        ),
        trailing: PopupMenuButton<String>(
          tooltip: '更多操作',
          onSelected: (value) async {
            if (value == 'duplicate') {
              await ref.read(actionsProvider).saveTask(duplicateTask(task));
              if (context.mounted) {
                ScaffoldMessenger.of(context).showSnackBar(
                    const SnackBar(content: Text('已复制任务')));
              }
            }
          },
          itemBuilder: (_) => [
            const PopupMenuItem(value: 'duplicate', child: Row(children: [
              Icon(Icons.copy_all_outlined, size: 18),
              SizedBox(width: 8),
              Text('复制任务'),
            ])),
          ],
        ),
      ),
    );
  }
}

class _CalendarPanel extends StatelessWidget {
  const _CalendarPanel({required this.tasks});

  final List<Task> tasks;

  @override
  Widget build(BuildContext context) {
    final groups = <String, List<Task>>{};
    for (final t in tasks) {
      if (t.dueDate == null) continue;
      groups.putIfAbsent(t.dueDate!, () => []).add(t);
    }
    final dates = groups.keys.toList()..sort();
    if (dates.isEmpty) {
      return const EmptyState(icon: Icons.event_available, title: '暂无到期任务');
    }
    return ListView.builder(
      padding: const EdgeInsets.all(16),
      itemCount: dates.length,
      itemBuilder: (_, i) {
        final date = dates[i];
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 8),
              child: Text(date, style: Theme.of(context).textTheme.titleSmall),
            ),
            ...groups[date]!.map((t) => ListTile(
                  leading: Icon(t.isDone ? Icons.check_circle : Icons.radio_button_unchecked,
                      size: 20),
                  title: Text(t.name),
                  subtitle: Text(t.dueTime ?? '全天'),
                  onTap: () => showModalBottomSheet(
                    context: context,
                    isScrollControlled: true,
                    builder: (_) => TaskDetailSheet(taskId: t.id),
                  ),
                )),
          ],
        );
      },
    );
  }
}

class _BoardPanel extends ConsumerWidget {
  const _BoardPanel({required this.tasks, required this.categories});

  final List<Task> tasks;
  final List<Category> categories;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (tasks.isEmpty) {
      return const EmptyState(icon: Icons.dashboard_outlined, title: '暂无任务');
    }
    final columns = [
      ('todo', '待办'),
      ('doing', '进行中'),
      ('done', '已完成'),
      ('expired', '已过期'),
    ];
    return ListView(
      scrollDirection: Axis.horizontal,
      padding: const EdgeInsets.all(12),
      children: [
        for (final (status, label) in columns)
          SizedBox(
            width: 280,
            child: Card(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Padding(
                    padding: const EdgeInsets.all(12),
                    child: Text('$label (${tasks.where((t) => t.status == status).length})',
                        style: Theme.of(context).textTheme.titleSmall),
                  ),
                  Expanded(
                    child: ListView.builder(
                      itemCount: tasks.where((t) => t.status == status).length,
                      itemBuilder: (_, i) {
                        final task = tasks.where((t) => t.status == status).toList()[i];
                        return Card(
                          margin: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                          child: ListTile(
                            title: Text(task.name),
                            subtitle: Text(task.dueDate ?? '—'),
                            onTap: () => showModalBottomSheet(
                              context: context,
                              isScrollControlled: true,
                              builder: (_) => TaskDetailSheet(taskId: task.id),
                            ),
                          ),
                        );
                      },
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.all(8),
                    child: FilledButton.tonal(
                      onPressed: () => _createInStatus(ref, status),
                      child: Text('+ 添加到$label'),
                    ),
                  ),
                ],
              ),
            ),
          ),
      ],
    );
  }

  Future<void> _createInStatus(WidgetRef ref, String status) async {
    await ref.read(actionsProvider).saveTask(Task(name: '新任务', status: status));
  }
}
