// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:stechuhr/main.dart';
import 'package:stechuhr/src/rust/frb_generated.dart';
import 'package:stechuhr/widgets/buttons.dart';

class MockRustLibApi implements RustLibApi {
  @override
  String crateApiFormatterFormatDuration({required int durationInMinutes}) =>
      '${durationInMinutes}m';

  @override
  Future<void> crateApiFormatterInitApp() async {}

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  setUpAll(() => RustLib.initMock(api: MockRustLibApi()));

  testWidgets('Start/Stop buttons toggle each other', (tester) async {
    tester.view.physicalSize = const Size(375, 812);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    await tester.pumpWidget(const StechuhrApp());

    // The table header also contains "Start"/"Stop", so scope to the buttons.
    Finder buttonFinder(String label) => find.ancestor(
        of: find.text(label),
        matching: find.byType(StyledButton));
    StyledButton button(String label) =>
        tester.widget<StyledButton>(buttonFinder(label));

    expect(button('Start').onPressed, isNotNull);
    expect(button('Stop').onPressed, isNull);

    await tester.tap(buttonFinder('Start'));
    await tester.pump();

    expect(button('Start').onPressed, isNull);
    expect(button('Stop').onPressed, isNotNull);
  });
}
