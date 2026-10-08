// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

import 'package:intl/intl.dart';

/// The backend takes the current time as unix seconds plus the phone's UTC
/// offset, as Rust cannot reliably detect the local timezone on Android.
int nowUnix() => DateTime.now().millisecondsSinceEpoch ~/ 1000;

int utcOffsetSecs() => DateTime.now().timeZoneOffset.inSeconds;

/// `YYYY-MM-DD`, the date format used by the backend.
String dateKey(DateTime date) => DateFormat('yyyy-MM-dd').format(date);

bool isSameDay(DateTime a, DateTime b) =>
    a.year == b.year && a.month == b.month && a.day == b.day;
