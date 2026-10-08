// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! The API the Flutter UI talks to. Thin on purpose: logic lives in
//! `crate::db`, `crate::aggregate` and `crate::report`.
//!
//! Dart passes in the current time as unix seconds plus the phone's UTC offset
//! (`DateTime.now().timeZoneOffset`), because Rust cannot reliably detect the
//! local timezone on Android. Dates are `YYYY-MM-DD` strings.

use std::sync::Mutex;

use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone};

use crate::api::formatter::format_duration;
use crate::db::{PunchKind, Store};
use crate::report::DayReport;

static STORE: Mutex<Option<Store>> = Mutex::new(None);

/// One worked stretch on the displayed day, with times in the local time of the punch.
pub struct SliceView {
    /// `HH:MM`
    pub start: String,
    /// `HH:MM`
    pub end: String,
    /// `HHh MMm`
    pub duration: String,
    /// The stretch began on an earlier day.
    pub from_previous_day: bool,
    /// The stretch goes on after this day.
    pub continues_next_day: bool,
    /// Still punched in; `end` is the current time.
    pub running: bool,
}

pub struct DayView {
    pub slices: Vec<SliceView>,
    pub pause_min: i64,
    pub target_min: i64,
    pub target_is_override: bool,
    pub worked_min: i64,
    /// Worked minus target; negative if time is missing.
    pub diff_min: i64,
    /// `HHh MMm`
    pub pause_text: String,
    pub target_text: String,
    pub worked_text: String,
    pub diff_text: String,
    /// Worked time as hours with two decimals, e.g. `8.50`.
    pub decimal_hours_text: String,
}

fn day_view(r: &DayReport) -> DayView {
    DayView {
        slices: r
            .slices
            .iter()
            .map(|s| SliceView {
                start: s.start.format("%H:%M").to_string(),
                end: s.end.format("%H:%M").to_string(),
                duration: format_duration(s.seconds() / 60),
                from_previous_day: s.from_previous_day,
                continues_next_day: s.continues_next_day,
                running: s.running,
            })
            .collect(),
        pause_min: r.pause_min,
        target_min: r.target_min,
        target_is_override: r.target_is_override,
        worked_min: r.summary.worked_min,
        diff_min: r.summary.diff_min,
        pause_text: format_duration(r.pause_min),
        target_text: format_duration(r.target_min),
        worked_text: format_duration(r.summary.worked_min),
        diff_text: format_duration(r.summary.diff_min),
        decimal_hours_text: format!("{:.2}", r.summary.decimal_hours),
    }
}

fn parse_date(date: &str) -> Result<NaiveDate, String> {
    date.parse().map_err(|_| format!("invalid date '{date}', expected YYYY-MM-DD"))
}

fn local_time(unix_secs: i64, utc_offset_secs: i32) -> Result<DateTime<FixedOffset>, String> {
    FixedOffset::east_opt(utc_offset_secs)
        .and_then(|o| o.timestamp_opt(unix_secs, 0).single())
        .ok_or_else(|| format!("invalid time {unix_secs} / offset {utc_offset_secs}"))
}

fn with_store<T>(f: impl FnOnce(&Store) -> crate::db::Result<T>) -> Result<T, String> {
    let guard = STORE.lock().map_err(|_| "database lock poisoned".to_string())?;
    let store = guard.as_ref().ok_or("database not initialised")?;
    f(store).map_err(|e| e.to_string())
}

/// Opens (or creates) the database. Call once at startup.
pub fn init_store(db_path: String) -> Result<(), String> {
    let store = Store::open(&db_path).map_err(|e| e.to_string())?;
    *STORE.lock().map_err(|_| "database lock poisoned".to_string())? = Some(store);
    Ok(())
}

pub fn is_punched_in() -> Result<bool, String> {
    with_store(|s| s.is_punched_in())
}

/// Records a punch-in (`is_in`) or punch-out at the given time.
pub fn punch(is_in: bool, now_unix: i64, utc_offset_secs: i32) -> Result<(), String> {
    let now = local_time(now_unix, utc_offset_secs)?;
    let kind = if is_in { PunchKind::In } else { PunchKind::Out };
    with_store(|s| s.punch(kind, now).map(|_| ()))
}

pub fn get_day(date: String, now_unix: i64, utc_offset_secs: i32) -> Result<DayView, String> {
    let date = parse_date(&date)?;
    let now = local_time(now_unix, utc_offset_secs)?;
    with_store(|s| s.get_day(date, now)).map(|r| day_view(&r))
}

pub fn set_pause(date: String, minutes: i64) -> Result<(), String> {
    let date = parse_date(&date)?;
    with_store(|s| s.set_pause(date, minutes))
}

/// Overrides the target of one day; `None` returns to the default schedule.
pub fn set_target(date: String, minutes: Option<i64>) -> Result<(), String> {
    let date = parse_date(&date)?;
    with_store(|s| s.set_target(date, minutes))
}

/// The default target per weekday (Monday first, 7 values in minutes) that
/// applies on `date`.
pub fn get_target_schedule(date: String) -> Result<Vec<i32>, String> {
    let date = parse_date(&date)?;
    with_store(|s| s.target_schedule(date)).map(|a| a.iter().map(|&m| m as i32).collect())
}

/// Sets the default target per weekday for all days from `valid_from` on.
/// Earlier days and days with an explicit target keep theirs.
pub fn set_target_schedule(valid_from: String, minutes: Vec<i32>) -> Result<(), String> {
    let date = parse_date(&valid_from)?;
    let minutes: [i32; 7] = minutes
        .try_into()
        .map_err(|m: Vec<i32>| format!("expected 7 weekday targets, got {}", m.len()))?;
    with_store(|s| s.set_target_schedule(date, minutes.map(i64::from)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_view_formats_for_the_ui() {
        let store = Store::open_in_memory().unwrap();
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap();
        store.punch(PunchKind::In, at("2026-10-08T08:00:00+02:00")).unwrap();
        store.punch(PunchKind::Out, at("2026-10-08T17:00:00+02:00")).unwrap();
        store.punch(PunchKind::In, at("2026-10-08T23:00:00+02:00")).unwrap();
        store.set_pause("2026-10-08".parse().unwrap(), 30).unwrap();

        let r = store
            .get_day("2026-10-08".parse().unwrap(), at("2026-10-09T01:00:00+02:00"))
            .unwrap();
        let v = day_view(&r);

        assert_eq!(v.slices.len(), 2);
        assert_eq!((v.slices[0].start.as_str(), v.slices[0].end.as_str()), ("08:00", "17:00"));
        assert_eq!(v.slices[0].duration, "09h 00m");
        assert_eq!(v.slices[1].duration, "01h 00m");
        assert!(v.slices[1].running);
        assert_eq!(v.slices[1].start, "23:00");
        assert!(v.slices[1].continues_next_day);
        assert_eq!(v.worked_text, "09h 30m"); // 9h + 1h until midnight - 30m pause
        assert_eq!(v.decimal_hours_text, "9.50");
        assert_eq!(v.target_text, "07h 24m");
        assert_eq!(v.diff_text, "02h 06m");
        assert_eq!(v.pause_text, "00h 30m");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_date("08.10.2026").is_err());
        assert!(local_time(0, 100_000).is_err());
        assert_eq!(local_time(0, 3600).unwrap().to_rfc3339(), "1970-01-01T01:00:00+01:00");
    }
}
