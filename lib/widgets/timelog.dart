// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';

import 'package:stechuhr/src/rust/api/timelog.dart';

/// The punched stretches of one day: start, stop and duration.
class TimeLog extends StatelessWidget {
  const TimeLog({super.key, required this.slices});

  final List<SliceView> slices;

  static const _header = TextStyle(fontWeight: FontWeight.bold);

  @override
  Widget build(BuildContext context) {
    if (slices.isEmpty) {
      return const Padding(
        padding: EdgeInsets.symmetric(vertical: 16.0),
        child: Center(child: Text('No time recorded on this day')),
      );
    }
    return Table(
      children: [
        const TableRow(children: [
          Text('Start', style: _header),
          Text('Stop', style: _header),
          Text('Duration', style: _header),
        ]),
        for (final s in slices)
          TableRow(children: [
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 4.0),
              child: Text(s.fromPreviousDay ? '← ${s.start}' : s.start),
            ),
            Text(s.running
                ? 'running'
                : s.continuesNextDay
                    ? '24:00 →'
                    : s.end),
            Text(s.duration),
          ]),
      ],
    );
  }
}
