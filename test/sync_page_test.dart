// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:stechuhr/main.dart';
import 'package:stechuhr/src/rust/api/sync.dart';
import 'package:stechuhr/src/rust/frb_generated.dart';
import 'package:stechuhr/sync/sync_account.dart';
import 'package:stechuhr/widgets/buttons.dart';

import 'fake_rust_api.dart';
import 'fake_sync.dart';

void main() {
  final api = FakeRustLibApi();
  setUpAll(() => RustLib.initMock(api: api));

  late FakeSyncAccount account;
  setUp(() {
    api.reset();
    account = FakeSyncAccount(user: 'me@example.com');
    syncAccount = account;
  });

  Future<void> openSyncPage(WidgetTester tester) async {
    tester.view.physicalSize = const Size(375, 812);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(const StechuhrApp());
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Google Drive Sync'));
    await tester.pumpAndSettle();
  }

  // Buttons with an icon are subclasses, so match by "is a button".
  Finder button(String label) => find.ancestor(
    of: find.text(label),
    matching: find.byWidgetPredicate((w) => w is ButtonStyleButton),
  );
  bool enabled(WidgetTester tester, String label) =>
      tester.widget<ButtonStyleButton>(button(label)).onPressed != null;

  SyncPlanView plan(
    SyncActionView action, {
    int local = 3,
    int? remote,
    String? exportedAt,
  }) => SyncPlanView(
    action: action,
    local: SnapshotInfoView(
      stretches: local,
      days: 1,
      latestStretch: '2026-10-08T08:00:00+02:00',
    ),
    remote: remote == null
        ? null
        : SnapshotInfoView(
            exportedAt: exportedAt,
            stretches: remote,
            days: 2,
            latestStretch: '2026-10-09T09:00:00+02:00',
          ),
  );

  testWidgets('is reachable from the settings drawer', (tester) async {
    await openSyncPage(tester);
    expect(find.text('Google Drive Sync'), findsOneWidget); // app bar
    expect(find.text('Signed in as me@example.com'), findsOneWidget);
  });

  testWidgets('says so where syncing is not available', (tester) async {
    syncAccount = null;
    await openSyncPage(tester);
    expect(
      find.text('Syncing is not available on this platform.'),
      findsOneWidget,
    );
  });

  testWidgets('explains what is missing without client ids', (tester) async {
    syncAccount = FakeSyncAccount(configured: false);
    await openSyncPage(tester);
    expect(find.textContaining('--dart-define=GOOGLE_FAKE_ID'), findsOneWidget);
    expect(find.text('Sync now'), findsNothing);
    expect(find.text('Sign in'), findsNothing);
  });

  testWidgets('sign in, then sync is possible; sign out undoes it', (
    tester,
  ) async {
    account.user = null;
    await openSyncPage(tester);
    expect(find.text('Not signed in'), findsOneWidget);
    expect(enabled(tester, 'Sync now'), isFalse);

    await tester.tap(button('Sign in'));
    await tester.pumpAndSettle();
    expect(account.calls, ['signIn']);
    expect(find.text('Signed in as me@example.com'), findsOneWidget);
    expect(enabled(tester, 'Sync now'), isTrue);

    await tester.tap(button('Sign out'));
    await tester.pumpAndSettle();
    expect(account.calls, ['signIn', 'signOut']);
    expect(find.text('Not signed in'), findsOneWidget);
    expect(enabled(tester, 'Sync now'), isFalse);
  });

  testWidgets('a failed or cancelled sign-in is shown', (tester) async {
    account.user = null;
    account.signInError = 'sign-in was cancelled';
    await openSyncPage(tester);
    await tester.tap(button('Sign in'));
    await tester.pumpAndSettle();

    expect(find.text('sign-in was cancelled'), findsOneWidget);
    expect(find.text('Not signed in'), findsOneWidget);
    expect(enabled(tester, 'Sign in'), isTrue, reason: 'can try again');
  });

  testWidgets('uploads when only this device changed', (tester) async {
    api.planResult = plan(SyncActionView.upload, local: 3);
    await openSyncPage(tester);
    await tester.tap(button('Sync now'));
    await tester.pumpAndSettle();

    expect(account.shared.content, 'SNAPSHOT');
    expect(api.calls, contains('syncMarkSynced(SNAPSHOT)'));
    expect(
      find.textContaining('Uploaded 3 times to Google Drive'),
      findsNWidgets(2),
      reason: 'snackbar and last-sync line',
    );
    expect(find.textContaining('Last sync:'), findsOneWidget);
    expect(account.shared.closed, 1);
  });

  testWidgets('downloads when only Google Drive changed', (tester) async {
    account.shared.content = 'REMOTE';
    api.planResult = plan(SyncActionView.download, remote: 5);
    await openSyncPage(tester);
    await tester.tap(button('Sync now'));
    await tester.pumpAndSettle();

    expect(api.calls, ['syncPlan(REMOTE)', 'syncAcceptRemote(REMOTE)']);
    expect(account.shared.content, 'REMOTE', reason: 'nothing uploaded');
    expect(
      find.textContaining('Downloaded 5 times from Google Drive'),
      findsNWidgets(2),
    );
  });

  testWidgets('does nothing but remember when already up to date', (
    tester,
  ) async {
    account.shared.content = 'SAME';
    api.planResult = plan(SyncActionView.upToDate, remote: 3);
    await openSyncPage(tester);
    await tester.tap(button('Sync now'));
    await tester.pumpAndSettle();

    expect(api.calls, ['syncPlan(SAME)', 'syncMarkSynced(SAME)']);
    expect(account.shared.log, ['download']);
    expect(find.textContaining('Already up to date'), findsNWidgets(2));
  });

  group('conflict', () {
    Future<void> startConflictingSync(WidgetTester tester) async {
      account.shared.content = 'REMOTE';
      api.planResult = plan(
        SyncActionView.conflict,
        local: 3,
        remote: 7,
        exportedAt: '2026-10-09T12:00:00+02:00',
      );
      await openSyncPage(tester);
      await tester.tap(button('Sync now'));
      // The busy indicator behind the dialog never settles: pump frames.
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
    }

    testWidgets('shows what each side has', (tester) async {
      await startConflictingSync(tester);

      expect(find.text('Both changed'), findsOneWidget);
      expect(
        find.textContaining('3 times (latest time 2026-10-08), 1 days'),
        findsOneWidget,
      );
      expect(
        find.textContaining('7 times (latest time 2026-10-09), 2 days'),
        findsOneWidget,
      );
      expect(
        find.textContaining('saved 2026-10-09T12:00:00+02:00'),
        findsOneWidget,
      );
      // Nothing happened yet.
      expect(api.calls, ['syncPlan(REMOTE)']);
      expect(account.shared.content, 'REMOTE');
    });

    testWidgets('keep this device overwrites Google Drive', (tester) async {
      await startConflictingSync(tester);
      await tester.tap(find.text('Keep this device'));
      await tester.pumpAndSettle();

      expect(account.shared.content, 'SNAPSHOT');
      expect(api.calls, contains('syncMarkSynced(SNAPSHOT)'));
      expect(api.calls.where((c) => c.startsWith('syncAcceptRemote')), isEmpty);
    });

    testWidgets('keep Google Drive replaces this device', (tester) async {
      await startConflictingSync(tester);
      await tester.tap(find.text('Keep Google Drive'));
      await tester.pumpAndSettle();

      expect(api.calls, contains('syncAcceptRemote(REMOTE)'));
      expect(account.shared.content, 'REMOTE');
      expect(
        find.textContaining('Downloaded 7 times from Google Drive'),
        findsNWidgets(2),
      );
    });

    testWidgets('cancel changes nothing and records no sync', (tester) async {
      await startConflictingSync(tester);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();

      expect(api.calls, ['syncPlan(REMOTE)']);
      expect(account.shared.content, 'REMOTE');
      expect(
        find.text('Sync cancelled'),
        findsOneWidget,
        reason: 'snackbar only',
      );
      expect(find.textContaining('Last sync:'), findsNothing);
      expect(find.text('Sync now'), findsOneWidget);
    });
  });

  testWidgets('a failing upload is shown and nothing is marked as synced', (
    tester,
  ) async {
    api.planResult = plan(SyncActionView.upload);
    account.shared.uploadError = 'quota exceeded';
    await openSyncPage(tester);
    await tester.tap(button('Sync now'));
    await tester.pumpAndSettle();

    expect(find.text('quota exceeded'), findsOneWidget);
    expect(api.calls.where((c) => c.startsWith('syncMarkSynced')), isEmpty);
    expect(find.textContaining('Last sync:'), findsNothing);
    expect(account.shared.closed, 1, reason: 'connection released anyway');
    expect(enabled(tester, 'Sync now'), isTrue);
  });

  testWidgets('a file that is not ours is reported', (tester) async {
    account.shared.content = '{"hello": 1}';
    api.failNext = 'cannot use the sync file: not a Stechuhr sync file';
    await openSyncPage(tester);
    await tester.tap(button('Sync now'));
    await tester.pumpAndSettle();

    expect(find.textContaining('not a Stechuhr sync file'), findsOneWidget);
    expect(api.calls.where((c) => c.startsWith('syncAcceptRemote')), isEmpty);
  });

  testWidgets('shows the last sync when the page opens', (tester) async {
    api.meta['sync_last_time'] = DateTime(
      2026,
      10,
      8,
      14,
      30,
    ).toIso8601String();
    api.meta['sync_last_message'] = 'Uploaded 12 times to Google Drive';
    await openSyncPage(tester);

    expect(find.textContaining('Last sync: 10/8/2026'), findsOneWidget);
    expect(
      find.textContaining('Uploaded 12 times to Google Drive'),
      findsOneWidget,
    );
  });

  testWidgets('the home page reloads after a sync replaced the data', (
    tester,
  ) async {
    account.shared.content = 'REMOTE';
    api.planResult = plan(SyncActionView.download, remote: 1);
    await openSyncPage(tester);
    await tester.tap(button('Sync now'));
    await tester.pumpAndSettle();
    api.punchedIn = true; // what the downloaded data would say
    await tester.pageBack();
    await tester.pumpAndSettle();

    // Home read the state again: the Stop button is now the active one.
    final stop = tester.widget<StyledButton>(
      find.ancestor(of: find.text('Stop'), matching: find.byType(StyledButton)),
    );
    expect(stop.onPressed, isNotNull);
  });
}
