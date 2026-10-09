// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

// Runs against the real Rust library and a temporary database:
//   flutter test integration_test -d linux

import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import 'package:googleapis_auth/googleapis_auth.dart';

import 'package:stechuhr/main.dart';
import 'package:stechuhr/sync/desktop_account.dart';
import 'package:stechuhr/sync/drive_backend.dart';
import 'package:stechuhr/sync/sync_config.dart';
import 'package:stechuhr/sync/sync_service.dart';
import 'package:stechuhr/src/rust/api/sync.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/src/rust/frb_generated.dart';
import 'package:stechuhr/widgets/buttons.dart';

/// Unix seconds of a local wall-clock time at UTC+1.
int at(int y, int mo, int d, int h, int mi) =>
    DateTime.utc(y, mo, d, h - 1, mi).millisecondsSinceEpoch ~/ 1000;

const offset = 3600;

Future<void> punchAt(bool isIn, int unix) =>
    punch(isIn: isIn, nowUnix: unix, utcOffsetSecs: offset);

Future<DayView> dayAt(String date, int now) =>
    getDay(date: date, nowUnix: now, utcOffsetSecs: offset);

/// The decoded sync document in [text], to build a modified copy.
Map<String, dynamic> remote2(String text) =>
    jsonDecode(text) as Map<String, dynamic>;

class MemoryBackend implements SyncBackend {
  String? content;
  int closed = 0;

  @override
  Future<String?> download() async => content;

  @override
  Future<void> upload(String c) async => content = c;

  @override
  Future<void> close() async => closed++;
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  late Directory tmp;

  setUpAll(() async {
    await RustLib.init();
    tmp = await Directory.systemTemp.createTemp('stechuhr-it-');
    await initStore(dbPath: '${tmp.path}/test.sqlite');
  });

  tearDownAll(() => tmp.delete(recursive: true));

  // The sequence below depends on the order, so it is a single test.
  testWidgets('punches, pause, midnight split, targets and schedule', (
    tester,
  ) async {
    final later = at(2025, 3, 20, 12, 0);

    expect(await isPunchedIn(), isFalse);
    await punchAt(true, at(2025, 3, 12, 8, 0));
    expect(await isPunchedIn(), isTrue);
    await punchAt(false, at(2025, 3, 12, 12, 0));
    await punchAt(true, at(2025, 3, 12, 13, 0));
    await punchAt(false, at(2025, 3, 12, 17, 30));
    await setPause(date: '2025-03-12', minutes: 30);

    var d = await dayAt('2025-03-12', later);
    expect(d.slices.map((s) => '${s.start}-${s.end} ${s.duration}'), [
      '08:00-12:00 04h 00m',
      '13:00-17:30 04h 30m',
    ]);
    expect(d.workedText, '08h 00m');
    expect(d.decimalHoursText, '8.00');
    expect(d.targetText, '07h 24m'); // Wednesday
    expect(d.diffText, '00h 36m');

    // Out after out is rejected and changes nothing.
    await expectLater(
      punchAt(false, at(2025, 3, 12, 18, 0)),
      throwsA(anything),
    );
    expect(await isPunchedIn(), isFalse);

    // 23:00 -> 02:00 is split over two days.
    await punchAt(true, at(2025, 3, 12, 23, 0));
    await punchAt(false, at(2025, 3, 13, 2, 0));
    d = await dayAt('2025-03-12', later);
    expect(d.slices.last.continuesNextDay, isTrue);
    expect(d.workedText, '09h 00m');
    d = await dayAt('2025-03-13', later);
    expect(d.slices.single.fromPreviousDay, isTrue);
    expect(d.workedText, '02h 00m');
    expect(d.diffText, '-05h 24m'); // Thursday target 07h 24m

    // Per-day target override and reset.
    await setTarget(date: '2025-03-13', minutes: 120);
    d = await dayAt('2025-03-13', later);
    expect((d.targetIsOverride, d.diffText), (true, '00h 00m'));
    await setTarget(date: '2025-03-13', minutes: null);
    expect((await dayAt('2025-03-13', later)).targetIsOverride, isFalse);

    // A new schedule applies only from its valid-from date.
    await setTargetSchedule(
      validFrom: '2025-03-14',
      minutes: [480, 480, 480, 480, 480, 0, 0],
    );
    expect((await dayAt('2025-03-12', later)).targetText, '07h 24m');
    expect((await dayAt('2025-03-14', later)).targetText, '08h 00m'); // Friday
    expect(await getTargetSchedule(date: '2025-03-14'), [
      480,
      480,
      480,
      480,
      480,
      0,
      0,
    ]);
    expect(await getTargetSchedule(date: '2025-03-13'), [
      444,
      444,
      444,
      444,
      444,
      0,
      0,
    ]);

    // The week of 2025-03-10..16 sees the above: Wed 12 (9h with the pause),
    // Thu 13 (2h), and the schedule change on Fri 14 (8h target).
    final w = await getWeek(
      date: '2025-03-15',
      nowUnix: later,
      utcOffsetSecs: offset,
    );
    expect((w.isoYear, w.isoWeek), (2025, 11));
    expect((w.firstDate, w.lastDate), ('2025-03-10', '2025-03-16'));
    expect(w.days.map((d) => d.label), [
      'Mon 10',
      'Tue 11',
      'Wed 12',
      'Thu 13',
      'Fri 14',
      'Sat 15',
      'Sun 16',
    ]);
    expect(w.days[2].workedText, '09h 00m');
    expect(w.days[2].pauseText, '00h 30m');
    expect(w.days[3].workedText, '02h 00m');
    expect(w.days[4].targetText, '08h 00m');
    expect(w.total.label, 'Sum');
    expect(w.total.workedText, '11h 00m');
    // Targets: 4 x 07h 24m (Mon-Thu) + 08h (Fri, new schedule) = 37h 36m.
    expect(w.total.targetText, '37h 36m');
    expect(w.total.diffText, '-26h 36m');
    expect(w.total.decimalHoursText, '11.00');
  });

