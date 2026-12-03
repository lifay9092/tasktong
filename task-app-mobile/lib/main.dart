/// 任务通 Flutter 移动端入口。
library;

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:timezone/data/latest.dart' as tz;
import 'package:timezone/timezone.dart' as tz;

import 'data/app_logger.dart';
import 'data/local_store.dart';
import 'state/app_state.dart';
import 'ui/screens/home_screen.dart';
import 'ui/screens/secondary_screens.dart';
import 'ui/screens/settings_screen.dart';
import 'ui/screens/task_detail_sheet.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await AppLogger.init();
  logInfo('startup', '应用启动');
  tz.initializeTimeZones();
  try {
    tz.setLocalLocation(tz.getLocation('Asia/Shanghai'));
  } catch (_) {
    tz.setLocalLocation(tz.local);
  }

  final store = await LocalStore.open();
  await store.seedDefaults();

  // WebDAV 密码只在同步时从安全存储现取，不写入 SQLite/快照。
  runApp(
    ProviderScope(
      overrides: [storeProvider.overrideWithValue(store)],
      child: const TaskApp(),
    ),
  );
}

class TaskApp extends ConsumerStatefulWidget {
  const TaskApp({super.key});

  @override
  ConsumerState<TaskApp> createState() => _TaskAppState();
}

class _TaskAppState extends ConsumerState<TaskApp> {
  @override
  void initState() {
    super.initState();
    _bootstrap();
  }

  Future<void> _bootstrap() async {
    await ref.read(notificationServiceProvider).init();
    ref.read(notificationServiceProvider).startLoop();
    await ref.read(syncControllerProvider.notifier).startPolling();
  }

  @override
  void dispose() {
    ref.read(notificationServiceProvider).stopLoop();
    ref.read(syncControllerProvider.notifier).stopPolling();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = ref.watch(settingsProvider).value?.theme ?? 'system';
    return MaterialApp(
      title: '任务通',
      debugShowCheckedModeBanner: false,
      themeMode: switch (theme) {
        'light' => ThemeMode.light,
        'dark' => ThemeMode.dark,
        _ => ThemeMode.system,
      },
      theme: ThemeData(
        useMaterial3: true,
        colorSchemeSeed: const Color(0xFF4F8EF7),
        appBarTheme: const AppBarTheme(centerTitle: true),
      ),
      darkTheme: ThemeData(
        useMaterial3: true,
        colorSchemeSeed: const Color(0xFF4F8EF7),
        brightness: Brightness.dark,
        appBarTheme: const AppBarTheme(centerTitle: true),
      ),
      home: const HomeScreen(),
      routes: {
        '/settings': (_) => const SettingsScreen(),
        '/notifications': (_) => const NotificationsScreen(),
        '/trash': (_) => const TrashScreen(),
        '/conflicts': (_) => const ConflictsScreen(),
        '/directories': (_) => const DirectoryManageScreen(),
        '/categories': (_) => const CategoryManageScreen(),
        '/templates': (_) => const TemplateManageScreen(),
      },
      onGenerateRoute: (settings) {
        if (settings.name == '/task') {
          final id = settings.arguments as String?;
          if (id != null) {
            return MaterialPageRoute(
              builder: (_) => Scaffold(
                appBar: AppBar(title: const Text('任务详情')),
                body: TaskDetailPage(taskId: id),
              ),
            );
          }
        }
        return null;
      },
    );
  }
}

/// 通知点击后的完整页展示（复用同一个详情表单的简化包装）。
class TaskDetailPage extends ConsumerWidget {
  const TaskDetailPage({super.key, required this.taskId});

  final String taskId;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tasks = ref.watch(tasksProvider).value ?? const [];
    final task = tasks.where((t) => t.id == taskId).firstOrNull;
    if (task == null) {
      return const Center(child: Text('任务不存在或已被删除'));
    }
    return Padding(
      padding: const EdgeInsets.all(20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(task.name, style: Theme.of(context).textTheme.headlineSmall),
          const SizedBox(height: 12),
          Text(task.description ?? '无描述'),
          const SizedBox(height: 20),
          FilledButton(
            onPressed: () => showModalBottomSheet(
              context: context,
              isScrollControlled: true,
              builder: (_) => TaskDetailSheet(taskId: taskId),
            ),
            child: const Text('编辑任务'),
          ),
        ],
      ),
    );
  }
}
