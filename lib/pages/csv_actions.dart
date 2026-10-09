// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';

import 'package:stechuhr/services/csv_files.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/util/time.dart';

void _say(BuildContext context, String message) {
  ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(message)));
}

/// Saves two CSV files: the times (what an import reads) and the days (with
/// statistics, for spreadsheets). Each opens its own save dialog.
Future<void> exportCsv(BuildContext context) async {
  final today = dateKey(DateTime.now());
  try {
    final times = await exportTimesCsv();
    final days = await exportDaysCsv(
      nowUnix: nowUnix(),
      utcOffsetSecs: utcOffsetSecs(),
    );

    final timesSaved = await csvFiles.save(
      dialogTitle: 'Save times (1 of 2)',
      suggestedName: 'stechuhr-times-$today.csv',
      content: times,
    );
    if (!timesSaved) return;
    final daysSaved = await csvFiles.save(
      dialogTitle: 'Save days with statistics (2 of 2)',
      suggestedName: 'stechuhr-days-$today.csv',
      content: days,
    );
    if (context.mounted) {
      _say(
        context,
        daysSaved ? 'Exported times and days' : 'Exported times only',
      );
    }
  } catch (e) {
    if (context.mounted) _say(context, 'Export failed: $e');
  }
}

/// Lets the user pick a times CSV, shows what importing would do, and imports
/// it on confirmation. [onImported] runs after data was added.
Future<void> importCsv(BuildContext context, {VoidCallback? onImported}) async {
  try {
    final text = await csvFiles.pickText(dialogTitle: 'Choose a times CSV');
    if (text == null) return;
    final preview = await previewTimesCsv(csv: text);
    if (!context.mounted) return;

    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => _ImportPreviewDialog(preview),
    );
    if (confirmed != true) return;

    final done = await importTimesCsv(csv: text);
    onImported?.call();
    if (context.mounted) {
      _say(context, 'Imported ${done.added} times');
    }
  } catch (e) {
    if (context.mounted) _say(context, 'Import failed: $e');
  }
}

class _ImportPreviewDialog extends StatelessWidget {
  const _ImportPreviewDialog(this.preview);

  final ImportSummary preview;

  @override
  Widget build(BuildContext context) {
    final conflicts = preview.conflicts;
    return AlertDialog(
      title: const Text('Import times'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('${preview.rows} rows in the file:'),
            const SizedBox(height: 8),
            Text('• ${preview.added} new, will be added'),
            Text('• ${preview.duplicates} already present, skipped'),
            Text('• ${conflicts.length} conflicts, skipped'),
            if (conflicts.isNotEmpty) ...[
              const SizedBox(height: 12),
              const Text(
                'Conflicts',
                style: TextStyle(fontWeight: FontWeight.bold),
              ),
              for (final c in conflicts)
                Padding(
                  padding: const EdgeInsets.only(top: 6.0),
                  child: Text(
                    'Line ${c.line}: ${c.reason}\n${c.text}',
                    style: const TextStyle(fontSize: 12),
                  ),
                ),
            ],
            const SizedBox(height: 12),
            const Text(
              'Existing times are never changed or deleted.',
              style: TextStyle(fontSize: 12, fontStyle: FontStyle.italic),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: Text(preview.added == 0 ? 'Close' : 'Cancel'),
        ),
        if (preview.added > 0)
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text('Import ${preview.added}'),
          ),
      ],
    );
  }
}
