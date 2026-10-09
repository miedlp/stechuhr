// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:convert';
import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';

/// Where CSV text comes from and goes to: the system's save and open dialogs.
/// Kept behind an interface so tests can replace it.
abstract class CsvFiles {
  /// Lets the user choose where to save [content]. Returns whether it was saved.
  Future<bool> save({
    required String dialogTitle,
    required String suggestedName,
    required String content,
  });

  /// Lets the user choose a file and returns its text, or `null` if cancelled.
  Future<String?> pickText({required String dialogTitle});
}

class FilePickerCsvFiles implements CsvFiles {
  @override
  Future<bool> save({
    required String dialogTitle,
    required String suggestedName,
    required String content,
  }) async {
    final path = await FilePicker.saveFile(
      dialogTitle: dialogTitle,
      fileName: suggestedName,
      type: FileType.custom,
      allowedExtensions: const ['csv'],
      bytes: Uint8List.fromList(utf8.encode(content)),
    );
    return path != null;
  }

  @override
  Future<String?> pickText({required String dialogTitle}) async {
    // Any type: on Android the "csv" filter hides files whose MIME type the
    // system does not map to csv. Wrong files are rejected by their header.
    final result = await FilePicker.pickFiles(
      dialogTitle: dialogTitle,
      withData: true,
    );
    final bytes = result?.files.single.bytes;
    return bytes == null ? null : utf8.decode(bytes, allowMalformed: true);
  }
}

/// The instance the app uses; tests assign a fake.
CsvFiles csvFiles = FilePickerCsvFiles();
