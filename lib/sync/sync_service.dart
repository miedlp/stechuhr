// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:stechuhr/src/rust/api/sync.dart';
import 'package:stechuhr/util/time.dart';

/// Where the shared snapshot lives: one text file.
abstract class SyncBackend {
  /// The file's content, or `null` if it does not exist yet.
  Future<String?> download();

  /// Creates or replaces the file.
  Future<void> upload(String content);

  /// Releases connections. Called once after a sync.
  Future<void> close() async {}
}

enum SyncOutcome { upToDate, uploaded, downloaded, cancelled }

enum ConflictChoice { keepThisDevice, keepDrive, cancel }

class SyncResult {
  const SyncResult(this.outcome, this.message);

  final SyncOutcome outcome;
  final String message;

  /// Whether the data on this device was replaced.
  bool get changedLocalData => outcome == SyncOutcome.downloaded;
}

const _lastTimeKey = 'sync_last_time';
const _lastMessageKey = 'sync_last_message';

/// Decides (in Rust) and carries out one sync with a [SyncBackend].
class SyncService {
  SyncService(this.backend);

  final SyncBackend backend;

  /// [onConflict] is asked when both this device and the shared file changed
  /// since the last sync; nothing is overwritten unless it chooses a side.
  Future<SyncResult> sync({
    required Future<ConflictChoice> Function(SyncPlanView plan) onConflict,
  }) async {
    try {
      final result = await _sync(onConflict);
      if (result.outcome != SyncOutcome.cancelled) {
        await setMeta(
          key: _lastTimeKey,
          value: DateTime.now().toIso8601String(),
        );
        await setMeta(key: _lastMessageKey, value: result.message);
      }
      return result;
    } finally {
      await backend.close();
    }
  }

  Future<SyncResult> _sync(
    Future<ConflictChoice> Function(SyncPlanView plan) onConflict,
  ) async {
    final remote = await backend.download();
    final plan = await syncPlan(remoteJson: remote);

    switch (plan.action) {
      case SyncActionView.upToDate:
        await syncMarkSynced(json: remote!);
        return const SyncResult(SyncOutcome.upToDate, 'Already up to date');
      case SyncActionView.upload:
        return _upload(plan);
      case SyncActionView.download:
        return _download(remote!, plan);
      case SyncActionView.conflict:
        switch (await onConflict(plan)) {
          case ConflictChoice.keepThisDevice:
            return _upload(plan);
          case ConflictChoice.keepDrive:
            return _download(remote!, plan);
          case ConflictChoice.cancel:
            return const SyncResult(SyncOutcome.cancelled, 'Sync cancelled');
        }
    }
  }

  Future<SyncResult> _upload(SyncPlanView plan) async {
    final json = await syncSnapshot(
      nowUnix: nowUnix(),
      utcOffsetSecs: utcOffsetSecs(),
    );
    await backend.upload(json);
    // Only after the upload succeeded: otherwise the next sync would think
    // the shared file already has this data.
    await syncMarkSynced(json: json);
    return SyncResult(
      SyncOutcome.uploaded,
      'Uploaded ${plan.local.stretches} times to Google Drive',
    );
  }

  Future<SyncResult> _download(String remote, SyncPlanView plan) async {
    await syncAcceptRemote(json: remote);
    return SyncResult(
      SyncOutcome.downloaded,
      'Downloaded ${plan.remote?.stretches ?? 0} times from Google Drive',
    );
  }
}

/// When and how the last successful sync went, for the settings page.
Future<({DateTime time, String message})?> lastSync() async {
  final time = await getMeta(key: _lastTimeKey);
  final message = await getMeta(key: _lastMessageKey);
  if (time == null || message == null) return null;
  return (time: DateTime.parse(time), message: message);
}
