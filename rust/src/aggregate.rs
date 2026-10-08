// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! Pure time accounting: punches -> intervals -> per-day slices -> totals.
//!
//! Day borders are local midnights in the UTC offset of the punch-in that opened
//! an interval. This keeps past days stable if the phone's timezone changes
//! later. (A single interval that spans a DST change *and* more than a day is
//! off by the DST shift for the far border; not worth the complexity.)

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, TimeZone};

use crate::db::{Punch, PunchKind};

/// A punch-in with its matching punch-out; `end` is `None` while still running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interval {
    pub start: DateTime<FixedOffset>,
    pub end: Option<DateTime<FixedOffset>>,
    /// Id of the punch-in and, if there is one, of the punch-out.
    pub in_id: i64,
    pub out_id: Option<i64>,
}

/// Pairs punches (ordered by time) into intervals. Stray punches that break the
/// in/out alternation are ignored.
pub fn intervals(punches: &[Punch]) -> Vec<Interval> {
    let mut out = Vec::new();
    let mut open: Option<&Punch> = None;
    for p in punches {
        match (open, p.kind) {
            (None, PunchKind::In) => open = Some(p),
            (Some(start), PunchKind::Out) => {
                out.push(Interval {
                    start: start.ts,
                    end: Some(p.ts),
                    in_id: start.id,
                    out_id: Some(p.id),
                });
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        out.push(Interval { start: start.ts, end: None, in_id: start.id, out_id: None });
    }
    out
}

/// The part of an interval that falls on a single day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaySlice {
    pub start: DateTime<FixedOffset>,
    pub end: DateTime<FixedOffset>,
    /// The interval began before this day (`start` is the day's midnight).
    pub from_previous_day: bool,
    /// The interval goes on after this day (`end` is the next midnight).
    pub continues_next_day: bool,
    /// The interval has no punch-out yet; `end` is `now`.
    pub running: bool,
    /// The whole interval this slice is part of, for editing.
    pub interval: Interval,
}

impl DaySlice {
    pub fn seconds(&self) -> i64 {
        (self.end - self.start).num_seconds()
    }
}

fn midnight(date: NaiveDate, offset: FixedOffset) -> DateTime<FixedOffset> {
    // A fixed offset has no gaps or folds, so the mapping is always unique.
    offset
        .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        .unwrap()
}

/// All slices of `intervals` that lie on `date`. Open intervals run up to `now`.
pub fn slices_for_day(
    intervals: &[Interval],
    date: NaiveDate,
    now: DateTime<FixedOffset>,
) -> Vec<DaySlice> {
    let mut slices = Vec::new();
    for iv in intervals {
        let offset = *iv.start.offset();
        let day_start = midnight(date, offset);
        let day_end = midnight(date + Duration::days(1), offset);
        let running = iv.end.is_none();
        // Never let a running interval end before it started (clock skew).
        let iv_end = iv.end.unwrap_or(now).max(iv.start);

        let start = iv.start.max(day_start);
        let end = iv_end.min(day_end);
        let zero_length_on_day = iv.start == iv_end && iv.start >= day_start && iv.start < day_end;
        if start < end || zero_length_on_day {
            slices.push(DaySlice {
                start,
                end,
                from_previous_day: iv.start < day_start,
                continues_next_day: iv_end > day_end,
                running,
                interval: iv.clone(),
            });
        }
    }
    slices.sort_by_key(|s| s.start);
    slices
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DaySummary {
    /// Sum of all slices, truncated to whole minutes.
    pub gross_min: i64,
    /// `gross_min - pause`, never below zero.
    pub worked_min: i64,
    /// `worked_min - target`; negative means time is missing.
    pub diff_min: i64,
    /// `worked_min` as hours with two decimals.
    pub decimal_hours: f64,
}

pub fn summarize(slices: &[DaySlice], pause_min: i64, target_min: i64) -> DaySummary {
    let gross_min = slices.iter().map(DaySlice::seconds).sum::<i64>() / 60;
    let worked_min = (gross_min - pause_min).max(0);
    DaySummary {
        gross_min,
        worked_min,
        diff_min: worked_min - target_min,
        decimal_hours: (worked_min as f64 / 60.0 * 100.0).round() / 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn iv(start: &str, end: Option<&str>) -> Interval {
        Interval { start: at(start), end: end.map(at), in_id: 0, out_id: None }
    }

    fn punch(id: i64, ts: &str, kind: PunchKind) -> Punch {
        Punch { id, ts: at(ts), kind }
    }

    const NOW: &str = "2026-10-09T12:00:00+02:00";

    #[test]
    fn pairs_punches_into_intervals() {
        let punches = [
            punch(1, "2026-10-08T08:00:00+02:00", PunchKind::In),
            punch(2, "2026-10-08T12:00:00+02:00", PunchKind::Out),
            punch(3, "2026-10-08T13:00:00+02:00", PunchKind::In),
        ];
        assert_eq!(
            intervals(&punches),
            [
                Interval {
                    start: at("2026-10-08T08:00:00+02:00"),
                    end: Some(at("2026-10-08T12:00:00+02:00")),
                    in_id: 1,
                    out_id: Some(2),
                },
                Interval { start: at("2026-10-08T13:00:00+02:00"), end: None, in_id: 3, out_id: None },
            ]
        );
    }

    #[test]
    fn simple_day_with_pause() {
        let ivs = [iv("2026-10-08T08:00:00+02:00", Some("2026-10-08T17:00:00+02:00"))];
        let slices = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        let s = summarize(&slices, 30, 444);
        assert_eq!(s.gross_min, 540);
        assert_eq!(s.worked_min, 510);
        assert_eq!(s.decimal_hours, 8.5);
        assert_eq!(s.diff_min, 66);
    }

    #[test]
    fn splits_interval_across_midnight() {
        let ivs = [iv("2026-10-08T23:00:00+02:00", Some("2026-10-09T02:00:00+02:00"))];

        let d1 = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        assert_eq!(d1.len(), 1);
        assert_eq!(d1[0].seconds(), 3600);
        assert!(!d1[0].from_previous_day && d1[0].continues_next_day);

        let d2 = slices_for_day(&ivs, day("2026-10-09"), at(NOW));
        assert_eq!(d2.len(), 1);
        assert_eq!(d2[0].seconds(), 2 * 3600);
        assert!(d2[0].from_previous_day && !d2[0].continues_next_day);

        assert!(slices_for_day(&ivs, day("2026-10-07"), at(NOW)).is_empty());
        assert!(slices_for_day(&ivs, day("2026-10-10"), at(NOW)).is_empty());
    }

    #[test]
    fn interval_spanning_several_days_fills_middle_days() {
        let ivs = [iv("2026-10-07T20:00:00+02:00", Some("2026-10-09T04:00:00+02:00"))];
        let mid = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        assert_eq!(mid[0].seconds(), 24 * 3600);
        assert!(mid[0].from_previous_day && mid[0].continues_next_day);
    }

    #[test]
    fn interval_ending_exactly_at_midnight_leaves_next_day_empty() {
        let ivs = [iv("2026-10-08T22:00:00+02:00", Some("2026-10-09T00:00:00+02:00"))];
        assert_eq!(slices_for_day(&ivs, day("2026-10-08"), at(NOW))[0].seconds(), 2 * 3600);
        assert!(slices_for_day(&ivs, day("2026-10-09"), at(NOW)).is_empty());
    }

    #[test]
    fn open_interval_runs_up_to_now() {
        let ivs = [iv("2026-10-09T08:00:00+02:00", None)];
        let slices = slices_for_day(&ivs, day("2026-10-09"), at(NOW));
        assert!(slices[0].running);
        assert_eq!(slices[0].seconds(), 4 * 3600);
    }

    #[test]
    fn open_interval_over_midnight_counts_on_both_days() {
        let ivs = [iv("2026-10-08T22:00:00+02:00", None)];
        let d1 = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        let d2 = slices_for_day(&ivs, day("2026-10-09"), at(NOW));
        assert_eq!(d1[0].seconds(), 2 * 3600);
        assert_eq!(d2[0].seconds(), 12 * 3600);
        assert!(d2[0].running && d2[0].from_previous_day);
    }

    #[test]
    fn day_is_cut_in_the_offset_of_the_punch_in() {
        // In at 23:00+02:00 (21:00Z), out at 21:30-04:00 (01:30Z, 4.5h later).
        // The border is midnight in +02:00, whatever offset the punch-out has.
        let ivs = [iv("2026-10-08T23:00:00+02:00", Some("2026-10-08T21:30:00-04:00"))];
        let d1 = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        let d2 = slices_for_day(&ivs, day("2026-10-09"), at(NOW));
        assert_eq!(d1[0].seconds(), 3600);
        assert_eq!(d2[0].seconds(), 3 * 3600 + 1800);
    }

    #[test]
    fn dst_change_day_counts_elapsed_time() {
        // Clocks go back at 03:00 CEST -> 02:00 CET on 2026-10-25.
        let ivs = [iv("2026-10-25T01:30:00+02:00", Some("2026-10-25T02:30:00+01:00"))];
        let slices = slices_for_day(&ivs, day("2026-10-25"), at("2026-10-26T12:00:00+01:00"));
        assert_eq!(slices[0].seconds(), 2 * 3600);
    }

    #[test]
    fn several_intervals_are_summed_and_sorted() {
        let ivs = [
            iv("2026-10-08T13:00:00+02:00", Some("2026-10-08T17:00:00+02:00")),
            iv("2026-10-08T08:00:00+02:00", Some("2026-10-08T12:00:00+02:00")),
        ];
        let slices = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        assert!(slices[0].start < slices[1].start);
        assert_eq!(summarize(&slices, 0, 0).gross_min, 8 * 60);
    }

    #[test]
    fn pause_larger_than_work_floors_at_zero() {
        let ivs = [iv("2026-10-08T08:00:00+02:00", Some("2026-10-08T08:20:00+02:00"))];
        let slices = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        let s = summarize(&slices, 30, 444);
        assert_eq!(s.worked_min, 0);
        assert_eq!(s.diff_min, -444);
    }

    #[test]
    fn minutes_are_truncated_over_the_day_not_per_slice() {
        let ivs = [
            iv("2026-10-08T08:00:00+02:00", Some("2026-10-08T08:00:40+02:00")),
            iv("2026-10-08T09:00:00+02:00", Some("2026-10-08T09:00:40+02:00")),
        ];
        let slices = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        assert_eq!(summarize(&slices, 0, 0).gross_min, 1);
    }

    #[test]
    fn decimal_hours_have_two_decimals() {
        let ivs = [iv("2026-10-08T08:00:00+02:00", Some("2026-10-08T15:24:00+02:00"))];
        let slices = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        assert_eq!(summarize(&slices, 0, 444).decimal_hours, 7.4);
        let ivs = [iv("2026-10-08T08:00:00+02:00", Some("2026-10-08T08:20:00+02:00"))];
        let slices = slices_for_day(&ivs, day("2026-10-08"), at(NOW));
        assert_eq!(summarize(&slices, 0, 0).decimal_hours, 0.33);
    }
}
