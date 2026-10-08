// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/util/moment.dart';

/// What the user chose in [showIntervalDialog].
class IntervalEdit {
  const IntervalEdit.save(this.start, this.end) : delete = false;
  const IntervalEdit.delete()
      : start = null,
        end = null,
        delete = true;

  final Moment? start;

  /// `null` means the stretch is still running.
  final Moment? end;
  final bool delete;
}

/// Edits the start and stop of one punched stretch, or adds a new one. Date
/// and time of each are separate buttons. Returns `null` if cancelled.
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

  /// [current] with its date or time replaced. Returns [current] itself if the
  /// result shows the same minute, so untouched times keep their exact seconds
  /// and offset.
  static Moment _replace(Moment current, {DateTime? date, TimeOfDay? time}) {
    final w = current.wallClock;
    final local = DateTime(
      date?.year ?? w.year,
      date?.month ?? w.month,
      date?.day ?? w.day,
      time?.hour ?? w.hour,
      time?.minute ?? w.minute,
    );
    return current.sameMinuteAs(local) ? current : Moment.fromLocal(local);
  }

  Future<Moment?> _pickDate(Moment current) async {
    final w = current.wallClock;
    final date = await showDatePicker(
      context: context,
      initialDate: DateTime(w.year, w.month, w.day),
      firstDate: DateTime(2000),
      lastDate: DateTime(2100),
    );
    return date == null ? null : _replace(current, date: date);
  }

  Future<Moment?> _pickTime(Moment current) async {
    final w = current.wallClock;
    final time = await showTimePicker(
      context: context,
      initialTime: TimeOfDay(hour: w.hour, minute: w.minute),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(alwaysUse24HourFormat: true),
        child: child!,
      ),
    );
    return time == null ? null : _replace(current, time: time);
  }

  Future<void> _editStart(Future<Moment?> Function(Moment) pick) async {
    final m = await pick(start);
    if (m != null) setState(() => start = m);
  }

  Future<void> _editEnd(Future<Moment?> Function(Moment) pick) async {
    final m = await pick(end ?? lastEnd);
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
          _MomentField(
            label: 'Start',
            keyPrefix: 'start',
            moment: start,
            onTapDate: () => _editStart(_pickDate),
            onTapTime: () => _editStart(_pickTime),
          ),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const Text('Still running'),
            value: end == null,
            onChanged: (running) =>
                setState(() => end = running ? null : lastEnd),
          ),
          if (end != null)
            _MomentField(
              label: 'Stop',
              keyPrefix: 'end',
              moment: end!,
              onTapDate: () => _editEnd(_pickDate),
              onTapTime: () => _editEnd(_pickTime),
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

/// A label with separate buttons for the date and the time of a [Moment].
class _MomentField extends StatelessWidget {
  const _MomentField({
    required this.label,
    required this.keyPrefix,
    required this.moment,
    required this.onTapDate,
    required this.onTapTime,
  });

  final String label;
  final String keyPrefix;
  final Moment moment;
  final VoidCallback onTapDate;
  final VoidCallback onTapTime;

  @override
  Widget build(BuildContext context) {
    final w = moment.wallClock;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(label, style: const TextStyle(fontWeight: FontWeight.bold)),
        const SizedBox(height: 4),
        Row(
          children: [
            Expanded(
              flex: 3,
              child: OutlinedButton.icon(
                key: Key('$keyPrefix-date'),
                onPressed: onTapDate,
                icon: const Icon(Icons.calendar_today, size: 16),
                label: Text(
                  DateFormat.yMd().format(w),
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ),
            const SizedBox(width: 8),
            Expanded(
              flex: 2,
              child: OutlinedButton.icon(
                key: Key('$keyPrefix-time'),
                onPressed: onTapTime,
                icon: const Icon(Icons.access_time, size: 16),
                label: Text(DateFormat.Hm().format(w)),
              ),
            ),
          ],
        ),
      ],
    );
  }
}
