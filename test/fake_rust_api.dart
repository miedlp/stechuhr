// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:typed_data';

import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/src/rust/frb_generated.dart';
import 'package:stechuhr/util/time.dart';

/// In-memory stand-in for the Rust backend, enough to drive the UI in widget
/// tests. The real backend is covered by the Rust unit tests and by the
/// integration test.
class FakeRustLibApi implements RustLibApi {
  bool punchedIn = false;
  final List<SliceView> slices = [];
  int pauseMin = 0;
  int? targetOverride;
  final List<int> schedule = [444, 444, 444, 444, 444, 0, 0];
  final calls = <String>[];

  void reset() {
    punchedIn = false;
    slices.clear();
    pauseMin = 0;
    targetOverride = null;
    schedule
      ..clear()
      ..addAll([444, 444, 444, 444, 444, 0, 0]);
    calls.clear();
  }

  @override
  String crateApiFormatterFormatDuration({required int durationInMinutes}) {
    final m = durationInMinutes.abs();
    final sign = durationInMinutes < 0 ? '-' : '';
    return '$sign${(m ~/ 60).toString().padLeft(2, '0')}h ${(m % 60).toString().padLeft(2, '0')}m';
  }

  String _f(int m) => crateApiFormatterFormatDuration(durationInMinutes: m);

  @override
  Future<void> crateApiFormatterInitApp() async {}

  @override
  Future<bool> crateApiTimelogIsPunchedIn() async => punchedIn;

  @override
  Future<void> crateApiTimelogPunch({
    required bool isIn,
    required int nowUnix,
    required int utcOffsetSecs,
  }) async {
    calls.add('punch(${isIn ? 'in' : 'out'})');
    punchedIn = isIn;
    if (isIn) {
      slices.add(const SliceView(
          start: '08:00', end: '08:00', duration: '00h 00m',
          fromPreviousDay: false, continuesNextDay: false, running: true));
    } else {
      slices[slices.length - 1] = const SliceView(
          start: '08:00', end: '09:30', duration: '01h 30m',
          fromPreviousDay: false, continuesNextDay: false, running: false);
    }
  }

  @override
  Future<DayView> crateApiTimelogGetDay({
    required String date,
    required int nowUnix,
    required int utcOffsetSecs,
  }) async {
    // Punches always happen "today"; any other day is empty.
    final isToday = date == dateKey(DateTime.now());
    final shown = isToday ? slices : <SliceView>[];
    final target = targetOverride ?? 444;
    final worked = shown.isEmpty ? 0 : 90;
    final w = (worked - pauseMin).clamp(0, 1 << 30);
    return DayView(
      slices: List.of(shown),
      pauseMin: pauseMin,
      targetMin: target,
      targetIsOverride: targetOverride != null,
      workedMin: w,
      diffMin: w - target,
      pauseText: _f(pauseMin),
      targetText: _f(target),
      workedText: _f(w),
      diffText: _f(w - target),
      decimalHoursText: (w / 60).toStringAsFixed(2),
    );
  }

  /// Seven empty days starting on the Monday of the week containing [date].
  @override
  Future<WeekView> crateApiTimelogGetWeek({
    required String date,
    required int nowUnix,
    required int utcOffsetSecs,
  }) async {
    calls.add('getWeek($date)');
    final d = DateTime.parse(date);
    final monday = DateTime(d.year, d.month, d.day - (d.weekday - 1));
    WeekRowView row(DateTime day, int target) => WeekRowView(
          label: DateFormat('E d').format(day),
          date: dateKey(day),
          pauseText: _f(0),
          targetText: _f(target),
          workedText: _f(0),
          diffText: _f(-target),
          decimalHoursText: '0.00',
        );
    final days = [
      for (var i = 0; i < 7; i++)
        row(DateTime(monday.year, monday.month, monday.day + i),
            i < 5 ? 444 : 0)
    ];
    final sunday = DateTime(monday.year, monday.month, monday.day + 6);
    return WeekView(
      isoWeek: 41,
      isoYear: 2026,
      firstDate: dateKey(monday),
      lastDate: dateKey(sunday),
      days: days,
      total: WeekRowView(
        label: 'Sum',
        date: '',
        pauseText: _f(0),
        targetText: _f(5 * 444),
        workedText: _f(0),
        diffText: _f(-5 * 444),
        decimalHoursText: '0.00',
      ),
    );
  }

  @override
  Future<void> crateApiTimelogSetPause({
    required String date,
    required int minutes,
  }) async {
    calls.add('setPause($minutes)');
    pauseMin = minutes;
  }

  @override
  Future<void> crateApiTimelogSetTarget({
    required String date,
    int? minutes,
  }) async {
    calls.add('setTarget($minutes)');
    targetOverride = minutes;
  }

  @override
  Future<Int32List> crateApiTimelogGetTargetSchedule({
    required String date,
  }) async =>
      Int32List.fromList(schedule);

  @override
  Future<void> crateApiTimelogSetTargetSchedule({
    required String validFrom,
    required List<int> minutes,
  }) async {
    calls.add('setTargetSchedule($validFrom, $minutes)');
    schedule
      ..clear()
      ..addAll(minutes);
  }

  @override
  Future<void> crateApiTimelogInitStore({required String dbPath}) async {}

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
