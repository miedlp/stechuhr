// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:convert';

import 'package:googleapis_auth/auth_io.dart' as auth;
import 'package:http/http.dart' as http;
import 'package:url_launcher/url_launcher.dart';

import 'package:stechuhr/src/rust/api/sync.dart';
import 'package:stechuhr/sync/drive_backend.dart';
import 'package:stechuhr/sync/sync_account.dart';
import 'package:stechuhr/sync/sync_config.dart';
import 'package:stechuhr/sync/sync_service.dart';

/// Linux: the usual "installed app" OAuth flow. The system browser opens the
/// Google consent page; Google redirects to a temporary web server on
/// localhost, which receives the code. Needs an OAuth client of type
/// "Desktop app"; see TODO.md.
///
/// The refresh token is stored in the app's own database (never synced) so
/// that the user signs in once.
class DesktopSyncAccount implements SyncAccount {
  DesktopSyncAccount({
    required this.clientId,
    required this.clientSecret,
    Future<void> Function(String url)? openUrl,
  }) : _openUrl = openUrl ?? _launchInBrowser;

  final String clientId;
  final String clientSecret;
  final Future<void> Function(String url) _openUrl;

  static const _scopes = [SyncConfig.driveScope];
  static const _credentialsKey = 'google_desktop_credentials';

  auth.ClientId get _id => auth.ClientId(clientId, clientSecret);

  static Future<void> _launchInBrowser(String url) async {
    if (!await launchUrl(Uri.parse(url))) {
      throw StateError(
        'Could not open the browser. Open this link yourself: $url',
      );
    }
  }

  @override
  bool get configured => clientId.isNotEmpty && clientSecret.isNotEmpty;

  @override
  String get setupHint =>
      'This build has no Google client id. Build with '
      '--dart-define=GOOGLE_DESKTOP_CLIENT_ID=... and '
      '--dart-define=GOOGLE_DESKTOP_CLIENT_SECRET=... (see README.md, '
      '"Google Drive sync").';

  Future<auth.AccessCredentials?> _stored() async {
    final text = await getMeta(key: _credentialsKey);
    if (text == null) return null;
    return auth.AccessCredentials.fromJson(
      jsonDecode(text) as Map<String, dynamic>,
    );
  }

  Future<void> _store(auth.AccessCredentials credentials) =>
      setMeta(key: _credentialsKey, value: jsonEncode(credentials.toJson()));

  @override
  Future<String?> signedInAs() async =>
      await _stored() == null ? null : 'Google account';

  @override
  Future<void> signIn() async {
    final client = await auth.clientViaUserConsent(
      _id,
      _scopes,
      (url) => _openUrl(url),
    );
    try {
      await _store(client.credentials);
    } finally {
      client.close();
    }
  }

  @override
  Future<void> signOut() => setMeta(key: _credentialsKey, value: null);

  @override
  Future<SyncBackend> backend() async {
    final credentials = await _stored();
    if (credentials == null) throw StateError('Not signed in to Google');
    final client = auth.autoRefreshingClient(_id, credentials, http.Client());
    // Keep the newest tokens (the refresh token itself does not change).
    client.credentialUpdates.listen(_store);
    return DriveBackend(client);
  }
}
