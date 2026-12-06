/// 应用更新：查询 GitHub Release、下载 APK、调用系统安装器。
///
/// 与桌面端共用同一个 GitHub Release（同一 tag 下同时发布 setup.exe / APK / 服务端包）。
/// Android 通过「APK 侧载」分发，故这里实现「检查更新 → 下载 APK → 拉起系统安装器」。
/// iOS 不允许应用内自更新、桌面 Flutter 端另有 Tauri updater，故仅 Android 实际可用，
/// 其他平台由 UI 层给出提示。
library;

import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:open_filex/open_filex.dart';
import 'package:package_info_plus/package_info_plus.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';
import 'package:url_launcher/url_launcher.dart';

import 'app_logger.dart';
import 'app_version.dart';

/// 发版仓库（public，无需鉴权即可读 releases）。
const String kUpdateRepo = 'lifay9092/tasktong';
const String _releasesLatestApi =
    'https://api.github.com/repos/$kUpdateRepo/releases/latest';

/// 更新检查结果。
class AppUpdateInfo {
  const AppUpdateInfo({
    required this.currentVersion,
    required this.latestVersion,
    required this.hasUpdate,
    this.downloadUrl,
    this.size,
    this.notes,
    this.publishedAt,
    this.releasePageUrl,
  });

  /// 当前已安装的 versionName（如 0.7.2）。
  final String currentVersion;

  /// 最新 Release 的版本号（tag 去掉前缀 v，如 0.7.3）。
  final String latestVersion;

  /// 是否存在可更新的新版本。
  final bool hasUpdate;

  /// APK 直链（browser_download_url）。
  final String? downloadUrl;

  /// APK 字节数。
  final int? size;

  /// Release 说明正文。
  final String? notes;

  /// 发布时间（ISO8601）。
  final String? publishedAt;

  /// Release 页面地址（手动下载/查看详情兜底）。
  final String? releasePageUrl;
}

/// 更新流程中的可读错误。
class UpdateException implements Exception {
  UpdateException(this.message);
  final String message;
  @override
  String toString() => message;
}

/// 更新服务。仅依赖系统插件与网络，不持有任何 UI 状态。
class UpdateService {
  const UpdateService();

  /// 读取当前安装的 versionName（读不到时返回「未知」）。
  Future<String> currentVersion() async {
    try {
      final info = await PackageInfo.fromPlatform();
      return info.version.isEmpty ? '未知' : info.version;
    } catch (e) {
      logWarn('updater', '读取当前版本失败：$e');
      return '未知';
    }
  }

  /// 读取「versionName+buildNumber」完整展示串。
  Future<String> currentVersionFull() async {
    try {
      final info = await PackageInfo.fromPlatform();
      if (info.buildNumber.isEmpty) return info.version;
      return '${info.version}+${info.buildNumber}';
    } catch (e) {
      logWarn('updater', '读取当前版本失败：$e');
      return '未知';
    }
  }

  /// 查询 GitHub 最新 Release 并比对版本。
  Future<AppUpdateInfo> checkForUpdate() async {
    final pkg = await PackageInfo.fromPlatform();
    final current = pkg.version;

    final resp = await _getWithRetry(_releasesLatestApi);
    if (resp.statusCode != 200) {
      throw UpdateException('查询更新失败：HTTP ${resp.statusCode}');
    }
    final Map<String, dynamic> json;
    try {
      json = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    } catch (e) {
      throw UpdateException('解析更新信息失败：$e');
    }

    final tag = (json['tag_name'] as String?)?.trim() ?? '';
    final latest = tag.startsWith('v') ? tag.substring(1) : tag;
    final notes = (json['body'] as String?)?.trim();
    final publishedAt = json['published_at'] as String?;
    final releasePageUrl = json['html_url'] as String?;

    // 在所有资产里找 Android APK（命名规则见 release.yml：tasktong-apk-<tag>.apk）
    String? downloadUrl;
    int? size;
    final assets = (json['assets'] as List?) ?? const [];
    for (final a in assets) {
      if (a is! Map) continue;
      final name = (a['name'] as String?) ?? '';
      if (name.startsWith('tasktong-apk-') && name.endsWith('.apk')) {
        downloadUrl = a['browser_download_url'] as String?;
        size = (a['size'] as num?)?.toInt();
        break;
      }
    }

    final hasUpdate = latest.isNotEmpty && isNewerVersion(latest, current);
    logInfo('updater',
        '检查更新：当前=$current 最新=$latest hasUpdate=$hasUpdate apk=${downloadUrl ?? '无'}');

    return AppUpdateInfo(
      currentVersion: current,
      latestVersion: latest,
      hasUpdate: hasUpdate,
      downloadUrl: downloadUrl,
      size: size,
      notes: notes,
      publishedAt: publishedAt,
      releasePageUrl: releasePageUrl,
    );
  }