  testWidgets('editing, adding and deleting stretches', (tester) async {
    final now = at(2025, 4, 20, 12, 0);
    Future<void> add(String from, String to) {
      final f = from.split(':').map(int.parse).toList();
      final t = to.split(':').map(int.parse).toList();
      return addInterval(
        startUnix: at(2025, 4, 7, f[0], f[1]),
        startUtcOffsetSecs: offset,
        endUnix: at(2025, 4, 7, t[0], t[1]),
        endUtcOffsetSecs: offset,
      );
    }

    Future<void> update(SliceView s, {int? start, int? end}) => updateInterval(
      inId: s.inId,
      outId: s.outId,
      startUnix: start ?? s.startUnix,
      startUtcOffsetSecs: s.startUtcOffsetSecs,
      endUnix: end ?? s.endUnix,
      endUtcOffsetSecs: (end ?? s.endUnix) == null
          ? null
          : (s.endUtcOffsetSecs ?? offset),
    );

    await add('08:00', '12:00');
    await add('13:00', '17:00');
    var d = await dayAt('2025-04-07', now);
    expect(d.workedText, '08h 00m');

    // Correct a time.
    await update(d.slices[0], end: at(2025, 4, 7, 12, 30));
    d = await dayAt('2025-04-07', now);
    expect(d.slices[0].end, '12:30');
    expect(d.workedText, '08h 30m');

    // An overlap is rejected with a readable reason and changes nothing.
    await expectLater(
      update(d.slices[0], end: at(2025, 4, 7, 14, 0)),
      throwsA(predicate((e) => e.toString().contains('overlap'))),
    );
    expect((await dayAt('2025-04-07', now)).workedText, '08h 30m');

    // Stop before start is rejected too.
    await expectLater(
      update(d.slices[0], start: at(2025, 4, 7, 13, 0)),
      throwsA(anything),
    );

    // Insert a forgotten stretch between the two, then delete it again.
    await add('12:45', '12:55');
    d = await dayAt('2025-04-07', now);
    expect(d.slices.map((s) => s.start), ['08:00', '12:45', '13:00']);
    await deleteInterval(inId: d.slices[1].inId, outId: d.slices[1].outId);
    d = await dayAt('2025-04-07', now);
    expect(d.slices.map((s) => s.start), ['08:00', '13:00']);

    // Make the last stretch running (it is the last one, so this is valid),
    // and stop it again.
    await updateInterval(
      inId: d.slices[1].inId,
      outId: d.slices[1].outId,
      startUnix: d.slices[1].startUnix,
      startUtcOffsetSecs: offset,
      endUnix: null,
      endUtcOffsetSecs: null,
    );
    expect(await isPunchedIn(), isTrue);
    d = await dayAt('2025-04-07', at(2025, 4, 7, 18, 0));
    expect(d.slices.last.running, isTrue);
    expect(d.workedText, '09h 30m'); // 4h30 + 13:00 until the 18:00 "now"
    await update(d.slices.last, end: at(2025, 4, 7, 17, 0));
    expect(await isPunchedIn(), isFalse);
  });

