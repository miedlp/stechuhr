// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';

import 'package:stechuhr/src/rust/api/timelog.dart';

/// Pause, target, recorded time (as hours/minutes and as decimal hours) and the
/// difference to the target. Pause and target can be tapped to edit them.
class DaySummary extends StatelessWidget {
  const DaySummary({
    super.key,
    required this.view,
    required this.onTapPause,
    required this.onTapTarget,
    required this.onResetTarget,
  });

  final DayView view;
  final VoidCallback onTapPause;
  final VoidCallback onTapTarget;
  final VoidCallback onResetTarget;

  @override
  Widget build(BuildContext context) {
    return Card(
      child: Column(
        children: [
          ListTile(
            title: const Text('Pause'),
            subtitle: const Text('subtracted from the recorded time'),
            trailing: _Value(view.pauseText, editable: true),
            onTap: onTapPause,
          ),
          ListTile(
            title: const Text('Target'),
            subtitle: view.targetIsOverride
                ? const Text('set manually for this day')
                : const Text('from the daily target schedule'),
            trailing: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (view.targetIsOverride)
                  IconButton(
                    tooltip: 'Reset to schedule',
                    icon: const Icon(Icons.restore),
                    onPressed: onResetTarget,
                  ),
                _Value(view.targetText, editable: true),
              ],
            ),
            onTap: onTapTarget,
          ),
          const Divider(height: 1),
          ListTile(
            title: const Text('Recorded'),
            trailing: _Value(view.workedText),
          ),
          ListTile(
            title: const Text('Recorded (decimal)'),
            trailing: _Value('${view.decimalHoursText} h'),
          ),
          ListTile(
            title: const Text('Difference to target'),
            trailing: _Value(view.diffText, bold: true),
          ),
        ],
      ),
    );
  }
}

class _Value extends StatelessWidget {
  const _Value(this.text, {this.editable = false, this.bold = false});

  final String text;
  final bool editable;
  final bool bold;

  @override
  Widget build(BuildContext context) {
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(text,
            style: TextStyle(
                fontSize: 16,
                fontWeight: bold ? FontWeight.bold : FontWeight.normal)),
        if (editable) ...[
          const SizedBox(width: 4),
          const Icon(Icons.edit, size: 16),
        ],
      ],
    );
  }
}