  /// 下载 APK 到应用私有目录，返回本地文件。支持进度回调。
  ///
  /// 下载到 `getApplicationSupportDirectory()/updates/`——该目录属于 app 私有空间，
  /// open_filex 的 FileProvider（files-path）可直接共享给系统安装器，无需存储权限。
  Future<File> downloadApk(
    String url, {
    int? expectedSize,
    void Function(int received, int? total)? onProgress,
  }) async {
    final supportDir = await getApplicationSupportDirectory();
    final updateDir = Directory(p.join(supportDir.path, 'updates'));
    if (!await updateDir.exists()) {
      await updateDir.create(recursive: true);
    }
    final file = File(p.join(updateDir.path, 'tasktong-update.apk'));
    if (await file.exists()) {
      try {
        await file.delete();
      } catch (_) {}
    }

    final client = http.Client();
    IOSink? sink;
    try {
      final request = http.Request('GET', Uri.parse(url));
      request.headers.addAll({
        'User-Agent': 'tasktong-mobile',
        'Accept': 'application/octet-stream',
        // 禁用 gzip，避免 contentLength 与实际解压后字节数不一致导致校验误判
        'Accept-Encoding': 'identity',
        'Cache-Control': 'no-cache',
        'Pragma': 'no-cache',
      });
      final resp = await client.send(request).timeout(const Duration(seconds: 30));
      if (resp.statusCode != 200) {
        throw UpdateException('下载失败：HTTP ${resp.statusCode}');
      }
      final total =
          (resp.contentLength != null && resp.contentLength! > 0)
              ? resp.contentLength
              : expectedSize;

      sink = file.openWrite();
      var received = 0;
      var lastReportMs = 0;
      await for (final chunk in resp.stream) {
        sink.add(chunk);
        received += chunk.length;
        final nowMs = DateTime.now().millisecondsSinceEpoch;
        if (onProgress != null &&
            (nowMs - lastReportMs > 200 ||
                (total != null && received >= total))) {
          lastReportMs = nowMs;
          onProgress(received, total);
        }
      }
      await sink.flush();
      await sink.close();
      sink = null;

      if (total != null && total > 0 && received != total) {
        throw UpdateException('下载不完整：$received/$total 字节');
      }
      logInfo('updater', 'APK 下载完成：${file.path}（$received 字节）');
      return file;
    } catch (e) {
      logError('updater', 'APK 下载失败：$e');
      // 失败时清理残留文件
      try {
        await sink?.close();
      } catch (_) {}
      if (await file.exists()) {
        try {
          await file.delete();
        } catch (_) {}
      }
      rethrow;
    } finally {
      client.close();
    }
  }

  /// 调用系统安装器安装已下载的 APK。
  Future<void> installApk(File file) async {
    if (!await file.exists()) {
      throw UpdateException('安装包不存在：${file.path}');
    }
    final result = await OpenFilex.open(file.path);
    logInfo('updater', '安装 APK 结果：type=${result.type} message=${result.message}');
    if (result.type != ResultType.done) {
      throw UpdateException('无法启动安装器：${result.message}');
    }
  }

  /// 用外部浏览器打开链接（下载/CDN 受限时的手动兜底）。
  Future<void> openInBrowser(String url) async {
    final uri = Uri.parse(url);
    final ok = await launchUrl(uri, mode: LaunchMode.externalApplication);
    if (!ok) throw UpdateException('无法打开链接：$url');
  }

  /// GET 请求，失败重试一次（应对代理/CDN 的瞬时故障）。
  Future<http.Response> _getWithRetry(String url) async {
    final client = http.Client();
    try {
      final headers = {
        'User-Agent': 'tasktong-mobile',
        'Accept': 'application/vnd.github+json',
        'Cache-Control': 'no-cache',
        'Pragma': 'no-cache',
      };
      Future<http.Response> once() =>
          client.get(Uri.parse(url), headers: headers).timeout(const Duration(seconds: 20));
      try {
        return await once();
      } catch (e) {
        logWarn('updater', '查询更新首次失败，重试：$e');
        return await once();
      }
    } finally {
      client.close();
    }
  }
}
