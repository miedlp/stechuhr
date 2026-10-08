// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/util/moment.dart';

/// What the user chose in [showIntervalDialog].
class IntervalEdit {
  const IntervalEdit.save(this.start, this.end) : delete = false;
  const IntervalEdit.delete() : start = null, end = null, delete = true;

  final Moment? start;

  /// `null` means the stretch is still running.
  final Moment? end;
  final bool delete;
}

/// Edits the start and stop of one punched stretch, or adds a new one.
/// Returns `null` if cancelled.
Future<IntervalEdit?> showIntervalDialog(
  BuildContext context, {
  required String title,
  required Moment start,
  required Moment? end,
  required bool canDelete,
}) {
  return showDialog<IntervalEdit>(
    context: context,
    builder: (_) => _IntervalDialog(
      title: title,
      start: start,
      end: end,
      canDelete: canDelete,
    ),
  );
}

class _IntervalDialog extends StatefulWidget {
  const _IntervalDialog({
    required this.title,
    required this.start,
    required this.end,
    required this.canDelete,
  });

  final String title;
  final Moment start;
  final Moment? end;
  final bool canDelete;

  @override
  State<_IntervalDialog> createState() => _IntervalDialogState();
}

class _IntervalDialogState extends State<_IntervalDialog> {
  late Moment start = widget.start;
  late Moment? end = widget.end;

  /// Remembered so that toggling "still running" off restores the stop time.
  late Moment lastEnd = widget.end ?? widget.start;

  static String _format(Moment m) {
    final w = m.wallClock;
    return '${DateFormat.yMEd().format(w)}  ${DateFormat.Hm().format(w)}';
  }

  /// Date picker followed by time picker. An unchanged result (to the minute)
  /// returns [current] itself, so untouched times keep their exact seconds
  /// and offset.
  Future<Moment?> _pick(Moment current) async {
    final w = current.wallClock;
    final date = await showDatePicker(
      context: context,
      initialDate: DateTime(w.year, w.month, w.day),
      firstDate: DateTime(2000),
      lastDate: DateTime(2100),
    );
    if (date == null || !mounted) return null;
    final time = await showTimePicker(
      context: context,
      initialTime: TimeOfDay(hour: w.hour, minute: w.minute),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(alwaysUse24HourFormat: true),
        child: child!,
      ),
    );
    if (time == null) return null;
    final local = DateTime(
      date.year,
      date.month,
      date.day,
      time.hour,
      time.minute,
    );
    return current.sameMinuteAs(local) ? current : Moment.fromLocal(local);
  }

  Future<void> _pickStart() async {
    final m = await _pick(start);
    if (m != null) setState(() => start = m);
  }

  Future<void> _pickEnd() async {
    final m = await _pick(end ?? lastEnd);
    if (m != null) {
      setState(() {
        end = m;
        lastEnd = m;
      });
    }
  }

  Future<void> _confirmDelete() async {
    final sure = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Delete this time?'),
        content: Text(
          '${_format(widget.start)} – '
          '${widget.end == null ? 'running' : _format(widget.end!)}',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Keep'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Delete'),
          ),
        ],
      ),
    );
    if (sure == true && mounted) {
      Navigator.pop(context, const IntervalEdit.delete());
    }
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(widget.title),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          ListTile(
            title: const Text('Start'),
            subtitle: Text(_format(start)),
            trailing: const Icon(Icons.edit, size: 16),
            onTap: _pickStart,
          ),
          SwitchListTile(
            title: const Text('Still running'),
            value: end == null,
            onChanged: (running) =>
                setState(() => end = running ? null : lastEnd),
          ),
          if (end != null)
            ListTile(
              title: const Text('Stop'),
              subtitle: Text(_format(end!)),
              trailing: const Icon(Icons.edit, size: 16),
              onTap: _pickEnd,
            ),
        ],
      ),
      actions: [
        if (widget.canDelete)
          TextButton(onPressed: _confirmDelete, child: const Text('Delete')),
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () =>
              Navigator.pop(context, IntervalEdit.save(start, end)),
          child: const Text('Save'),
        ),
      ],
    );
  }
}
