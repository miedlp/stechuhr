// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:flutter/material.dart';

import 'package:stechuhr/src/rust/api/timelog.dart';

/// The punched stretches of one day: start, stop and duration. Tapping a row
/// reports it so that it can be corrected.
class TimeLog extends StatelessWidget {
  const TimeLog({super.key, required this.slices, this.onTapSlice});

  final List<SliceView> slices;
  final ValueChanged<SliceView>? onTapSlice;

  static const _header = TextStyle(fontWeight: FontWeight.bold);

  @override
  Widget build(BuildContext context) {
    if (slices.isEmpty) {
      return const Padding(
        padding: EdgeInsets.symmetric(vertical: 16.0),
        child: Center(child: Text('No time recorded on this day')),
      );
    }
    Widget cells(List<String> texts, {TextStyle? style}) => Row(
      children: [for (final t in texts) Expanded(child: Text(t, style: style))],
    );
    return Column(
      children: [
        cells(const ['Start', 'Stop', 'Duration'], style: _header),
        const SizedBox(height: 4),
        for (final s in slices)
          InkWell(
            onTap: onTapSlice == null ? null : () => onTapSlice!(s),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 8.0),
              child: cells([
                s.fromPreviousDay ? '← ${s.start}' : s.start,
                s.running
                    ? 'running'
                    : s.continuesNextDay
                    ? '24:00 →'
                    : s.end,
                s.duration,
              ]),
            ),
          ),
      ],
    );
  }
}
