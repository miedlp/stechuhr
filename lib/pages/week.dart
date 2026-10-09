// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/pages/day.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/util/time.dart';

/// Pause, target, recorded time and difference for each day of a week
/// (Monday to Sunday), plus the sums.
class WeekPage extends StatefulWidget {
  const WeekPage({super.key, required this.initialDate});

  /// Any date in the week to show.
  final DateTime initialDate;

  @override
  State<WeekPage> createState() => _WeekPageState();
}

class _WeekPageState extends State<WeekPage> {
  late DateTime date = widget.initialDate;
  WeekView? view;
  Timer? timer;

  @override
  void initState() {
    super.initState();
    _load();
    // A running interval keeps growing.
    timer = Timer.periodic(const Duration(minutes: 1), (_) => _load());
  }

  @override
  void dispose() {
    timer?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    final shown = date;
    final v = await getWeek(
      date: dateKey(shown),
      nowUnix: nowUnix(),
      utcOffsetSecs: utcOffsetSecs(),
    );
    if (mounted && shown == date) setState(() => view = v);
  }

  void _shiftWeeks(int weeks) {
    setState(() {
      date = DateTime(date.year, date.month, date.day + 7 * weeks);
      view = null;
    });
    _load();
  }

  Future<void> _openDay(String isoDate) async {
    final d = DateTime.parse(isoDate);
    await Navigator.push(
      context,
      MaterialPageRoute(builder: (_) => DayPage(initialDate: d)),
    );
    await _load();
  }

  String _range(WeekView v) {
    final fmt = DateFormat.MMMd();
    return '${fmt.format(DateTime.parse(v.firstDate))} – '
        '${fmt.format(DateTime.parse(v.lastDate))}';
  }

  @override
  Widget build(BuildContext context) {
    final v = view;
    return Scaffold(
      appBar: AppBar(title: const Text('Week view')),
      body: ListView(
        padding: const EdgeInsets.all(16.0),
        children: [
          Row(
            children: [
              IconButton(
                tooltip: 'Previous week',
                icon: const Icon(Icons.chevron_left),
                onPressed: () => _shiftWeeks(-1),
              ),
              Expanded(
                child: Text(
                  v == null ? '' : 'Week ${v.isoWeek}  ·  ${_range(v)}',
                  textAlign: TextAlign.center,
                  style: const TextStyle(fontWeight: FontWeight.bold),
                ),
              ),
              IconButton(
                tooltip: 'Next week',
                icon: const Icon(Icons.chevron_right),
                onPressed: () => _shiftWeeks(1),
              ),
            ],
          ),
          const SizedBox(height: 16),
          if (v == null)
            const Center(child: CircularProgressIndicator())
          else
            _WeekTable(view: v, onTapDay: _openDay),
        ],
      ),
    );
  }
}

class _WeekTable extends StatelessWidget {
  const _WeekTable({required this.view, required this.onTapDay});

  final WeekView view;
  final ValueChanged<String> onTapDay;

  static const _style = TextStyle(fontSize: 11);
  static const _bold = TextStyle(fontSize: 11, fontWeight: FontWeight.bold);

  Widget _row(WeekRowView r, {TextStyle style = _style, VoidCallback? onTap}) {
    Widget cell(
      String text, {
      int flex = 3,
      TextAlign align = TextAlign.right,
    }) => Expanded(
      flex: flex,
      child: Text(text, style: style, textAlign: align),
    );
    return InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 7.0),
        child: Row(
          children: [
            cell(r.label, flex: 3, align: TextAlign.left),
            cell(r.pauseText),
            cell(r.targetText),
            cell(r.workedText),
            cell(r.decimalHoursText, flex: 2),
            cell(r.diffText),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    const header = WeekRowView(
      label: 'Day',
      date: '',
      pauseText: 'Pause',
      targetText: 'Target',
      workedText: 'Recorded',
      diffText: 'Diff',
      decimalHoursText: 'Dec.',
    );
    return Column(
      children: [
        _row(header, style: _bold),
        const Divider(height: 1),
        for (final d in view.days) ...[
          _row(d, onTap: () => onTapDay(d.date)),
          const Divider(height: 1),
        ],
        _row(view.total, style: _bold),
      ],
    );
  }
}