  testWidgets('CSV export and import', (tester) async {
    final now = at(2025, 4, 20, 12, 0);

    final times = await exportTimesCsv();
    final timeLines = times.trim().split('\n');
    expect(timeLines.first, 'start,stop');
    expect(
      timeLines,
      contains('2025-03-12T08:00:00+01:00,2025-03-12T12:00:00+01:00'),
    );
    expect(
      timeLines,
      contains('2025-03-12T23:00:00+01:00,2025-03-13T02:00:00+01:00'),
    );
    expect(
      timeLines,
      contains('2025-04-07T08:00:00+01:00,2025-04-07T12:30:00+01:00'),
    );

    final days = await exportDaysCsv(nowUnix: now, utcOffsetSecs: offset);
    final dayLines = days.trim().split('\n');
    expect(
      dayLines.first,
      'date,weekday,pause,target,recorded,recorded_decimal,difference_to_target',
    );
    // First day through "now", one row each.
    expect(dayLines[1], startsWith('2025-03-12,'));
    expect(dayLines.last, startsWith('2025-04-20,'));
    expect(dayLines.length, 1 + 40);
    expect(dayLines[1], '2025-03-12,Wed,00:30,07:24,09:00,9.00,+01:36');
    expect(dayLines[2], '2025-03-13,Thu,00:00,07:24,02:00,2.00,-05:24');
    // The new schedule from Friday 14th: 8h target.
    expect(dayLines[3], '2025-03-14,Fri,00:00,08:00,00:00,0.00,-08:00');

    // Importing what was just exported changes nothing.
    var summary = await previewTimesCsv(csv: times);
    expect(
      (summary.added, summary.removed, summary.conflicts.length),
      (0, 0, 0),
    );
    expect(summary.unchanged, summary.rows);
    summary = await importTimesCsv(csv: times);
    expect(summary.added, 0);
    expect(await exportTimesCsv(), times);

    String stretch(String day, String from, String to) =>
        '${day}T$from:00+01:00,${day}T$to:00+01:00\n';

    // A new day is added; the other days are not touched.
    summary = await importTimesCsv(
      csv: 'start,stop\n${stretch('2025-05-05', '08:00', '09:00')}',
    );
    expect((summary.added, summary.removed, summary.daysReplaced), (1, 0, 1));
    expect((await dayAt('2025-05-05', now)).workedText, '01h 00m');
    expect((await dayAt('2025-04-07', now)).workedText, '08h 30m');

    // A day in the file is replaced as a whole: changed, added and left out.
    final replace =
        'start,stop\n'
        '${stretch('2025-05-05', '08:00', '09:30')}'
        '${stretch('2025-05-05', '11:00', '12:00')}';
    final preview = await previewTimesCsv(csv: replace);
    expect((preview.rows, preview.daysReplaced), (2, 1));
    expect((preview.added, preview.unchanged, preview.removed), (2, 0, 1));
    expect(
      (await dayAt('2025-05-05', now)).workedText,
      '01h 00m',
      reason: 'preview writes nothing',
    );
    await importTimesCsv(csv: replace);
    expect((await dayAt('2025-05-05', now)).workedText, '02h 30m');

    // Leaving a row out deletes that stretch.
    summary = await importTimesCsv(
      csv: 'start,stop\n${stretch('2025-05-05', '11:00', '12:00')}',
    );
    expect((summary.added, summary.unchanged, summary.removed), (0, 1, 1));
    expect((await dayAt('2025-05-05', now)).slices.single.start, '11:00');
    expect(
      (await dayAt('2025-04-07', now)).workedText,
      '08h 30m',
      reason: 'other days untouched',
    );

    // Any problem aborts everything and lists every faulty row.
    final faulty =
        'start,stop\n'
        '${stretch('2025-05-06', '08:00', '09:00')}'
        '06.05.2025 10:00,2025-05-06T11:00:00+01:00\n'
        '${stretch('2025-05-06', '10:00', '12:00')}'
        '${stretch('2025-05-06', '11:00', '13:00')}';
    summary = await importTimesCsv(csv: faulty);
    expect(summary.conflicts.map((c) => c.line), [3, 5]);
    expect(summary.conflicts[0].reason, contains('invalid start'));
    expect(summary.conflicts[1].reason, contains('overlaps'));
    expect(
      (await dayAt('2025-05-06', now)).slices,
      isEmpty,
      reason: 'the valid rows were not imported either',
    );

    // The exported days file is for spreadsheets and is refused with a hint.
    expect(await detectCsvKind(csv: times), CsvFileKind.times);
    await expectLater(
      detectCsvKind(csv: days),
      throwsA(predicate((e) => e.toString().contains('exported days file'))),
    );
    await expectLater(previewTimesCsv(csv: days), throwsA(anything));
    await expectLater(
      detectCsvKind(csv: 'a,b\n1,2\n'),
      throwsA(predicate((e) => e.toString().contains('date,pause,target'))),
    );

    // Pauses and targets in bulk. Since 14 March the schedule is 08:00 Mon-Fri.
    const good =
        'date,pause,target\n'
        '2025-06-02,00:30,06:00\n'
        '2025-06-03,00:45,\n'
        '2025-06-04,,08:00\n'; // equals the schedule: nothing to set
    const bulk = '${good}oops,00:10,\n';
    expect(await detectCsvKind(csv: bulk), CsvFileKind.days);

    // One malformed row: nothing at all is imported.
    var p = await previewDaysCsv(csv: bulk);
    expect(p.conflicts.single.line, 5);
    var refused = await importDaysCsv(csv: bulk);
    expect(refused.conflicts.single.line, 5);
    expect(
      (await dayAt('2025-06-02', now)).pauseText,
      '00h 00m',
      reason: 'the valid rows were not imported either',
    );

    p = await previewDaysCsv(csv: good);
    expect((p.rows, p.updated, p.unchanged, p.replaced), (3, 2, 1, 0));
    expect(p.conflicts, isEmpty);
    expect(
      (await dayAt('2025-06-02', now)).pauseText,
      '00h 00m',
      reason: 'preview writes nothing',
    );

    await importDaysCsv(csv: good);
    var mon = await dayAt('2025-06-02', now);
    expect(
      (mon.pauseText, mon.targetText, mon.targetIsOverride),
      ('00h 30m', '06h 00m', true),
    );
    var tue = await dayAt('2025-06-03', now);
    expect(
      (tue.pauseText, tue.targetText, tue.targetIsOverride),
      ('00h 45m', '08h 00m', false),
    );
    expect((await dayAt('2025-06-04', now)).targetIsOverride, isFalse);

    // Importing again replaces nothing new; changing a value counts as replaced.
    final again = await importDaysCsv(csv: good);
    expect((again.updated, again.unchanged), (0, 3));
    final changed = await importDaysCsv(
      csv: 'date,pause,target\n2025-06-02,01:00,\n',
    );
    expect((changed.updated, changed.replaced), (1, 1));
    mon = await dayAt('2025-06-02', now);
    expect((mon.pauseText, mon.targetText), ('01h 00m', '06h 00m'));

    // Both kinds show up in the days export.
    final after = await exportDaysCsv(nowUnix: now, utcOffsetSecs: offset);
    expect(
      after.trim().split('\n'),
      contains('2025-06-03,Tue,00:45,08:00,00:00,0.00,-08:00'),
    );
  });

