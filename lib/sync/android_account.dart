// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:google_sign_in/google_sign_in.dart';
import 'package:http/http.dart' as http;

import 'package:stechuhr/sync/drive_backend.dart';
import 'package:stechuhr/sync/sync_account.dart';
import 'package:stechuhr/sync/sync_config.dart';
import 'package:stechuhr/sync/sync_service.dart';

/// Android: sign-in and Drive authorisation through Google Play services
/// (google_sign_in). Needs an Android OAuth client (package name + signing
/// SHA-1) in the Google Cloud project and the id of a *web* OAuth client as
/// [serverClientId]; see TODO.md.
class AndroidSyncAccount implements SyncAccount {
  AndroidSyncAccount({required this.serverClientId});

  final String serverClientId;

  static const _scopes = [SyncConfig.driveScope];

  Future<void>? _initialized;

  Future<void> _init() => _initialized ??= GoogleSignIn.instance.initialize(
    serverClientId: serverClientId,
  );

  @override
  bool get configured => serverClientId.isNotEmpty;

  @override
  String get setupHint =>
      'This build has no Google client id. Build with '
      '--dart-define=GOOGLE_WEB_CLIENT_ID=... (see README.md, "Google Drive '
      'sync").';

  @override
  Future<String?> signedInAs() async {
    await _init();
    final account = await GoogleSignIn.instance
        .attemptLightweightAuthentication();
    return account?.email;
  }

  @override
  Future<void> signIn() async {
    await _init();
    final account = await GoogleSignIn.instance.authenticate(
      scopeHint: _scopes,
    );
    // The Drive permission is a separate step from signing in.
    await account.authorizationClient.authorizeScopes(_scopes);
  }

  @override
  Future<void> signOut() async {
    await _init();
    await GoogleSignIn.instance.signOut();
  }

  @override
  Future<SyncBackend> backend() async {
    await _init();
    final account = await GoogleSignIn.instance
        .attemptLightweightAuthentication();
    if (account == null) throw StateError('Not signed in to Google');
    // Access tokens expire after an hour, so one is requested per sync. This
    // does not show a dialog once the permission was granted.
    final headers = await account.authorizationClient.authorizationHeaders(
      _scopes,
      promptIfNecessary: true,
    );
    if (headers == null)
      throw StateError('Google Drive access was not granted');
    return DriveBackend(_AuthorizedClient(headers));
  }
}

/// Adds fixed authorisation headers to every request.
class _AuthorizedClient extends http.BaseClient {
  _AuthorizedClient(this._headers);

  final Map<String, String> _headers;
  final http.Client _inner = http.Client();

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    request.headers.addAll(_headers);
    return _inner.send(request);
  }

  @override
  void close() => _inner.close();
}
