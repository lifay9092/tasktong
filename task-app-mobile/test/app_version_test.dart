import 'package:flutter_test/flutter_test.dart';

import 'package:task_app_mobile/data/app_version.dart';

void main() {
  group('parseVersion', () {
    test('解析常规版本号', () {
      expect(parseVersion('1.2.3'), [1, 2, 3]);
    });

    test('忽略 build 与预发布后缀', () {
      expect(parseVersion('0.7.2+10'), [0, 7, 2]);
      expect(parseVersion('1.0.0-beta.1'), [1, 0, 0]);
    });

    test('缺段按 0 补齐', () {
      expect(parseVersion('2.1'), [2, 1, 0]);
    });
  });

  group('isNewerVersion', () {
    test('补丁号更高', () {
      expect(isNewerVersion('0.7.3', '0.7.2'), isTrue);
      expect(isNewerVersion('0.7.2', '0.7.3'), isFalse);
    });

    test('次版本/主版本更高', () {
      expect(isNewerVersion('0.8.0', '0.7.9'), isTrue);
      expect(isNewerVersion('1.0.0', '0.9.9'), isTrue);
    });

    test('相同版本不算更新（含 build 后缀）', () {
      expect(isNewerVersion('0.7.2', '0.7.2'), isFalse);
      expect(isNewerVersion('0.7.2+11', '0.7.2+10'), isFalse);
    });
  });
}
