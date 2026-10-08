// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/main.dart';
import 'package:stechuhr/src/rust/frb_generated.dart';
import 'package:stechuhr/util/time.dart';
import 'package:stechuhr/widgets/buttons.dart';

import 'fake_rust_api.dart';

void main() {
  // flutter_rust_bridge can only be initialised once per isolate, so the fake
  // is shared and reset for every test.
  final api = FakeRustLibApi();
  setUpAll(() => RustLib.initMock(api: api));
  setUp(api.reset);

  Future<void> pumpApp(WidgetTester tester) async {
    tester.view.physicalSize = const Size(375, 812);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const StechuhrApp());
    await tester.pumpAndSettle();
  }

  Finder buttonFinder(String label) => find.ancestor(
      of: find.text(label), matching: find.byType(StyledButton));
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

  testWidgets('Button state follows the stored punch state on startup',
      (tester) async {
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

  testWidgets('Day view shows manually set target and can reset it',
      (tester) async {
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
      final day = DateTime(now.year, now.month, now.day - (now.weekday - 1) + i);
      expect(find.text(DateFormat('E d').format(day)), findsOneWidget);
    }
    expect(find.text('Sum'), findsOneWidget);
    expect(find.text('07h 24m'), findsNWidgets(5)); // Mon-Fri targets
    expect(find.text('37h 00m'), findsOneWidget); // weekly target in the sum
    expect(find.text('-37h 00m'), findsOneWidget); // weekly difference
  });

  testWidgets('Week view: tapping a day opens it in the day view',
      (tester) async {
    await pumpApp(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Week view'));
    await tester.pumpAndSettle();

    await tester.tap(find.text(DateFormat('E d').format(
        DateTime.now().subtract(Duration(days: DateTime.now().weekday - 1)))));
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
    expect(api.calls.last,
        'getWeek(${dateKey(DateTime(today.year, today.month, today.day - 7))})');

    await tester.tap(find.byTooltip('Next week'));
    await tester.pumpAndSettle();
    expect(api.calls.last, 'getWeek(${dateKey(today)})');
  });
}
