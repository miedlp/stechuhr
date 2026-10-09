// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:stechuhr/services/csv_files.dart';

/// Stands in for the system's save and open dialogs.
class FakeCsvFiles implements CsvFiles {
  /// Every save the app asked for: `name -> content`, in order.
  final saved = <MapEntry<String, String>>[];

  /// Answers for successive save dialogs; `true` = the user saved.
  List<bool> saveAnswers = [true, true];

  /// The text of the file the user "picks"; `null` = cancelled.
  String? pickAnswer;

  final dialogTitles = <String>[];

  void reset() {
    saved.clear();
    saveAnswers = [true, true];
    pickAnswer = null;
    dialogTitles.clear();
  }

  @override
  Future<bool> save({
    required String dialogTitle,
    required String suggestedName,
    required String content,
  }) async {
    dialogTitles.add(dialogTitle);
    final answer = saveAnswers.isEmpty ? false : saveAnswers.removeAt(0);
    if (answer) saved.add(MapEntry(suggestedName, content));
    return answer;
  }

  @override
  Future<String?> pickText({required String dialogTitle}) async {
    dialogTitles.add(dialogTitle);
    return pickAnswer;
  }
}
