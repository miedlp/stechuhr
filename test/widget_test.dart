// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/main.dart';
import 'package:stechuhr/services/csv_files.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/src/rust/frb_generated.dart';
import 'package:stechuhr/util/time.dart';
import 'package:stechuhr/widgets/buttons.dart';

import 'fake_csv_files.dart';
import 'fake_rust_api.dart';

void main() {
  // flutter_rust_bridge can only be initialised once per isolate, so the fake
  // is shared and reset for every test.
  final api = FakeRustLibApi();
  setUpAll(() => RustLib.initMock(api: api));
  final files = FakeCsvFiles();
  setUp(() {
    api.reset();
    files.reset();
    csvFiles = files;
  });

  Future<void> pumpApp(WidgetTester tester) async {
    tester.view.physicalSize = const Size(375, 812);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const StechuhrApp());
    await tester.pumpAndSettle();
  }

  Finder buttonFinder(String label) =>
      find.ancestor(of: find.text(label), matching: find.byType(StyledButton));
  StyledButton button(WidgetTester tester, String label) =>
      tester.widget<StyledButton>(buttonFinder(label));

  testWidgets('Start/Stop buttons toggle each other', (tester) async {
    await pumpApp(tester);

    expect(button(tester, 'Start').onPressed, isNotNull);
    expect(button(tester, 'Stop').onPressed, isNull);

    await tester.tap(buttonFinder('Start'));
    await tester.pumpAndSettle();

    expect(api.calls, ['punch(in)']);
    expect(button(tester, 'Start').onPressed, isNull);
    expect(button(tester, 'Stop').onPressed, isNotNull);
  });

  testWidgets('Button state follows the stored punch state on startup', (
    tester,
  ) async {
    api.punchedIn = true;
    await pumpApp(tester);

    expect(button(tester, 'Start').onPressed, isNull);
    expect(button(tester, 'Stop').onPressed, isNotNull);
  });

  testWidgets('Home page shows today\'s total and difference', (tester) async {
    await pumpApp(tester);
    await tester.tap(buttonFinder('Start'));
    await tester.pumpAndSettle();
    await tester.tap(buttonFinder('Stop'));
    await tester.pumpAndSettle();

    expect(find.text('Recorded 01h 30m of 07h 24m'), findsOneWidget);
    expect(find.text('Difference to target -05h 54m'), findsOneWidget);
  });

  testWidgets('Day view lists punches and summary values', (tester) async {
    await pumpApp(tester);
    await tester.tap(buttonFinder('Start'));
    await tester.pumpAndSettle();
    await tester.tap(buttonFinder('Stop'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Day view'));
    await tester.pumpAndSettle();

    expect(find.text('08:00'), findsOneWidget);
    expect(find.text('09:30'), findsOneWidget);
    expect(find.text('01h 30m'), findsNWidgets(2)); // row duration + recorded
    expect(find.text('1.50 h'), findsOneWidget);
    expect(find.text('00h 00m'), findsOneWidget); // pause
    expect(find.text('07h 24m'), findsOneWidget); // target
    expect(find.text('-05h 54m'), findsOneWidget); // difference
  });

  testWidgets('Day view shows manually set target and can reset it', (
    tester,
  ) async {
    api.targetOverride = 240;
    await pumpApp(tester);
    await tester.tap(find.text('Day view'));
    await tester.pumpAndSettle();

    expect(find.text('04h 00m'), findsOneWidget);
    expect(find.text('set manually for this day'), findsOneWidget);

    await tester.tap(find.byTooltip('Reset to schedule'));
    await tester.pumpAndSettle();

    expect(api.calls, ['setTarget(null)']);
    expect(find.text('07h 24m'), findsOneWidget);
    expect(find.text('from the daily target schedule'), findsOneWidget);
  });

  testWidgets('Day view navigates between days', (tester) async {
    await pumpApp(tester);
    await tester.tap(buttonFinder('Start'));
    await tester.pumpAndSettle();
    await tester.tap(buttonFinder('Stop'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Day view'));
    await tester.pumpAndSettle();
    expect(find.text('09:30'), findsOneWidget);

    await tester.tap(find.byTooltip('Previous day'));
    await tester.pumpAndSettle();
    expect(find.text('No time recorded on this day'), findsOneWidget);

    await tester.tap(find.byTooltip('Next day'));
    await tester.pumpAndSettle();
    expect(find.text('09:30'), findsOneWidget);
  });

  testWidgets('Schedule page shows weekdays and weekly total', (tester) async {
    await pumpApp(tester);
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Daily Target Schedule'));
    await tester.pumpAndSettle();

    expect(find.text('Monday'), findsOneWidget);
    expect(find.text('Sunday'), findsOneWidget);
    expect(find.text('37h 00m'), findsOneWidget);

    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(api.calls.single, startsWith('setTargetSchedule('));
  });

  testWidgets('Week view lists all seven days and the sum', (tester) async {
    await pumpApp(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Week view'));
    await tester.pumpAndSettle();

    expect(find.textContaining('Week 41'), findsOneWidget);
    final now = DateTime.now();
    for (var i = 0; i < 7; i++) {
      final day = DateTime(
        now.year,
        now.month,
        now.day - (now.weekday - 1) + i,
      );
      expect(find.text(DateFormat('E d').format(day)), findsOneWidget);
    }
    expect(find.text('Sum'), findsOneWidget);
    expect(find.text('07h 24m'), findsNWidgets(5)); // Mon-Fri targets
    expect(find.text('37h 00m'), findsOneWidget); // weekly target in the sum
    expect(find.text('-37h 00m'), findsOneWidget); // weekly difference
  });

  testWidgets('Week view: tapping a day opens it in the day view', (
    tester,
  ) async {
    await pumpApp(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Week view'));
    await tester.pumpAndSettle();

    await tester.tap(
      find.text(
        DateFormat('E d').format(
          DateTime.now().subtract(Duration(days: DateTime.now().weekday - 1)),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Day view'), findsOneWidget); // app bar title
    expect(find.text('Recorded (decimal)'), findsOneWidget);
  });

  testWidgets('Day view links to the week of the shown day', (tester) async {
    await pumpApp(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Day view'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Previous day'));
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Week view'));
    await tester.pumpAndSettle();

    final prev = DateTime.now().subtract(const Duration(days: 1));
    expect(api.calls.last, 'getWeek(${dateKey(prev)})');
    expect(find.text('Sum'), findsOneWidget);
  });

  testWidgets('Week view navigates between weeks', (tester) async {
    await pumpApp(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Week view'));
    await tester.pumpAndSettle();
    final today = DateTime.now();

    await tester.tap(find.byTooltip('Previous week'));
    await tester.pumpAndSettle();
    expect(
      api.calls.last,
      'getWeek(${dateKey(DateTime(today.year, today.month, today.day - 7))})',
    );

    await tester.tap(find.byTooltip('Next week'));
    await tester.pumpAndSettle();
    expect(api.calls.last, 'getWeek(${dateKey(today)})');
  });

  group('Editing times in the day view', () {
    // One finished stretch 08:00-09:30 and the day view open.
    Future<void> openDayWithOneStretch(WidgetTester tester) async {
      await pumpApp(tester);
      await tester.tap(buttonFinder('Start'));
      await tester.pumpAndSettle();
      await tester.tap(buttonFinder('Stop'));
      await tester.pumpAndSettle();
      api.calls.clear();
      await tester.tap(find.widgetWithText(OutlinedButton, 'Day view'));
      await tester.pumpAndSettle();
    }

    // "Start"/"Stop" also appear in the log table's header behind the dialog.
    Finder inDialog(String text) => find.descendant(
      of: find.byType(AlertDialog),
      matching: find.text(text),
    );

    final s0800 = FakeRustLibApi.unix0800;
    final s0930 = FakeRustLibApi.unix0930;

    testWidgets('saving without changes keeps the exact stored times', (
      tester,
    ) async {
      await openDayWithOneStretch(tester);

      await tester.tap(find.text('08:00'));
      await tester.pumpAndSettle();
      expect(find.text('Edit time'), findsOneWidget);

      // Open and confirm both pickers without changing anything.
      await tester.tap(find.byKey(const Key('start-date')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('start-time')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(api.calls, ['updateInterval(1, 2, $s0800, 7200, $s0930, 7200)']);
    });

    testWidgets('changing the stop time sends the new time', (tester) async {
      await openDayWithOneStretch(tester);
      await tester.tap(find.text('08:00'));
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const Key('end-time')));
      await tester.pumpAndSettle();
      await tester.tap(find.byIcon(Icons.keyboard_outlined));
      await tester.pumpAndSettle();
      final fields = find.byType(TextField);
      await tester.enterText(fields.at(0), '10');
      await tester.enterText(fields.at(1), '15');
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      // Start untouched; stop is the phone's local 10:15 on the shown date,
      // which the dialog showed in the punch's own offset (UTC+2).
      final call = api.calls.single;
      expect(call, startsWith('updateInterval(1, 2, $s0800, 7200, '));
      final stop = DateTime(2026, 10, 8, 10, 15);
      expect(
        call,
        endsWith(
          ', ${stop.millisecondsSinceEpoch ~/ 1000}, ${stop.timeZoneOffset.inSeconds})',
        ),
      );
    });

    testWidgets('the dialog has separate date and time buttons', (
      tester,
    ) async {
      await openDayWithOneStretch(tester);
      await tester.tap(find.text('08:00'));
      await tester.pumpAndSettle();

      for (final k in ['start-date', 'start-time', 'end-date', 'end-time']) {
        expect(find.byKey(Key(k)), findsOneWidget, reason: k);
      }
      expect(
        find.descendant(
          of: find.byKey(const Key('start-time')),
          matching: find.text('08:00'),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.byKey(const Key('end-time')),
          matching: find.text('09:30'),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.byKey(const Key('end-date')),
          matching: find.text('10/8/2026'),
        ),
        findsOneWidget,
      );
    });

    testWidgets('changing only the stop date keeps its time', (tester) async {
      await openDayWithOneStretch(tester);
      await tester.tap(find.text('08:00'));
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const Key('end-date')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('9')); // October 9th
      await tester.pumpAndSettle();
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      final stop = DateTime(2026, 10, 9, 9, 30);
      expect(
        api.calls.single,
        startsWith('updateInterval(1, 2, $s0800, 7200, '),
      );
      expect(
        api.calls.single,
        endsWith(
          ', ${stop.millisecondsSinceEpoch ~/ 1000}, ${stop.timeZoneOffset.inSeconds})',
        ),
      );
    });

    testWidgets('cancel changes nothing', (tester) async {
      await openDayWithOneStretch(tester);
      await tester.tap(find.text('08:00'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();

      expect(api.calls, isEmpty);
      expect(find.text('Edit time'), findsNothing);
    });

    testWidgets('deleting asks for confirmation', (tester) async {
      await openDayWithOneStretch(tester);
      await tester.tap(find.text('08:00'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Delete'));
      await tester.pumpAndSettle();
      expect(find.text('Delete this time?'), findsOneWidget);
      await tester.tap(find.text('Keep'));
      await tester.pumpAndSettle();
      expect(api.calls, isEmpty);
      expect(find.text('Edit time'), findsOneWidget);

      await tester.tap(find.text('Delete'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(TextButton, 'Delete').last);
      await tester.pumpAndSettle();

      expect(api.calls, ['deleteInterval(1, 2)']);
      expect(find.text('No time recorded on this day'), findsOneWidget);
    });

    testWidgets('a stretch can be marked as still running', (tester) async {
      await openDayWithOneStretch(tester);
      await tester.tap(find.text('08:00'));
      await tester.pumpAndSettle();

      await tester.tap(find.byType(Switch));
      await tester.pumpAndSettle();
      expect(inDialog('Stop'), findsNothing, reason: 'no stop while running');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(api.calls, ['updateInterval(1, 2, $s0800, 7200, null, null)']);
      expect(find.text('running'), findsOneWidget);
    });

    testWidgets('adding a time offers 08:00-09:00 on the shown day', (
      tester,
    ) async {
      await openDayWithOneStretch(tester);
      await tester.tap(find.text('Add time'));
      await tester.pumpAndSettle();
      expect(find.text('Add time'), findsNWidgets(2)); // button + dialog title
      expect(find.text('Delete'), findsNothing);

      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      final today = DateTime.now();
      final start = DateTime(today.year, today.month, today.day, 8);
      final end = DateTime(today.year, today.month, today.day, 9);
      int u(DateTime d) => d.millisecondsSinceEpoch ~/ 1000;
      expect(
        api.calls.single,
        'addInterval(${u(start)}, ${start.timeZoneOffset.inSeconds}, '
        '${u(end)}, ${end.timeZoneOffset.inSeconds})',
      );
      expect(find.text('Duration'), findsOneWidget);
      expect(find.text('01h 00m'), findsOneWidget);
    });

    testWidgets('a rejected edit shows the reason and keeps the list', (
      tester,
    ) async {
      await openDayWithOneStretch(tester);
      api.failNext = 'the times would overlap other punches';
      await tester.tap(find.text('08:00'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();

      expect(
        find.text('the times would overlap other punches'),
        findsOneWidget,
      );
      expect(find.text('09:30'), findsOneWidget);
    });
  });

  group('CSV export and import', () {
    Future<void> chooseFromDrawer(WidgetTester tester, String entry) async {
      await tester.tap(find.byTooltip('Settings'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(entry));
      await tester.pumpAndSettle();
    }

    /// Drawer -> Import CSV -> read the help -> Choose file...
    Future<void> startImport(WidgetTester tester) async {
      await chooseFromDrawer(tester, 'Import CSV');
      await tester.tap(find.text('Choose file…'));
      await tester.pumpAndSettle();
    }

    testWidgets('export saves a times file and a days file', (tester) async {
      await pumpApp(tester);
      await chooseFromDrawer(tester, 'Export CSV');

      final today = dateKey(DateTime.now());
      expect(files.saved.map((e) => e.key), [
        'stechuhr-times-$today.csv',
        'stechuhr-days-$today.csv',
      ]);
      expect(files.saved[0].value, 'start,stop\nTIMES\n');
      expect(files.saved[1].value, 'date,weekday\nDAYS\n');
      expect(find.text('Exported times and days'), findsOneWidget);
    });

    testWidgets('cancelling the first save dialog stops the export', (
      tester,
    ) async {
      files.saveAnswers = [false];
      await pumpApp(tester);
      await chooseFromDrawer(tester, 'Export CSV');

      expect(files.dialogTitles, ['Save times (1 of 2)']);
      expect(files.saved, isEmpty);
      expect(find.textContaining('Exported'), findsNothing);
    });

    testWidgets('cancelling the second one keeps the times file', (
      tester,
    ) async {
      files.saveAnswers = [true, false];
      await pumpApp(tester);
      await chooseFromDrawer(tester, 'Export CSV');

      expect(files.saved.length, 1);
      expect(find.text('Exported times only'), findsOneWidget);
    });

    testWidgets('import shows what is replaced and then imports', (
      tester,
    ) async {
      files.pickAnswer = 'start,stop\nROWS\n';
      api.importResult = const ImportSummary(
        rows: 5,
        daysReplaced: 2,
        added: 3,
        unchanged: 1,
        removed: 2,
        conflicts: [],
      );
      await pumpApp(tester);
      await startImport(tester);

      expect(find.text('Import times'), findsOneWidget);
      expect(find.text('5 rows in the file, covering 2 days:'), findsOneWidget);
      expect(find.text('• 3 stretches will be added'), findsOneWidget);
      expect(find.text('• 1 are already in the app'), findsOneWidget);
      expect(
        find.textContaining(
          '2 existing stretches on these days are not in the file and will be DELETED',
        ),
        findsOneWidget,
      );
      expect(find.textContaining('replaced as a whole'), findsOneWidget);
      // Nothing written yet.
      expect(api.calls.where((c) => c.startsWith('importTimesCsv')), isEmpty);

      await tester.tap(find.text('Import'));
      await tester.pumpAndSettle();

      expect(api.calls.last, 'importTimesCsv(start,stop\nROWS\n)');
      expect(find.text('Imported 3 times, deleted 2'), findsOneWidget);
    });

    testWidgets('no deletion line when nothing is removed', (tester) async {
      files.pickAnswer = 'start,stop\n';
      api.importResult = const ImportSummary(
        rows: 1,
        daysReplaced: 1,
        added: 1,
        unchanged: 0,
        removed: 0,
        conflicts: [],
      );
      await pumpApp(tester);
      await startImport(tester);

      expect(find.textContaining('DELETED'), findsNothing);
    });

    testWidgets('a file with problems imports nothing and lists every row', (
      tester,
    ) async {
      files.pickAnswer = 'start,stop\nROWS\n';
      api.importResult = const ImportSummary(
        rows: 4,
        daysReplaced: 0,
        added: 0,
        unchanged: 0,
        removed: 0,
        conflicts: [
          ImportConflictView(
            line: 2,
            text: '08.10.2026 08:00,2026-10-08T12:00:00+02:00',
            reason: "invalid start: '08.10.2026 08:00' is not a timestamp",
          ),
          ImportConflictView(
            line: 5,
            text: '2026-10-08T11:00:00+02:00,',
            reason: 'overlaps the stretch in line 3',
          ),
        ],
      );
      await pumpApp(tester);
      await startImport(tester);

      expect(find.text('Nothing was imported'), findsOneWidget);
      expect(find.textContaining('These 2 rows have problems'), findsOneWidget);
      expect(find.textContaining('Line 2: invalid start'), findsOneWidget);
      expect(
        find.textContaining('08.10.2026 08:00,2026-10-08T12:00:00+02:00'),
        findsOneWidget,
      );
      expect(
        find.textContaining('Line 5: overlaps the stretch in line 3'),
        findsOneWidget,
      );
      // No confirmation to give: there is nothing to import.
      expect(find.text('Import times'), findsNothing);
      expect(find.text('Import'), findsNothing);
      expect(api.calls.where((c) => c.startsWith('importTimesCsv')), isEmpty);

      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
      expect(find.text('Nothing was imported'), findsNothing);
    });

    testWidgets('a single problem is worded in the singular', (tester) async {
      files.pickAnswer = 'date,pause,target\nROWS\n';
      api.daysImportResult = const DaysImportSummary(
        rows: 2,
        updated: 1,
        unchanged: 0,
        replaced: 0,
        conflicts: [
          ImportConflictView(
            line: 3,
            text: 'nope,00:10,',
            reason: "'nope' is not a date like 2026-10-08",
          ),
        ],
      );
      await pumpApp(tester);
      await startImport(tester);

      expect(find.textContaining('This row has a problem'), findsOneWidget);
      expect(find.textContaining('Line 3:'), findsOneWidget);
      expect(api.calls.where((c) => c.startsWith('importDaysCsv')), isEmpty);
    });

    testWidgets('cancelling the preview imports nothing', (tester) async {
      files.pickAnswer = 'start,stop\n';
      api.importResult = const ImportSummary(
        rows: 1,
        daysReplaced: 1,
        added: 1,
        unchanged: 0,
        removed: 0,
        conflicts: [],
      );
      await pumpApp(tester);
      await startImport(tester);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();

      expect(api.calls.where((c) => c.startsWith('importTimesCsv')), isEmpty);
      expect(find.textContaining('Imported'), findsNothing);
    });

    testWidgets('a file that changes nothing offers only to close', (
      tester,
    ) async {
      files.pickAnswer = 'start,stop\n';
      api.importResult = const ImportSummary(
        rows: 3,
        daysReplaced: 1,
        added: 0,
        unchanged: 3,
        removed: 0,
        conflicts: [],
      );
      await pumpApp(tester);
      await startImport(tester);

      expect(find.text('• 3 are already in the app'), findsOneWidget);
      expect(find.text('Import'), findsNothing);
      expect(find.text('Close'), findsOneWidget);
    });

    testWidgets('cancelling the file dialog does nothing', (tester) async {
      files.pickAnswer = null;
      await pumpApp(tester);
      await startImport(tester);

      expect(api.calls, isEmpty);
      expect(find.text('Import times'), findsNothing);
    });

    testWidgets('the help explains both formats before any file is chosen', (
      tester,
    ) async {
      await pumpApp(tester);
      await chooseFromDrawer(tester, 'Import CSV');

      expect(find.text('Import CSV'), findsOneWidget);
      expect(files.dialogTitles, isEmpty, reason: 'no file dialog yet');
      // Both headers, with examples, and the key rules.
      expect(
        find.textContaining('start,stop\n2026-10-08T08:00:00+02:00'),
        findsOneWidget,
      );
      expect(
        find.textContaining('date,pause,target\n2026-10-05,00:30,07:24'),
        findsOneWidget,
      );
      expect(find.textContaining('Leave stop empty'), findsOneWidget);
      expect(find.textContaining('replaced as a whole'), findsOneWidget);
      expect(
        find.textContaining('A stretch belongs to the day it starts on'),
        findsOneWidget,
      );
      expect(
        find.textContaining(
          'nothing is imported and all faulty rows are listed',
        ),
        findsOneWidget,
      );
      expect(
        find.textContaining('An empty cell keeps the current value'),
        findsOneWidget,
      );
      expect(
        find.textContaining('exported days file is for spreadsheets only'),
        findsOneWidget,
      );

      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(files.dialogTitles, isEmpty);
      expect(find.text('Import CSV'), findsNothing);
    });

    testWidgets('a pauses and targets file gets its own preview', (
      tester,
    ) async {
      files.pickAnswer = 'date,pause,target\n2026-10-05,00:30,07:24\n';
      api.daysImportResult = const DaysImportSummary(
        rows: 4,
        updated: 3,
        unchanged: 1,
        replaced: 2,
        conflicts: [],
      );
      await pumpApp(tester);
      await startImport(tester);

      expect(find.text('Import pauses and targets'), findsOneWidget);
      expect(find.text('4 rows in the file:'), findsOneWidget);
      expect(find.text('• 3 days will be updated'), findsOneWidget);
      expect(
        find.textContaining('2 of them replace an existing pause'),
        findsOneWidget,
      );
      expect(
        find.text('• 1 days already have these values, unchanged'),
        findsOneWidget,
      );
      expect(api.calls.where((c) => c.startsWith('importDaysCsv')), isEmpty);

      await tester.tap(find.text('Update 3'));
      await tester.pumpAndSettle();

      expect(api.calls.last, startsWith('importDaysCsv(date,pause,target'));
      expect(find.text('Updated 3 days'), findsOneWidget);
    });

    testWidgets(
      'a pauses and targets file that changes nothing offers only to close',
      (tester) async {
        files.pickAnswer = 'date,pause,target\n';
        api.daysImportResult = const DaysImportSummary(
          rows: 2,
          updated: 0,
          unchanged: 2,
          replaced: 0,
          conflicts: [],
        );
        await pumpApp(tester);
        await startImport(tester);

        expect(find.text('Close'), findsOneWidget);
        expect(find.textContaining('Update '), findsNothing);
      },
    );

    testWidgets('an unusable file shows the reason', (tester) async {
      files.pickAnswer = 'date,weekday\n';
      api.failNext = 'cannot read the CSV file: expected the header start,stop';
      await pumpApp(tester);
      await startImport(tester);

      expect(find.text('Cannot import this file'), findsOneWidget);
      expect(find.textContaining('cannot read the CSV file'), findsOneWidget);
      expect(find.text('Import times'), findsNothing);
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
      expect(find.text('Cannot import this file'), findsNothing);
    });
  });
}
