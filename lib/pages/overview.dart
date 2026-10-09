// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:async';

import 'package:flutter/material.dart';

import 'package:stechuhr/pages/csv_actions.dart';
import 'package:stechuhr/pages/day.dart';
import 'package:stechuhr/pages/schedule.dart';
import 'package:stechuhr/pages/sync.dart';
import 'package:stechuhr/pages/week.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/util/time.dart';
import 'package:stechuhr/widgets/buttons.dart';
import 'package:stechuhr/widgets/clock.dart';
import 'package:stechuhr/widgets/dynamicspacing.dart';

class OverviewPage extends StatefulWidget {
  const OverviewPage({super.key});

  @override
  State<OverviewPage> createState() => _OverviewPageState();
}

class _OverviewPageState extends State<OverviewPage> {
  bool punchedIn = false;
  DayView? today;
  Timer? timer;

  @override
  void initState() {
    super.initState();
    _refresh();
    // A running interval keeps growing; the state is also re-read in case the
    // date changed.
    timer = Timer.periodic(const Duration(minutes: 1), (_) => _refresh());
  }

  @override
  void dispose() {
    timer?.cancel();
    super.dispose();
  }

  Future<void> _refresh() async {
    final isIn = await isPunchedIn();
    final day = await getDay(
      date: dateKey(DateTime.now()),
      nowUnix: nowUnix(),
      utcOffsetSecs: utcOffsetSecs(),
    );
    if (mounted) {
      setState(() {
        punchedIn = isIn;
        today = day;
      });
    }
  }

  Future<void> _punch(bool isIn) async {
    try {
      await punch(
        isIn: isIn,
        nowUnix: nowUnix(),
        utcOffsetSecs: utcOffsetSecs(),
      );
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Could not punch: $e')));
      }
    }
    await _refresh();
  }

  Future<void> _openDay() async {
    await Navigator.push(
      context,
      MaterialPageRoute(builder: (_) => DayPage(initialDate: DateTime.now())),
    );
    await _refresh();
  }

  Future<void> _openWeek() async {
    await Navigator.push(
      context,
      MaterialPageRoute(builder: (_) => WeekPage(initialDate: DateTime.now())),
    );
    await _refresh();
  }

  // These use the page's own context: the drawer's is gone once it closes.
  Future<void> _exportCsv() {
    Navigator.pop(context); // close the drawer
    return exportCsv(context);
  }

  Future<void> _importCsv() {
    Navigator.pop(context);
    return importCsv(context, onImported: _refresh);
  }

  Future<void> _openSync() async {
    Navigator.pop(context); // close the drawer
    // The page reports whether a sync replaced the data on this device.
    await Navigator.push<bool>(
      context,
      MaterialPageRoute(builder: (_) => const SyncPage()),
    );
    await _refresh();
  }

  Future<void> _openSchedule() async {
    Navigator.pop(context); // close the drawer
    final saved = await Navigator.push<bool>(
      context,
      MaterialPageRoute(builder: (_) => const SchedulePage()),
    );
    if (saved == true) await _refresh();
  }

  @override
  Widget build(BuildContext context) {
    final day = today;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Stechuhr'),
        leading: Builder(
          builder: (context) => IconButton(
            tooltip: 'Settings',
            icon: const Icon(Icons.settings),
            onPressed: () => Scaffold.of(context).openDrawer(),
          ),
        ),
      ),
      // On wide windows (desktop) keep a phone-like column; the clock grows
      // with the width and would otherwise push the content out of view.
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Column(
              children: [
                DynamicSpacing(),
                ClockRow(),
                DynamicSpacing(),
                ButtonRow(
                  onPressedStart: punchedIn ? null : () => _punch(true),
                  onPressedStop: punchedIn ? () => _punch(false) : null,
                ),
                DynamicSpacing(),
                if (day != null) ...[
                  Text('Recorded ${day.workedText} of ${day.targetText}'),
                  Text('Difference to target ${day.diffText}'),
                ],
                DynamicSpacing(),
                Row(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    OutlinedButton(
                      onPressed: _openDay,
                      child: const Text('Day view'),
                    ),
                    const SizedBox(width: 16),
                    OutlinedButton(
                      onPressed: _openWeek,
                      child: const Text('Week view'),
                    ),
                  ],
                ),
                DynamicSpacing(),
              ],
            ),
          ),
        ),
      ),
      drawer: Drawer(
        child: ListView(
          padding: EdgeInsets.zero,
          children: [
            const DrawerHeader(
              decoration: BoxDecoration(color: Colors.blue),
              child: Text(
                'Stechuhr App Settings',
                style: TextStyle(color: Colors.white, fontSize: 24),
              ),
            ),
            ListTile(
              title: const Text('Daily Target Schedule'),
              onTap: _openSchedule,
            ),
            ListTile(
              title: const Text('Export CSV'),
              subtitle: const Text('times and days with statistics'),
              onTap: _exportCsv,
            ),
            ListTile(
              title: const Text('Import CSV'),
              subtitle: const Text('times, or pauses and targets'),
              onTap: _importCsv,
            ),
            ListTile(title: const Text('Google Drive Sync'), onTap: _openSync),
          ],
        ),
      ),
    );
  }
}
