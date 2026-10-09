// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:stechuhr/sync/sync_account.dart';
import 'package:stechuhr/sync/sync_service.dart';

/// The shared file, in memory.
class MemoryBackend implements SyncBackend {
  String? content;
  int closed = 0;
  final log = <String>[];

  /// When set, download fails with this.
  Object? downloadError;

  /// When set, upload fails with this.
  Object? uploadError;

  @override
  Future<String?> download() async {
    log.add('download');
    if (downloadError != null) throw downloadError!;
    return content;
  }

  @override
  Future<void> upload(String c) async {
    log.add('upload($c)');
    if (uploadError != null) throw uploadError!;
    content = c;
  }

  @override
  Future<void> close() async => closed++;
}

class FakeSyncAccount implements SyncAccount {
  FakeSyncAccount({this.configured = true, this.user});

  @override
  bool configured;

  @override
  String get setupHint => 'Build with --dart-define=GOOGLE_FAKE_ID=...';

  String? user;
  final shared = MemoryBackend();
  final calls = <String>[];

  /// What the next sign-in does.
  Object? signInError;

  @override
  Future<String?> signedInAs() async => user;

  @override
  Future<void> signIn() async {
    calls.add('signIn');
    if (signInError != null) throw signInError!;
    user = 'me@example.com';
  }

  @override
  Future<void> signOut() async {
    calls.add('signOut');
    user = null;
  }

  @override
  Future<SyncBackend> backend() async {
    if (user == null) throw StateError('Not signed in to Google');
    return shared;
  }
}
