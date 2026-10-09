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

/// Explains the accepted formats, lets the user pick a file, shows what
/// importing it would do, and imports it on confirmation. [onImported] runs
/// after data was changed.
Future<void> importCsv(BuildContext context, {VoidCallback? onImported}) async {
  final proceed = await showDialog<bool>(
    context: context,
    builder: (_) => const _ImportHelpDialog(),
  );
  if (proceed != true) return;

  try {
    final text = await csvFiles.pickText(dialogTitle: 'Choose a CSV file');
    if (text == null || !context.mounted) return;

    final kind = await detectCsvKind(csv: text);
    final String? done = switch (kind) {
      CsvFileKind.times => await _importTimes(context, text),
      CsvFileKind.days => await _importDays(context, text),
    };
    if (done == null) return;
    onImported?.call();
    if (context.mounted) _say(context, done);
  } catch (e) {
    if (context.mounted) {
      await showDialog<void>(
        context: context,
        builder: (_) => AlertDialog(
          title: const Text('Cannot import this file'),
          content: SingleChildScrollView(child: Text('$e')),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: const Text('OK'),
            ),
          ],
        ),
      );
    }
  }
}

/// Returns the message to show after importing, or `null` if nothing was
/// imported (cancelled, or the file has problems).
Future<String?> _importTimes(BuildContext context, String text) async {
  final preview = await previewTimesCsv(csv: text);
  if (!context.mounted) return null;
  if (preview.conflicts.isNotEmpty) {
    await _showProblems(context, preview.conflicts);
    return null;
  }
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => _PreviewDialog(
      title: 'Import times',
      summary: [
        '${preview.rows} rows in the file, covering '
            '${preview.daysReplaced} days:',
        '• ${preview.added} stretches will be added',
        '• ${preview.unchanged} are already in the app',
        if (preview.removed > 0)
          '• ${preview.removed} existing stretches on these days are not in '
              'the file and will be DELETED',
      ],
      note:
          'Days in the file are replaced as a whole. Other days are not '
          'touched.',
      confirmLabel: preview.added > 0 || preview.removed > 0 ? 'Import' : null,
    ),
  );
  if (confirmed != true) return null;
  final done = await importTimesCsv(csv: text);
  return 'Imported ${done.added} times, deleted ${done.removed}';
}

Future<String?> _importDays(BuildContext context, String text) async {
  final preview = await previewDaysCsv(csv: text);
  if (!context.mounted) return null;
  if (preview.conflicts.isNotEmpty) {
    await _showProblems(context, preview.conflicts);
    return null;
  }
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => _PreviewDialog(
      title: 'Import pauses and targets',
      summary: [
        '${preview.rows} rows in the file:',
        '• ${preview.updated} days will be updated',
        if (preview.replaced > 0)
          '   (${preview.replaced} of them replace an existing pause or '
              'manually set target)',
        '• ${preview.unchanged} days already have these values, unchanged',
      ],
      note:
          'Cells left empty keep the current value. Recorded times are not '
          'touched.',
      confirmLabel: preview.updated > 0 ? 'Update ${preview.updated}' : null,
    ),
  );
  if (confirmed != true) return null;
  final done = await importDaysCsv(csv: text);
  return 'Updated ${done.updated} days';
}

/// The file is refused as a whole: list every row that is the reason.
Future<void> _showProblems(
  BuildContext context,
  List<ImportConflictView> problems,
) {
  return showDialog<void>(
    context: context,
    builder: (_) => AlertDialog(
      title: const Text('Nothing was imported'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              problems.length == 1
                  ? 'This row has a problem. Please fix it and try again:'
                  : 'These ${problems.length} rows have problems. Please fix '
                        'them and try again:',
            ),
            for (final p in problems)
              Padding(
                padding: const EdgeInsets.only(top: 10.0),
                child: Text(
                  'Line ${p.line}: ${p.reason}\n${p.text}',
                  style: const TextStyle(fontSize: 12),
                ),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('OK'),
        ),
      ],
    ),
  );
}

class _ImportHelpDialog extends StatelessWidget {
  const _ImportHelpDialog();

  static const _example = TextStyle(fontFamily: 'monospace', fontSize: 11);
  static const _small = TextStyle(fontSize: 12);
  static const _heading = TextStyle(fontWeight: FontWeight.bold);

  @override
  Widget build(BuildContext context) {
    Widget block(String text) => Container(
      width: double.infinity,
      margin: const EdgeInsets.symmetric(vertical: 6.0),
      padding: const EdgeInsets.all(8.0),
      color: Theme.of(context).colorScheme.surfaceContainerHighest,
      child: SelectableText(text, style: _example),
    );

    return AlertDialog(
      title: const Text('Import CSV'),
      content: SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              'The file needs a header row as shown below. Columns may be '
              'separated by , or ;. Two kinds of files are understood, '
              'recognised by their header.\n\n'
              'You see a preview before anything changes. If any row is '
              'malformed, nothing is imported and all faulty rows are listed.',
              style: _small,
            ),
            const SizedBox(height: 12),
            const Text('Times', style: _heading),
            const Text('One row per worked stretch.', style: _small),
            block(
              'start,stop\n'
              '2026-10-08T08:00:00+02:00,2026-10-08T12:00:00+02:00\n'
              '2026-10-08T13:00:00+02:00,',
            ),
            const Text(
              '• Timestamps: date, T, time and UTC offset.\n'
              '• Leave stop empty for a stretch that is still running '
              '(only the last one can be).\n'
              '• Every day that appears in the file is replaced as a whole: '
              'the stretches of that day in the app are deleted and the ones '
              'in the file are put in. A stretch belongs to the day it starts '
              'on. Days that are not in the file are not touched.\n'
              '• This is the format of the exported times file.',
              style: _small,
            ),
            const SizedBox(height: 16),
            const Text('Pauses and targets', style: _heading),
            const Text(
              'Sets the pause and the target of single days, e.g. many at once.',
              style: _small,
            ),
            block(
              'date,pause,target\n'
              '2026-10-05,00:30,07:24\n'
              '2026-10-06,00:45,\n'
              '2026-10-07,,06:00',
            ),
            const Text(
              '• Date as YYYY-MM-DD, durations as HH:MM (up to 24:00).\n'
              '• An empty cell keeps the current value.\n'
              '• Pauses and manually set targets of these days are replaced.\n'
              '• A target equal to the default target of that weekday needs no '
              'manual target and removes one.\n'
              '• The exported days file is for spreadsheets only and cannot be '
              'imported.',
              style: _small,
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context, true),
          child: const Text('Choose file…'),
        ),
      ],
    );
  }
}

/// What importing would do, to be confirmed.
class _PreviewDialog extends StatelessWidget {
  const _PreviewDialog({
    required this.title,
    required this.summary,
    required this.note,
    required this.confirmLabel,
  });

  final String title;
  final List<String> summary;
  final String note;

  /// `null` if there is nothing to do.
  final String? confirmLabel;

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(title),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final line in summary) Text(line),
            const SizedBox(height: 12),
            Text(
              note,
              style: const TextStyle(fontSize: 12, fontStyle: FontStyle.italic),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: Text(confirmLabel == null ? 'Close' : 'Cancel'),
        ),
        if (confirmLabel != null)
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(confirmLabel!),
          ),
      ],
    );
  }
}
