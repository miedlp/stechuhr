// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

/// A point in time as the backend stores it: unix seconds plus the UTC offset
/// that was valid where it was punched.
class Moment {
  const Moment(this.unix, this.offsetSecs);

  /// Interprets [local] in the phone's current timezone.
  factory Moment.fromLocal(DateTime local) => Moment(
    local.millisecondsSinceEpoch ~/ 1000,
    local.timeZoneOffset.inSeconds,
  );

  final int unix;
  final int offsetSecs;

  /// The wall-clock time in this moment's own offset, as a UTC-flagged
  /// [DateTime] (only its fields are meaningful).
  DateTime get wallClock => DateTime.fromMillisecondsSinceEpoch(
    unix * 1000,
    isUtc: true,
  ).add(Duration(seconds: offsetSecs));

  /// Whether [local] shows the same date and time (to the minute) as this
  /// moment does on its own wall clock.
  bool sameMinuteAs(DateTime local) {
    final w = wallClock;
    return w.year == local.year &&
        w.month == local.month &&
        w.day == local.day &&
        w.hour == local.hour &&
        w.minute == local.minute;
  }

  @override
  bool operator ==(Object other) =>
      other is Moment && other.unix == unix && other.offsetSecs == offsetSecs;

  @override
  int get hashCode => Object.hash(unix, offsetSecs);

  @override
  String toString() => 'Moment($unix, $offsetSecs)';
}
