/// 版本号比较工具（纯 Dart，无插件依赖，便于单元测试）。
///
/// 只比较语义化版本号的 X.Y.Z 核心部分；忽略 `+build` 和 `-pre` 后缀。
/// 发版时三端版本号统一（见 scripts/check-version.sh），因此仅比较 X.Y.Z 即可。
library;

/// 把版本字符串解析成 [major, minor, patch] 三元组；无法解析的段按 0 处理。
List<int> parseVersion(String version) {
  // 去掉 +build 与 -pre 后缀
  final core = version.split('+').first.split('-').first.trim();
  final parts = core.split('.');
  return List<int>.generate(3, (i) {
    if (i >= parts.length) return 0;
    return int.tryParse(parts[i].replaceAll(RegExp(r'[^0-9]'), '')) ?? 0;
  });
}

/// latest 是否比 current 新。
bool isNewerVersion(String latest, String current) {
  final a = parseVersion(latest);
  final b = parseVersion(current);
  for (var i = 0; i < 3; i++) {
    if (a[i] != b[i]) return a[i] > b[i];
  }
  return false;
}
