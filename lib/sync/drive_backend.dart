// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:convert';

import 'package:googleapis/drive/v3.dart' as drive;
import 'package:http/http.dart' as http;

import 'package:stechuhr/sync/sync_service.dart';

/// The shared snapshot as one file in the app's hidden Drive folder
/// ("appDataFolder"), which only this app can see. [client] must be
/// authorised for the `drive.appdata` scope.
class DriveBackend implements SyncBackend {
  DriveBackend(this._client);

  final http.Client _client;

  static const fileName = 'stechuhr.json';
  static const _folder = 'appDataFolder';

  late final drive.DriveApi _api = drive.DriveApi(_client);

  /// The newest file of that name. (Two devices syncing for the first time at
  /// once could each create one; the newest wins and later uploads update it.)
  Future<String?> _findId() async {
    final list = await _api.files.list(
      spaces: _folder,
      q: "name = '$fileName' and trashed = false",
      orderBy: 'modifiedTime desc',
      pageSize: 10,
      $fields: 'files(id,name,modifiedTime)',
    );
    final files = list.files ?? const <drive.File>[];
    return files.isEmpty ? null : files.first.id;
  }

  @override
  Future<String?> download() async {
    final id = await _findId();
    if (id == null) return null;
    final media =
        await _api.files.get(
              id,
              downloadOptions: drive.DownloadOptions.fullMedia,
            )
            as drive.Media;
    final bytes = <int>[];
    await for (final chunk in media.stream) {
      bytes.addAll(chunk);
    }
    return utf8.decode(bytes);
  }

  @override
  Future<void> upload(String content) async {
    final bytes = utf8.encode(content);
    final media = drive.Media(
      Stream<List<int>>.value(bytes),
      bytes.length,
      contentType: 'application/json',
    );
    final id = await _findId();
    if (id == null) {
      await _api.files.create(
        drive.File(
          name: fileName,
          parents: [_folder],
          mimeType: 'application/json',
        ),
        uploadMedia: media,
      );
    } else {
      await _api.files.update(drive.File(), id, uploadMedia: media);
    }
  }

  @override
  Future<void> close() async => _client.close();
}
