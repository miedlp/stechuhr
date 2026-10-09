// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

/// Google OAuth client IDs, given at build time so that no ids live in the
/// source. See README.md ("Google Drive sync") and TODO.md for how to get them.
///
///   flutter build ... \
///     --dart-define=GOOGLE_WEB_CLIENT_ID=...      (Android)
///     --dart-define=GOOGLE_DESKTOP_CLIENT_ID=...  (Linux)
///     --dart-define=GOOGLE_DESKTOP_CLIENT_SECRET=...
class SyncConfig {
  const SyncConfig._();

  /// Android: the *web* OAuth client id (`serverClientId` of google_sign_in).
  static const webClientId = String.fromEnvironment('GOOGLE_WEB_CLIENT_ID');

  /// Linux: an OAuth client of type "Desktop app". Google documents that the
  /// secret of such a client is not confidential.
  static const desktopClientId = String.fromEnvironment(
    'GOOGLE_DESKTOP_CLIENT_ID',
  );
  static const desktopClientSecret = String.fromEnvironment(
    'GOOGLE_DESKTOP_CLIENT_SECRET',
  );

  /// The only permission requested: the app's own hidden folder in the user's
  /// Drive. The app cannot see any other file there.
  static const driveScope = 'https://www.googleapis.com/auth/drive.appdata';
}
