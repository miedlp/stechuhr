// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:async';

import 'package:date_field/date_field.dart';
import 'package:duration_picker/duration_picker.dart';
import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/pages/week.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/util/moment.dart';
import 'package:stechuhr/util/time.dart';
import 'package:stechuhr/widgets/interval_dialog.dart';
import 'package:stechuhr/widgets/day_summary.dart';
import 'package:stechuhr/widgets/timelog.dart';

/// All recorded times of one day, with editable pause and target.
class DayPage extends StatefulWidget {
  const DayPage({super.key, required this.initialDate});

  final DateTime initialDate;

  @override
  State<DayPage> createState() => _DayPageState();
}

class _DayPageState extends State<DayPage> {
  late DateTime date = widget.initialDate;
  DayView? view;
  Timer? timer;

  @override
  void initState() {
    super.initState();
    _load();
    // A running interval on today's page keeps growing.
    timer = Timer.periodic(const Duration(minutes: 1), (_) {
      if (isSameDay(date, DateTime.now())) _load();
    });
  }

  @override
  void dispose() {
    timer?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    final shown = date;
    final v = await getDay(
      date: dateKey(shown),
      nowUnix: nowUnix(),
      utcOffsetSecs: utcOffsetSecs(),
    );
    if (mounted && shown == date) setState(() => view = v);
  }

  void _goTo(DateTime d) {
    setState(() {
      date = DateTime(d.year, d.month, d.day);
      view = null;
    });
    _load();
  }

  Future<Duration?> _pickDuration(int initialMinutes) {
    return showDurationPicker(
      context: context,
      initialTime: Duration(minutes: initialMinutes),
      baseUnit: BaseUnit.minute,
      upperBound: const Duration(hours: 24),
      lowerBound: Duration.zero,
    );
  }

  Future<void> _showError(Object e) async {
    if (!mounted) return;
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text(e.toString())));
  }

  Future<void> _editSlice(SliceView s) async {
    final start = Moment(s.startUnix, s.startUtcOffsetSecs);
    final end = s.endUnix == null
        ? null
        : Moment(s.endUnix!, s.endUtcOffsetSecs!);
    final r = await showIntervalDialog(
      context,
      title: 'Edit time',
      start: start,
      end: end,
      canDelete: true,
    );
    if (r == null) return;
    try {
      if (r.delete) {
        await deleteInterval(inId: s.inId, outId: s.outId);
      } else {
        await updateInterval(
          inId: s.inId,
          outId: s.outId,
          startUnix: r.start!.unix,
          startUtcOffsetSecs: r.start!.offsetSecs,
          endUnix: r.end?.unix,
          endUtcOffsetSecs: r.end?.offsetSecs,
        );
      }
    } catch (e) {
      await _showError(e);
    }
    await _load();
  }

  Future<void> _addSlice() async {
    final eight = DateTime(date.year, date.month, date.day, 8);
    final r = await showIntervalDialog(
      context,
      title: 'Add time',
      start: Moment.fromLocal(eight),
      end: Moment.fromLocal(eight.add(const Duration(hours: 1))),
      canDelete: false,
    );
    if (r == null) return;
    try {
      await addInterval(
        startUnix: r.start!.unix,
        startUtcOffsetSecs: r.start!.offsetSecs,
        endUnix: r.end?.unix,
        endUtcOffsetSecs: r.end?.offsetSecs,
      );
    } catch (e) {
      await _showError(e);
    }
    await _load();
  }

  Future<void> _editPause() async {
    final d = await _pickDuration(view!.pauseMin);
    if (d == null) return;
    await setPause(date: dateKey(date), minutes: d.inMinutes);
    await _load();
  }

  Future<void> _editTarget() async {
    final d = await _pickDuration(view!.targetMin);
    if (d == null) return;
    await setTarget(date: dateKey(date), minutes: d.inMinutes);
    await _load();
  }

  Future<void> _resetTarget() async {
    await setTarget(date: dateKey(date), minutes: null);
    await _load();
  }

  @override
  Widget build(BuildContext context) {
    final v = view;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Day view'),
        actions: [
          IconButton(
            tooltip: 'Week view',
            icon: const Icon(Icons.calendar_view_week),
            onPressed: () => Navigator.push(
              context,
              MaterialPageRoute(builder: (_) => WeekPage(initialDate: date)),
            ),
          ),
        ],
      ),
      body: ListView(
        padding: const EdgeInsets.all(16.0),
        children: [
          Row(
            children: [
              IconButton(
                tooltip: 'Previous day',
                icon: const Icon(Icons.chevron_left),
                onPressed: () => _goTo(date.subtract(const Duration(days: 1))),
              ),
              Expanded(
                child: DateTimeField(
                  decoration: const InputDecoration(labelText: 'Date'),
                  value: date,
                  dateFormat: DateFormat.yMEd(),
                  mode: DateTimeFieldPickerMode.date,
                  pickerPlatform: DateTimeFieldPickerPlatform.material,
                  initialPickerDateTime: date,
                  onChanged: (d) {
                    if (d != null) _goTo(d);
                  },
                ),
              ),
              IconButton(
                tooltip: 'Next day',
                icon: const Icon(Icons.chevron_right),
                onPressed: () => _goTo(date.add(const Duration(days: 1))),
              ),
            ],
          ),
          const SizedBox(height: 16),
          if (v == null)
            const Center(child: CircularProgressIndicator())
          else ...[
            TimeLog(slices: v.slices, onTapSlice: _editSlice),
            const SizedBox(height: 8),
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton.icon(
                onPressed: _addSlice,
                icon: const Icon(Icons.add),
                label: const Text('Add time'),
              ),
            ),
            if (v.slices.isNotEmpty)
              const Text(
                'Tap a row to correct or delete it',
                style: TextStyle(fontSize: 11, fontStyle: FontStyle.italic),
              ),
            const SizedBox(height: 16),
            DaySummary(
              view: v,
              onTapPause: _editPause,
              onTapTarget: _editTarget,
              onResetTarget: _resetTarget,
            ),
          ],
        ],
      ),
    );
  }
}
