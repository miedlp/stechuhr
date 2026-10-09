// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:googleapis/drive/v3.dart' as drive;
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

import 'package:stechuhr/sync/drive_backend.dart';

/// A small stand-in for the parts of the Drive v3 REST API the backend uses.
class FakeDrive {
  final files = <String, _File>{};
  final requests = <String>[];
  int _nextId = 1;
  int _clock = 0;

  /// When set, every request fails with this status.
  int? failWith;

  MockClient get client => MockClient(_handle);

  String add(
    String name,
    String content, {
    List<String> parents = const ['appDataFolder'],
  }) {
    final id = 'file${_nextId++}';
    files[id] = _File(name, content, parents, _clock++);
    return id;
  }

  Future<http.Response> _handle(http.Request r) async {
    requests.add('${r.method} ${r.url.path}?${r.url.query}');
    final status = failWith;
    if (status != null) {
      return http.Response(
        jsonEncode({
          'error': {'code': status, 'message': 'denied'},
        }),
        status,
        headers: {'content-type': 'application/json'},
      );
    }
    final path = r.url.path;
    final q = r.url.queryParameters;

    if (r.method == 'GET' && path == '/drive/v3/files') {
      // Only the appDataFolder space is searched and only by exact name.
      expect(q['spaces'], 'appDataFolder');
      final name = RegExp(r"name = '([^']+)'").firstMatch(q['q']!)!.group(1);
      final found =
          files.entries
              .where(
                (e) =>
                    e.value.name == name &&
                    e.value.parents.contains('appDataFolder'),
              )
              .toList()
            ..sort((a, b) => b.value.modified.compareTo(a.value.modified));
      return _json({
        'files': [
          for (final e in found) {'id': e.key, 'name': e.value.name},
        ],
      });
    }
    if (r.method == 'GET' && path.startsWith('/drive/v3/files/')) {
      expect(q['alt'], 'media');
      final f = files[path.split('/').last]!;
      return http.Response.bytes(
        utf8.encode(f.content),
        200,
        headers: {'content-type': 'application/json'},
      );
    }
    if (path.startsWith('/upload/drive/v3/files')) {
      expect(q['uploadType'], 'multipart');
      final (meta, content) = _multipart(r);
      if (r.method == 'POST') {
        final id = add(
          meta['name'] as String,
          content,
          parents: (meta['parents'] as List?)?.cast<String>() ?? const [],
        );
        return _json({'id': id, 'name': meta['name']});
      }
      if (r.method == 'PATCH') {
        final id = path.split('/').last;
        final old = files[id]!;
        expect(
          meta.containsKey('parents'),
          isFalse,
          reason: 'an update must not move the file',
        );
        files[id] = _File(old.name, content, old.parents, _clock++);
        return _json({'id': id});
      }
    }
    return http.Response('unexpected ${r.method} $path', 500);
  }

  http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  /// The JSON metadata and the content of a multipart/related upload.
  (Map<String, dynamic>, String) _multipart(http.Request r) {
    final boundary = RegExp(
      r'boundary=([^;]+)',
    ).firstMatch(r.headers['content-type']!)!.group(1)!.replaceAll('"', '');
    final parts = r.body
        .split('--$boundary')
        .where((p) => p.trim().isNotEmpty && p.trim() != '--')
        .map((p) => p.trimLeft().split('\r\n\r\n'))
        .toList();

    // Each part: headers, blank line, body (followed by a line break).
    String body(List<String> part) {
      final headers = part[0].toLowerCase();
      var text = part.sublist(1).join('\r\n\r\n');
      if (text.endsWith('\r\n')) text = text.substring(0, text.length - 2);
      return headers.contains('content-transfer-encoding: base64')
          ? utf8.decode(base64Decode(text))
          : text;
    }

    return (jsonDecode(body(parts[0])) as Map<String, dynamic>, body(parts[1]));
  }
}

class _File {
  _File(this.name, this.content, this.parents, this.modified);
  final String name;
  final String content;
  final List<String> parents;
  final int modified;
}

void main() {
  late FakeDrive server;
  late DriveBackend backend;

  setUp(() {
    server = FakeDrive();
    backend = DriveBackend(server.client);
  });

  test('download is null while there is no file', () async {
    expect(await backend.download(), isNull);
    expect(server.requests, hasLength(1));
  });

  test('the first upload creates the file in the app data folder', () async {
    await backend.upload('{"hello": "wörld"}');

    expect(server.files, hasLength(1));
    final f = server.files.values.single;
    expect(f.name, DriveBackend.fileName);
    expect(f.parents, ['appDataFolder']);
    expect(f.content, '{"hello": "wörld"}', reason: 'utf-8 survives');
  });

  test('download returns what was uploaded', () async {
    await backend.upload('line 1\nline 2 – ü\n');
    expect(await backend.download(), 'line 1\nline 2 – ü\n');
  });

  test('later uploads update the same file instead of creating more', () async {
    await backend.upload('one');
    await backend.upload('two');
    await backend.upload('three');

    expect(server.files, hasLength(1));
    expect(await backend.download(), 'three');
    expect(server.requests.where((r) => r.startsWith('PATCH')), hasLength(2));
    expect(server.requests.where((r) => r.startsWith('POST')), hasLength(1));
  });

  test('other files are ignored, also with the same name elsewhere', () async {
    server.add('notes.txt', 'not ours');
    server.add(
      DriveBackend.fileName,
      'not in the app folder',
      parents: ['root'],
    );
    expect(await backend.download(), isNull);

    await backend.upload('ours');
    expect(await backend.download(), 'ours');
    expect(
      server.files.values.where((f) => f.content == 'not ours'),
      hasLength(1),
    );
  });

  test('with duplicates the newest file is used and updated', () async {
    server.add(DriveBackend.fileName, 'old');
    final newer = server.add(DriveBackend.fileName, 'new');
    expect(await backend.download(), 'new');

    await backend.upload('newest');
    expect(server.files[newer]!.content, 'newest');
    expect(server.files.values.where((f) => f.content == 'old'), hasLength(1));
  });

  test('a rejected request surfaces as an error', () async {
    server.failWith = 403;
    await expectLater(
      backend.download(),
      throwsA(isA<drive.DetailedApiRequestError>()),
    );
    await expectLater(
      backend.upload('x'),
      throwsA(isA<drive.DetailedApiRequestError>()),
    );
  });

  test('close closes the http client', () async {
    var closed = false;
    final b = DriveBackend(_Closing(() => closed = true));
    await b.close();
    expect(closed, isTrue);
  });
}

class _Closing extends http.BaseClient {
  _Closing(this.onClose);
  final void Function() onClose;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) =>
      throw UnimplementedError();

  @override
  void close() => onClose();
}