  testWidgets('sync with a shared file, using the real store', (tester) async {
    final now = at(2025, 7, 1, 12, 0);
    final shared = MemoryBackend();

    Future<SyncResult> sync([
      ConflictChoice choice = ConflictChoice.cancel,
    ]) async {
      // A fresh service per run, as the app does; the backend lives on.
      return SyncService(shared).sync(onConflict: (_) async => choice);
    }

    Map<String, dynamic> remote() =>
        jsonDecode(shared.content!) as Map<String, dynamic>;

    final stretchCount = (await exportTimesCsv()).trim().split('\n').length - 1;
    expect(stretchCount, greaterThan(3), reason: 'data from earlier tests');

    // 1. Nothing shared yet: upload. The file is the readable snapshot.
    var r = await sync();
    expect(r.outcome, SyncOutcome.uploaded);
    expect(remote()['format'], 'stechuhr-sync');
    expect(remote()['version'], 1);
    expect((remote()['stretches'] as List).length, stretchCount);
    expect(
      shared.content,
      contains('\n  "stretches"'),
      reason: 'pretty printed',
    );

    // 2. Nothing changed: nothing to do.
    expect((await sync()).outcome, SyncOutcome.upToDate);
    expect((await lastSync())!.message, 'Already up to date');

    // 3. A local change is uploaded.
    await setPause(date: '2025-07-10', minutes: 20);
    r = await sync();
    expect(r.outcome, SyncOutcome.uploaded);
    expect(
      (remote()['days'] as List).map((d) => d['date']),
      contains('2025-07-10'),
    );
    expect((await sync()).outcome, SyncOutcome.upToDate);

    // 4. A change in the shared file (as another device would make it) is
    // downloaded - including a deletion, which a plain merge could not do.
    var doc = remote();
    (doc['stretches'] as List).removeAt(0);
    (doc['days'] as List).add({
      'date': '2025-07-11',
      'pause_min': 10,
      'target_min': null,
    });
    shared.content = jsonEncode(doc);
    r = await sync();
    expect(r.outcome, SyncOutcome.downloaded);
    expect(r.changedLocalData, isTrue);
    expect((await dayAt('2025-07-11', now)).pauseText, '00h 10m');
    expect(
      (await exportTimesCsv()).trim().split('\n').length - 1,
      stretchCount - 1,
    );
    expect((await sync()).outcome, SyncOutcome.upToDate);

    // 5. Both sides changed: nothing happens unless the user chooses.
    await setPause(date: '2025-07-12', minutes: 5); // here
    doc = remote();
    (doc['days'] as List).add({
      'date': '2025-07-13',
      'pause_min': 7,
      'target_min': null,
    });
    shared.content = jsonEncode(doc);
    final before = shared.content;

    r = await sync(ConflictChoice.cancel);
    expect(r.outcome, SyncOutcome.cancelled);
    expect(shared.content, before);
    expect((await dayAt('2025-07-12', now)).pauseText, '00h 05m');
    expect((await dayAt('2025-07-13', now)).pauseText, '00h 00m');

    r = await sync(ConflictChoice.keepDrive);
    expect(r.outcome, SyncOutcome.downloaded);
    expect((await dayAt('2025-07-13', now)).pauseText, '00h 07m');
    expect(
      (await dayAt('2025-07-12', now)).pauseText,
      '00h 00m',
      reason: 'the local change was given up',
    );

    await setPause(date: '2025-07-14', minutes: 9); // here again
    doc = remote();
    (doc['days'] as List).add({
      'date': '2025-07-15',
      'pause_min': 3,
      'target_min': null,
    });
    shared.content = jsonEncode(doc);
    r = await sync(ConflictChoice.keepThisDevice);
    expect(r.outcome, SyncOutcome.uploaded);
    expect(
      (remote()['days'] as List).map((d) => d['date']),
      containsAll(['2025-07-14']),
    );
    expect(
      (remote()['days'] as List).map((d) => d['date']),
      isNot(contains('2025-07-15')),
      reason: 'the Drive change was given up',
    );
    expect((await sync()).outcome, SyncOutcome.upToDate);

    // 6. A file that is not ours is refused and changes nothing.
    final mine = shared.content;
    shared.content = '{"hello": "world"}';
    await expectLater(
      sync(),
      throwsA(
        predicate((e) => e.toString().contains('not a Stechuhr sync file')),
      ),
    );
    shared.content = jsonEncode({...remote2(mine!), 'version': 99});
    await expectLater(
      sync(),
      throwsA(predicate((e) => e.toString().contains('newer version'))),
    );
    expect((await dayAt('2025-07-14', now)).pauseText, '00h 09m');
    expect(shared.closed, greaterThan(0), reason: 'connections are released');
  });

