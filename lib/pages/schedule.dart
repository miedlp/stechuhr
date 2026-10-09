// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'dart:typed_data';

import 'package:duration_picker/duration_picker.dart';
import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import 'package:stechuhr/src/rust/api/formatter.dart';
import 'package:stechuhr/src/rust/api/timelog.dart';
import 'package:stechuhr/util/time.dart';

/// The default target time per weekday, valid from a chosen date on. Days
/// before that date and days with a manually set target are not affected.
class SchedulePage extends StatefulWidget {
  const SchedulePage({super.key});

  @override
  State<SchedulePage> createState() => _SchedulePageState();
}

class _SchedulePageState extends State<SchedulePage> {
  static const weekdays = [
    'Monday',
    'Tuesday',
    'Wednesday',
    'Thursday',
    'Friday',
    'Saturday',
    'Sunday',
  ];

  DateTime validFrom = DateTime.now();
  List<int>? minutes;

  @override
  void initState() {
    super.initState();
    _loadCurrent();
  }

  Future<void> _loadCurrent() async {
    final current = await getTargetSchedule(date: dateKey(DateTime.now()));
    if (mounted) setState(() => minutes = current.toList());
  }

  Future<void> _pickDate() async {
    final d = await showDatePicker(
      context: context,
      initialDate: validFrom,
      firstDate: DateTime(2000),
      lastDate: DateTime(2100),
    );
    if (d != null) setState(() => validFrom = d);
  }

  Future<void> _pickTarget(int weekday) async {
    final d = await showDurationPicker(
      context: context,
      initialTime: Duration(minutes: minutes![weekday]),
      baseUnit: BaseUnit.minute,
      upperBound: const Duration(hours: 24),
      lowerBound: Duration.zero,
    );
    if (d != null) setState(() => minutes![weekday] = d.inMinutes);
  }

  Future<void> _save() async {
    await setTargetSchedule(
      validFrom: dateKey(validFrom),
      minutes: Int32List.fromList(minutes!),
    );
    if (mounted) Navigator.pop(context, true);
  }

  @override
  Widget build(BuildContext context) {
    final m = minutes;
    return Scaffold(
      appBar: AppBar(title: const Text('Daily Target Schedule')),
      body: m == null
          ? const Center(child: CircularProgressIndicator())
          : ListView(
              padding: const EdgeInsets.all(16.0),
              children: [
                ListTile(
                  title: const Text('Valid from'),
                  subtitle: const Text('earlier days keep their targets'),
                  trailing: Text(DateFormat.yMEd().format(validFrom)),
                  onTap: _pickDate,
                ),
                const Divider(),
                for (var i = 0; i < 7; i++)
                  ListTile(
                    title: Text(weekdays[i]),
                    trailing: Text(formatDuration(durationInMinutes: m[i])),
                    onTap: () => _pickTarget(i),
                  ),
                const Divider(),
                ListTile(
                  title: const Text('Weekly total'),
                  trailing: Text(
                    formatDuration(
                      durationInMinutes: m.fold(0, (a, b) => a + b),
                    ),
                    style: const TextStyle(fontWeight: FontWeight.bold),
                  ),
                ),
                const SizedBox(height: 16),
                FilledButton(onPressed: _save, child: const Text('Save')),
              ],
            ),
    );
  }
}
