/// 轻量文件日志：写入应用文档目录 logs/task-app.log，最大 1 MB 时重置。
/// 与桌面端日志文件格式对齐，便于跨端排查同步/网络问题。
library;

import 'dart:async';
import 'dart:io';

import 'package:path_provider/path_provider.dart';

class AppLogger {
  static const int _maxBytes = 1024 * 1024;
  static File? _file;
  static Future<void>? _initFuture;

  /// 初始化一次（失败静默，不影响主流程）
  static Future<void> init() {
    return _initFuture ??= _doInit().catchError((_) {});
  }

  static Future<void> _doInit() async {
    final dir = await getApplicationDocumentsDirectory();
    final logs = Directory('${dir.path}${Platform.pathSeparator}logs');
    if (!await logs.exists()) await logs.create(recursive: true);
    final file = File('${logs.path}${Platform.pathSeparator}task-app.log');
    if (await file.exists() && await file.length() > _maxBytes) {
      await file.writeAsString('');
    }
    _file = file;
  }

  static void write(String level, String target, String message) {
    final now = DateTime.now().toIso8601String();
    final line = '[$now] [$level] [$target] $message\n';
    // 不等待初始化完成：早期日志丢弃也可接受
    unawaited(_write(line));
  }

  static Future<void> _write(String line) async {
    final file = _file;
    if (file == null) return;
    try {
      await file.writeAsString(line, mode: FileMode.append, flush: true);
    } catch (_) {
      // 写日志失败绝不影响主流程
    }
  }

  /// 读取最近日志（供 UI 展示/导出）
  static Future<List<String>> readRecent([int maxLines = 500]) async {
    final file = _file;
    if (file == null || !await file.exists()) return const [];
    final lines = (await file.readAsLines()).toList();
    return lines.skip(lines.length > maxLines ? lines.length - maxLines : 0).toList();
  }

  /// 日志文件路径（供 UI 展示给用户）
  static String? get path => _file?.path;
}

void logInfo(String target, String message) => AppLogger.write('INFO', target, message);
void logWarn(String target, String message) => AppLogger.write('WARN', target, message);
void logError(String target, String message) => AppLogger.write('ERROR', target, message);