  testWidgets('desktop account: stored credentials mean signed in', (
    tester,
  ) async {
    final account = DesktopSyncAccount(clientId: 'id', clientSecret: 'secret');
    expect(account.configured, isTrue);
    expect(
      DesktopSyncAccount(clientId: '', clientSecret: '').configured,
      isFalse,
    );

    expect(await account.signedInAs(), isNull);
    await expectLater(account.backend(), throwsStateError);

    final credentials = AccessCredentials(
      AccessToken('Bearer', 'access', DateTime.utc(2030)),
      'refresh-token',
      [SyncConfig.driveScope],
    );
    await setMeta(
      key: 'google_desktop_credentials',
      value: jsonEncode(credentials.toJson()),
    );
    expect(await account.signedInAs(), 'Google account');
    final backend = await account.backend();
    expect(backend, isA<DriveBackend>());
    await backend.close();

    await account.signOut();
    expect(await account.signedInAs(), isNull);
    expect(await getMeta(key: 'google_desktop_credentials'), isNull);
  });

  testWidgets('UI: punch in and out, then see it in the day view', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(375, 812);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    await tester.pumpWidget(const StechuhrApp());
    await tester.pumpAndSettle();

    Finder button(String label) => find.ancestor(
      of: find.text(label),
      matching: find.byType(StyledButton),
    );

    await tester.tap(button('Start'));
    await tester.pumpAndSettle();
    await tester.tap(button('Stop'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Day view'));
    await tester.pumpAndSettle();
    expect(find.text('No time recorded on this day'), findsNothing);
    expect(find.text('Recorded'), findsOneWidget);
    expect(find.text('Recorded (decimal)'), findsOneWidget);
  });
}
