// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/src/rust/api/sync.dart';
import 'package:stechuhr/sync/sync_account.dart';
import 'package:stechuhr/sync/sync_service.dart';

/// Sign in to Google and sync the data with the app's folder in Google Drive.
class SyncPage extends StatefulWidget {
  const SyncPage({super.key});

  @override
  State<SyncPage> createState() => _SyncPageState();
}

class _SyncPageState extends State<SyncPage> {
  final SyncAccount? account = syncAccount;

  String? signedInAs;
  ({DateTime time, String message})? last;
  bool busy = false;
  String? error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final a = account;
    if (a == null || !a.configured) return;
    try {
      final who = await a.signedInAs();
      final l = await lastSync();
      if (mounted) {
        setState(() {
          signedInAs = who;
          last = l;
        });
      }
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    }
  }

  /// Runs [action] with the busy indicator and shows a failure in the page.
  Future<void> _run(Future<void> Function() action) async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await action();
    } catch (e) {
      if (mounted) setState(() => error = '$e');
    } finally {
      if (mounted) setState(() => busy = false);
    }
    await _load();
  }

  Future<void> _signIn() => _run(() => account!.signIn());

  Future<void> _signOut() => _run(() => account!.signOut());

  Future<void> _syncNow() => _run(() async {
    final backend = await account!.backend();
    final result = await SyncService(backend).sync(onConflict: _askConflict);
    if (mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(result.message)));
    }
  });

  Future<ConflictChoice> _askConflict(SyncPlanView plan) async {
    final choice = await showDialog<ConflictChoice>(
      context: context,
      barrierDismissible: false,
      builder: (_) => _ConflictDialog(plan),
    );
    return choice ?? ConflictChoice.cancel;
  }

  @override
  Widget build(BuildContext context) {
    final a = account;
    return Scaffold(
      appBar: AppBar(title: const Text('Google Drive Sync')),
      body: ListView(
        padding: const EdgeInsets.all(16.0),
        children: [
          if (a == null)
            const Text('Syncing is not available on this platform.')
          else if (!a.configured)
            Text(a.setupHint)
          else ...[
            const Text(
              'Your times, pauses and targets are saved as one readable file '
              '(stechuhr.json) in a hidden folder of your Google Drive that '
              'only this app can access. Install the app on another device, '
              'sign in with the same account and sync to get the same data '
              'there.',
              style: TextStyle(fontSize: 12),
            ),
            const SizedBox(height: 16),
            ListTile(
              contentPadding: EdgeInsets.zero,
              title: Text(
                signedInAs == null
                    ? 'Not signed in'
                    : 'Signed in as $signedInAs',
              ),
              trailing: signedInAs == null
                  ? FilledButton(
                      onPressed: busy ? null : _signIn,
                      child: const Text('Sign in'),
                    )
                  : TextButton(
                      onPressed: busy ? null : _signOut,
                      child: const Text('Sign out'),
                    ),
            ),
            const SizedBox(height: 8),
            FilledButton.icon(
              onPressed: busy || signedInAs == null ? null : _syncNow,
              icon: const Icon(Icons.sync),
              label: const Text('Sync now'),
            ),
            const SizedBox(height: 16),
            if (busy) const LinearProgressIndicator(),
            if (last != null)
              Text(
                'Last sync: ${DateFormat.yMd().add_Hm().format(last!.time)}'
                '\n${last!.message}',
              ),
            if (error != null)
              Padding(
                padding: const EdgeInsets.only(top: 16.0),
                child: Text(
                  error!,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ),
          ],
        ],
      ),
    );
  }
}

/// Both sides changed since the last sync: say what each holds and what each
/// choice overwrites.
class _ConflictDialog extends StatelessWidget {
  const _ConflictDialog(this.plan);

  final SyncPlanView plan;

  String _describe(SnapshotInfoView i) {
    final latest = i.latestStretch == null
        ? 'no times'
        : 'latest time ${i.latestStretch!.substring(0, 10)}';
    return '${i.stretches} times ($latest), ${i.days} days with settings';
  }

  @override
  Widget build(BuildContext context) {
    final remote = plan.remote;
    return AlertDialog(
      title: const Text('Both changed'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              'This device and Google Drive both have changes the other does '
              'not have. Choose which version to keep; the other one is '
              'overwritten.',
            ),
            const SizedBox(height: 12),
            const Text(
              'This device',
              style: TextStyle(fontWeight: FontWeight.bold),
            ),
            Text(_describe(plan.local)),
            const SizedBox(height: 8),
            Text(
              'Google Drive'
              '${remote?.exportedAt == null ? '' : ' (saved ${remote!.exportedAt})'}',
              style: const TextStyle(fontWeight: FontWeight.bold),
            ),
            if (remote != null) Text(_describe(remote)),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, ConflictChoice.cancel),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: () => Navigator.pop(context, ConflictChoice.keepDrive),
          child: const Text('Keep Google Drive'),
        ),
        FilledButton(
          onPressed: () =>
              Navigator.pop(context, ConflictChoice.keepThisDevice),
          child: const Text('Keep this device'),
        ),
      ],
    );
  }
}
