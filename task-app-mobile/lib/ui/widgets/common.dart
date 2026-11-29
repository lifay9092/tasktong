/// 通用 UI 组件：颜色、空态、确认框。
library;

import 'package:flutter/material.dart';

Color parseColor(String? value, {Color fallback = Colors.blue}) {
  if (value == null || value.isEmpty) return fallback;
  final hex = value.replaceFirst('#', '');
  if (hex.length != 6 && hex.length != 8) return fallback;
  final v = int.tryParse(hex, radix: 16);
  if (v == null) return fallback;
  if (hex.length == 6) return Color(0xFF000000 | v);
  return Color(v);
}

Color priorityColor(String priority) => switch (priority) {
      'high' => const Color(0xFFEF4444),
      'medium' => const Color(0xFFF59E0B),
      _ => const Color(0xFF10B981),
    };

String priorityLabel(String priority) => switch (priority) {
      'high' => '高',
      'medium' => '中',
      _ => '低',
    };

String statusLabel(String status) => switch (status) {
      'doing' => '进行中',
      'done' => '已完成',
      'expired' => '已过期',
      _ => '待办',
    };

class EmptyState extends StatelessWidget {
  const EmptyState({super.key, required this.icon, required this.title, this.subtitle});

  final IconData icon;
  final String title;
  final String? subtitle;

  @override
  Widget build(BuildContext context) => Center(
        child: Padding(
          padding: const EdgeInsets.all(32),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: 56, color: Theme.of(context).colorScheme.outline),
              const SizedBox(height: 16),
              Text(title, style: Theme.of(context).textTheme.titleMedium),
              if (subtitle != null) ...[
                const SizedBox(height: 8),
                Text(subtitle!,
                    textAlign: TextAlign.center,
                    style: Theme.of(context).textTheme.bodySmall),
              ],
            ],
          ),
        ),
      );
}

Future<bool> confirmAction(BuildContext context, String title, String message) async =>
    await showDialog<bool>(
          context: context,
          builder: (ctx) => AlertDialog(
            title: Text(title),
            content: Text(message),
            actions: [
              TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('取消')),
              FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('确定')),
            ],
          ),
        ) ??
    false;
