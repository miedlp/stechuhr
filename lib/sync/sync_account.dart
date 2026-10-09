// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:io';

import 'package:stechuhr/sync/android_account.dart';
import 'package:stechuhr/sync/desktop_account.dart';
import 'package:stechuhr/sync/sync_config.dart';
import 'package:stechuhr/sync/sync_service.dart';

/// The Google account used for syncing: signing in and out, and the
/// authorised connection to Drive. One implementation per platform.
abstract class SyncAccount {
  /// Whether this build knows the OAuth client ids it needs.
  bool get configured;

  /// Text explaining what is missing when [configured] is false.
  String get setupHint;

  /// The signed-in account, or `null` if nobody is signed in.
  Future<String?> signedInAs();

  /// Interactive sign-in. Throws if it fails or is cancelled.
  Future<void> signIn();

  Future<void> signOut();

  /// A backend for one sync run. Throws if nobody is signed in.
  Future<SyncBackend> backend();
}

SyncAccount? _createForPlatform() {
  if (Platform.isAndroid) {
    return AndroidSyncAccount(serverClientId: SyncConfig.webClientId);
  }
  if (Platform.isLinux) {
    return DesktopSyncAccount(
      clientId: SyncConfig.desktopClientId,
      clientSecret: SyncConfig.desktopClientSecret,
    );
  }
  return null; // no sync on other platforms
}

/// The account the app uses; `null` where syncing is not available. Tests
/// assign a fake.
SyncAccount? syncAccount = _createForPlatform();
