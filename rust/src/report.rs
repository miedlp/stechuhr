// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! Per-day view: pause and target handling plus the assembled day report.

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate};
use rusqlite::{params, OptionalExtension};

use crate::aggregate::{self, DaySlice, DaySummary};
use crate::db::{Punch, Result, Store};

#[derive(Debug, Clone, PartialEq)]
pub struct DayReport {
    pub date: NaiveDate,
    pub slices: Vec<DaySlice>,
    pub pause_min: i64,
    pub target_min: i64,
    /// The target was set explicitly for this day rather than taken from the schedule.
    pub target_is_override: bool,
    pub summary: DaySummary,
}

impl Store {
    /// Sets the pause to subtract on `date` (0 clears it).
    pub fn set_pause(&self, date: NaiveDate, pause_min: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO days (date, pause_min) VALUES (?1, ?2)
             ON CONFLICT(date) DO UPDATE SET pause_min = excluded.pause_min",
            params![date.to_string(), pause_min.max(0)],
        )?;
        Ok(())
    }

    /// Overrides the target for `date`; `None` goes back to the schedule.
    pub fn set_target(&self, date: NaiveDate, target_min: Option<i64>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO days (date, target_min) VALUES (?1, ?2)
             ON CONFLICT(date) DO UPDATE SET target_min = excluded.target_min",
            params![date.to_string(), target_min.map(|m| m.max(0))],
        )?;
        Ok(())
    }

    /// Defines the default target per weekday (Monday first) for all days from
    /// `valid_from` on, until a later schedule takes over. Earlier days keep
    /// the schedule they had, as do days with an explicit override.
    pub fn set_target_schedule(&self, valid_from: NaiveDate, minutes: [i64; 7]) -> Result<()> {
        for (weekday, m) in minutes.iter().enumerate() {
            self.conn.execute(
                "INSERT INTO target_schedules (valid_from, weekday, minutes) VALUES (?1, ?2, ?3)
                 ON CONFLICT(valid_from, weekday) DO UPDATE SET minutes = excluded.minutes",
                params![valid_from.to_string(), weekday as i64, (*m).max(0)],
            )?;
        }
        Ok(())
    }

    /// The default target per weekday (Monday first) that applies on `date`.
    pub fn target_schedule(&self, date: NaiveDate) -> Result<[i64; 7]> {
        let mut schedule = [0; 7];
        let mut stmt = self.conn.prepare(
            "SELECT weekday, minutes FROM target_schedules
             WHERE valid_from = (SELECT MAX(valid_from) FROM target_schedules WHERE valid_from <= ?1)",
        )?;
        let rows = stmt.query_map([date.to_string()], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (weekday, minutes) = row?;
            // The CHECK constraint keeps weekday within 0..=6.
            schedule[weekday as usize] = minutes;
        }
        Ok(schedule)
    }

    pub(crate) fn scheduled_target(&self, date: NaiveDate) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT minutes FROM target_schedules
             WHERE weekday = ?1
               AND valid_from = (SELECT MAX(valid_from) FROM target_schedules WHERE valid_from <= ?2)",
            params![date.weekday().num_days_from_monday(), date.to_string()],
            |r| r.get(0),
        )?)
    }

    /// All punches up to the end of `date` (plus slack for timezones), oldest
    /// first. Everything earlier is needed to know whether an interval is open
    /// across midnight; at the data volume of one person this is cheap.
    fn punches_through(&self, date: NaiveDate) -> Result<Vec<Punch>> {
        let limit = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
            + Duration::days(2).num_seconds();
        self.punches_before(limit)
    }

    /// The pause and the manually set target (if any) stored for `date`.
    pub(crate) fn day_settings(&self, date: NaiveDate) -> Result<(i64, Option<i64>)> {
        Ok(self
            .conn
            .query_row(
                "SELECT pause_min, target_min FROM days WHERE date = ?1",
                [date.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((0, None)))
    }

    fn build_day(
        &self,
        date: NaiveDate,
        intervals: &[aggregate::Interval],
        now: DateTime<FixedOffset>,
    ) -> Result<DayReport> {
        let slices = aggregate::slices_for_day(intervals, date, now);

        let (pause_min, override_min) = self.day_settings(date)?;
        let target_min = match override_min {
            Some(m) => m,
            None => self.scheduled_target(date)?,
        };

        Ok(DayReport {
            date,
            summary: aggregate::summarize(&slices, pause_min, target_min),
            slices,
            pause_min,
            target_min,
            target_is_override: override_min.is_some(),
        })
    }

    /// Everything the day view needs. `now` is used for a still running interval.
    pub fn get_day(&self, date: NaiveDate, now: DateTime<FixedOffset>) -> Result<DayReport> {
        let intervals = aggregate::intervals(&self.punches_through(date)?);
        self.build_day(date, &intervals, now)
    }

    /// Reports for every day from `first` to `last` inclusive, from a single
    /// read of the punches.
    pub fn days_between(
        &self,
        first: NaiveDate,
        last: NaiveDate,
        now: DateTime<FixedOffset>,
    ) -> Result<Vec<DayReport>> {
        let intervals = aggregate::intervals(&self.punches_through(last)?);
        let count = (last - first).num_days() + 1;
        (0..count)
            .map(|i| self.build_day(first + Duration::days(i), &intervals, now))
            .collect()
    }

    /// The Monday-to-Sunday week containing `date`, with totals.
    pub fn get_week(&self, date: NaiveDate, now: DateTime<FixedOffset>) -> Result<WeekReport> {
        let monday = date - Duration::days(date.weekday().num_days_from_monday() as i64);
        let days = self.days_between(monday, monday + Duration::days(6), now)?;

        let pause_min = days.iter().map(|d| d.pause_min).sum();
        let target_min = days.iter().map(|d| d.target_min).sum();
        let worked_min = days.iter().map(|d| d.summary.worked_min).sum::<i64>();
        Ok(WeekReport {
            monday,
            pause_min,
            target_min,
            worked_min,
            diff_min: worked_min - target_min,
            days,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeekReport {
    pub monday: NaiveDate,
    pub days: Vec<DayReport>,
    pub pause_min: i64,
    pub target_min: i64,
    pub worked_min: i64,
    pub diff_min: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::PunchKind;

    fn at(s: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    const NOW: &str = "2026-10-20T12:00:00+02:00";

    #[test]
    fn default_targets_follow_the_weekday() {
        let store = Store::open_in_memory().unwrap();
        // 2026-10-08 is a Thursday, 2026-10-10 a Saturday.
        assert_eq!(store.get_day(day("2026-10-08"), at(NOW)).unwrap().target_min, 444);
        assert_eq!(store.get_day(day("2026-10-10"), at(NOW)).unwrap().target_min, 0);
        assert_eq!(store.get_day(day("2026-10-11"), at(NOW)).unwrap().target_min, 0);
    }

    #[test]
    fn full_day_with_pause_and_target() {
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-08T08:00:00+02:00")).unwrap();
        store.punch(PunchKind::Out, at("2026-10-08T17:00:00+02:00")).unwrap();
        store.set_pause(day("2026-10-08"), 30).unwrap();

        let d = store.get_day(day("2026-10-08"), at(NOW)).unwrap();
        assert_eq!(d.slices.len(), 1);
        assert_eq!(d.pause_min, 30);
        assert_eq!(d.summary.worked_min, 510);
        assert_eq!(d.summary.decimal_hours, 8.5);
        assert_eq!(d.summary.diff_min, 510 - 444);
    }

    #[test]
    fn midnight_split_end_to_end() {
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-08T23:00:00+02:00")).unwrap();
        store.punch(PunchKind::Out, at("2026-10-09T02:00:00+02:00")).unwrap();
        assert_eq!(store.get_day(day("2026-10-08"), at(NOW)).unwrap().summary.worked_min, 60);
        assert_eq!(store.get_day(day("2026-10-09"), at(NOW)).unwrap().summary.worked_min, 120);
    }

    #[test]
    fn running_interval_from_an_earlier_day_is_found() {
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-18T22:00:00+02:00")).unwrap();
        let d = store.get_day(day("2026-10-19"), at(NOW)).unwrap();
        assert_eq!(d.slices.len(), 1);
        assert!(d.slices[0].running && d.slices[0].from_previous_day);
    }

    #[test]
    fn later_punches_do_not_leak_into_earlier_days() {
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-12T08:00:00+02:00")).unwrap();
        store.punch(PunchKind::Out, at("2026-10-12T09:00:00+02:00")).unwrap();
        let d = store.get_day(day("2026-10-08"), at(NOW)).unwrap();
        assert!(d.slices.is_empty());
    }

    #[test]
    fn target_override_and_reset() {
        let store = Store::open_in_memory().unwrap();
        let d = day("2026-10-08");
        store.set_target(d, Some(240)).unwrap();
        let r = store.get_day(d, at(NOW)).unwrap();
        assert_eq!((r.target_min, r.target_is_override), (240, true));
        store.set_target(d, None).unwrap();
        let r = store.get_day(d, at(NOW)).unwrap();
        assert_eq!((r.target_min, r.target_is_override), (444, false));
    }

    #[test]
    fn pause_and_target_do_not_clobber_each_other() {
        let store = Store::open_in_memory().unwrap();
        let d = day("2026-10-08");
        store.set_pause(d, 45).unwrap();
        store.set_target(d, Some(300)).unwrap();
        store.set_pause(d, 15).unwrap();
        let r = store.get_day(d, at(NOW)).unwrap();
        assert_eq!((r.pause_min, r.target_min), (15, 300));
    }

    #[test]
    fn new_schedule_applies_from_its_date_only() {
        let store = Store::open_in_memory().unwrap();
        // New contract from 2026-10-12: 8h, Monday to Thursday.
        store
            .set_target_schedule(day("2026-10-12"), [480, 480, 480, 480, 0, 0, 0])
            .unwrap();
        let target = |d: &str| store.get_day(day(d), at(NOW)).unwrap().target_min;
        assert_eq!(target("2026-10-09"), 444); // Friday before: old schedule
        assert_eq!(target("2026-10-12"), 480); // Monday: new
        assert_eq!(target("2026-10-16"), 0); // Friday after: new
    }

    #[test]
    fn target_schedule_lookup_by_date() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.target_schedule(day("2026-10-08")).unwrap(), [444, 444, 444, 444, 444, 0, 0]);
        store.set_target_schedule(day("2026-10-12"), [480, 480, 480, 480, 0, 0, 0]).unwrap();
        assert_eq!(store.target_schedule(day("2026-10-11")).unwrap(), [444, 444, 444, 444, 444, 0, 0]);
        assert_eq!(store.target_schedule(day("2026-10-12")).unwrap(), [480, 480, 480, 480, 0, 0, 0]);
        assert_eq!(store.target_schedule(day("2030-01-01")).unwrap(), [480, 480, 480, 480, 0, 0, 0]);
    }

    #[test]
    fn override_wins_over_schedule_changes() {
        let store = Store::open_in_memory().unwrap();
        store.set_target(day("2026-10-13"), Some(100)).unwrap();
        store.set_target_schedule(day("2026-10-01"), [480; 7]).unwrap();
        assert_eq!(store.get_day(day("2026-10-13"), at(NOW)).unwrap().target_min, 100);
    }

    #[test]
    fn negative_inputs_are_clamped() {
        let store = Store::open_in_memory().unwrap();
        let d = day("2026-10-08");
        store.set_pause(d, -5).unwrap();
        store.set_target(d, Some(-5)).unwrap();
        let r = store.get_day(d, at(NOW)).unwrap();
        assert_eq!((r.pause_min, r.target_min), (0, 0));
    }

    #[test]
    fn week_covers_monday_to_sunday_with_totals() {
        let store = Store::open_in_memory().unwrap();
        // Week of 2026-10-05 (Mon) .. 2026-10-11 (Sun).
        for (d, h_in, h_out) in [(5, 8, 16), (6, 8, 12)] {
            store.punch(PunchKind::In, at(&format!("2026-10-{d:02}T{h_in:02}:00:00+02:00"))).unwrap();
            store.punch(PunchKind::Out, at(&format!("2026-10-{d:02}T{h_out:02}:00:00+02:00"))).unwrap();
        }
        // Saturday work across midnight into Sunday.
        store.punch(PunchKind::In, at("2026-10-10T23:00:00+02:00")).unwrap();
        store.punch(PunchKind::Out, at("2026-10-11T01:00:00+02:00")).unwrap();
        store.set_pause(day("2026-10-05"), 30).unwrap();
        // A punch in the next week must not leak in.
        store.punch(PunchKind::In, at("2026-10-12T08:00:00+02:00")).unwrap();
        store.punch(PunchKind::Out, at("2026-10-12T09:00:00+02:00")).unwrap();

        // Any date in the week gives the same result.
        let w = store.get_week(day("2026-10-08"), at(NOW)).unwrap();
        assert_eq!(w, store.get_week(day("2026-10-11"), at(NOW)).unwrap());

        assert_eq!(w.monday, day("2026-10-05"));
        assert_eq!(w.days.len(), 7);
        assert_eq!(w.days[0].summary.worked_min, 7 * 60 + 30); // 8h - 30min pause
        assert_eq!(w.days[1].summary.worked_min, 4 * 60);
        assert_eq!(w.days[5].summary.worked_min, 60); // Saturday 23:00-24:00
        assert_eq!(w.days[6].summary.worked_min, 60); // Sunday 00:00-01:00
        assert_eq!(w.worked_min, 7 * 60 + 30 + 4 * 60 + 60 + 60);
        assert_eq!(w.pause_min, 30);
        assert_eq!(w.target_min, 5 * 444);
        assert_eq!(w.diff_min, w.worked_min - 5 * 444);
    }

    #[test]
    fn week_of_a_sunday_starts_on_the_monday_before() {
        let store = Store::open_in_memory().unwrap();
        let w = store.get_week(day("2026-10-11"), at(NOW)).unwrap();
        assert_eq!(w.monday, day("2026-10-05"));
        let w = store.get_week(day("2026-10-05"), at(NOW)).unwrap();
        assert_eq!(w.monday, day("2026-10-05"));
    }
}
