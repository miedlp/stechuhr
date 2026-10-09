// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:typed_data';

import 'package:stechuhr/src/rust/api/sync.dart';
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
    nextId = 1;
    failNext = null;
    pauseMin = 0;
    targetOverride = null;
    schedule
      ..clear()
      ..addAll([444, 444, 444, 444, 444, 0, 0]);
    calls.clear();
    planResult = const SyncPlanView(
      action: SyncActionView.upToDate,
      local: SnapshotInfoView(stretches: 0, days: 0),
    );
    meta.clear();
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

  /// Fixed instants for the punches made through the UI: 08:00 and 09:30 at
  /// UTC+2 on an arbitrary day.
  static final unix0800 =
      DateTime.utc(2026, 10, 8, 6, 0).millisecondsSinceEpoch ~/ 1000;
  static final unix0930 = unix0800 + 90 * 60;
  int nextId = 1;

  /// When set, the next add/update/delete fails with this message.
  String? failNext;

  String _hm(int unix, int offset) {
    final d = DateTime.fromMillisecondsSinceEpoch(
      unix * 1000,
      isUtc: true,
    ).add(Duration(seconds: offset));
    return '${d.hour.toString().padLeft(2, '0')}:${d.minute.toString().padLeft(2, '0')}';
  }

  SliceView slice({
    required int inId,
    int? outId,
    required int startUnix,
    int startOffset = 7200,
    int? endUnix,
    int? endOffset,
  }) {
    final minutes = endUnix == null ? 0 : (endUnix - startUnix) ~/ 60;
    return SliceView(
      start: _hm(startUnix, startOffset),
      end: endUnix == null
          ? _hm(startUnix, startOffset)
          : _hm(endUnix, endOffset ?? 7200),
      duration: _f(minutes),
      fromPreviousDay: false,
      continuesNextDay: false,
      running: endUnix == null,
      inId: inId,
      outId: outId,
      startUnix: startUnix,
      startUtcOffsetSecs: startOffset,
      endUnix: endUnix,
      endUtcOffsetSecs: endUnix == null ? null : (endOffset ?? 7200),
    );
  }

  void _maybeFail() {
    final f = failNext;
    if (f != null) {
      failNext = null;
      throw f;
    }
  }

  @override
  Future<void> crateApiTimelogPunch({
    required bool isIn,
    required int nowUnix,
    required int utcOffsetSecs,
  }) async {
    calls.add('punch(${isIn ? 'in' : 'out'})');
    punchedIn = isIn;
    if (isIn) {
      slices.add(slice(inId: nextId++, startUnix: unix0800));
    } else {
      final r = slices.last;
      slices[slices.length - 1] = slice(
        inId: r.inId,
        outId: nextId++,
        startUnix: r.startUnix,
        endUnix: unix0930,
      );
    }
  }

  @override
  Future<void> crateApiTimelogAddInterval({
    required int startUnix,
    required int startUtcOffsetSecs,
    int? endUnix,
    int? endUtcOffsetSecs,
  }) async {
    calls.add(
      'addInterval($startUnix, $startUtcOffsetSecs, $endUnix, $endUtcOffsetSecs)',
    );
    _maybeFail();
    slices.add(
      slice(
        inId: nextId++,
        outId: endUnix == null ? null : nextId++,
        startUnix: startUnix,
        startOffset: startUtcOffsetSecs,
        endUnix: endUnix,
        endOffset: endUtcOffsetSecs,
      ),
    );
  }

  @override
  Future<void> crateApiTimelogUpdateInterval({
    required int inId,
    int? outId,
    required int startUnix,
    required int startUtcOffsetSecs,
    int? endUnix,
    int? endUtcOffsetSecs,
  }) async {
    calls.add(
      'updateInterval($inId, $outId, $startUnix, $startUtcOffsetSecs, $endUnix, $endUtcOffsetSecs)',
    );
    _maybeFail();
    final i = slices.indexWhere((r) => r.inId == inId);
    slices[i] = slice(
      inId: inId,
      outId: outId ?? (endUnix == null ? null : nextId++),
      startUnix: startUnix,
      startOffset: startUtcOffsetSecs,
      endUnix: endUnix,
      endOffset: endUtcOffsetSecs,
    );
    punchedIn = endUnix == null;
  }

  @override
  Future<void> crateApiTimelogDeleteInterval({
    required int inId,
    int? outId,
  }) async {
    calls.add('deleteInterval($inId, $outId)');
    _maybeFail();
    slices.removeWhere((r) => r.inId == inId);
    punchedIn = slices.isNotEmpty && slices.last.running;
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
        row(
          DateTime(monday.year, monday.month, monday.day + i),
          i < 5 ? 444 : 0,
        ),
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

  /// What the next preview/import reports.
  ImportSummary importResult = const ImportSummary(
    rows: 0,
    daysReplaced: 0,
    added: 0,
    unchanged: 0,
    removed: 0,
    conflicts: [],
  );

  /// What the next days preview/import reports.
  DaysImportSummary daysImportResult = const DaysImportSummary(
    rows: 0,
    updated: 0,
    unchanged: 0,
    replaced: 0,
    conflicts: [],
  );

  /// Like the real one: the header decides.
  @override
  Future<CsvFileKind> crateApiTimelogDetectCsvKind({
    required String csv,
  }) async {
    calls.add('detectCsvKind');
    _maybeFail();
    return csv.startsWith('date') ? CsvFileKind.days : CsvFileKind.times;
  }

  @override
  Future<DaysImportSummary> crateApiTimelogPreviewDaysCsv({
    required String csv,
  }) async {
    calls.add('previewDaysCsv($csv)');
    return daysImportResult;
  }

  @override
  Future<DaysImportSummary> crateApiTimelogImportDaysCsv({
    required String csv,
  }) async {
    calls.add('importDaysCsv($csv)');
    return daysImportResult;
  }

  // ---- sync ----

  /// What the next sync plan says.
  SyncPlanView planResult = const SyncPlanView(
    action: SyncActionView.upToDate,
    local: SnapshotInfoView(stretches: 0, days: 0),
  );

  /// Device settings (the real ones live in the database).
  final meta = <String, String>{};

  @override
  Future<SyncPlanView> crateApiSyncSyncPlan({String? remoteJson}) async {
    calls.add('syncPlan(${remoteJson ?? 'no file'})');
    _maybeFail();
    return planResult;
  }

  @override
  Future<String> crateApiSyncSyncSnapshot({
    required int nowUnix,
    required int utcOffsetSecs,
  }) async {
    calls.add('syncSnapshot');
    return 'SNAPSHOT';
  }

  @override
  Future<void> crateApiSyncSyncMarkSynced({required String json}) async {
    calls.add('syncMarkSynced($json)');
  }

  @override
  Future<void> crateApiSyncSyncAcceptRemote({required String json}) async {
    calls.add('syncAcceptRemote($json)');
  }

  @override
  Future<String?> crateApiSyncGetMeta({required String key}) async => meta[key];

  @override
  Future<void> crateApiSyncSetMeta({required String key, String? value}) async {
    if (value == null) {
      meta.remove(key);
    } else {
      meta[key] = value;
    }
  }

  @override
  Future<String> crateApiTimelogExportTimesCsv() async {
    calls.add('exportTimesCsv');
    return 'start,stop\nTIMES\n';
  }

  @override
  Future<String> crateApiTimelogExportDaysCsv({
    required int nowUnix,
    required int utcOffsetSecs,
  }) async {
    calls.add('exportDaysCsv');
    return 'date,weekday\nDAYS\n';
  }

  @override
  Future<ImportSummary> crateApiTimelogPreviewTimesCsv({
    required String csv,
  }) async {
    calls.add('previewTimesCsv($csv)');
    _maybeFail();
    return importResult;
  }

  @override
  Future<ImportSummary> crateApiTimelogImportTimesCsv({
    required String csv,
  }) async {
    calls.add('importTimesCsv($csv)');
    _maybeFail();
    return importResult;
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
  }) async => Int32List.fromList(schedule);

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
