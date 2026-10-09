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

use chrono::{Datelike, DateTime, Duration, FixedOffset, NaiveDate, TimeZone};

use crate::api::formatter::format_duration;
use crate::csv_io::{CsvKind, DaysImportReport, ImportReport};
use crate::db::{PunchKind, Store};
use crate::report::{DayReport, WeekReport};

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
    /// Ids of the punches this stretch consists of (`out_id` is `None` while running).
    pub in_id: i64,
    pub out_id: Option<i64>,
    /// The whole stretch, also if it reaches into other days, as unix seconds
    /// and the UTC offset of each punch. `end_*` are `None` while running.
    pub start_unix: i64,
    pub start_utc_offset_secs: i32,
    pub end_unix: Option<i64>,
    pub end_utc_offset_secs: Option<i32>,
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
                in_id: s.interval.in_id,
                out_id: s.interval.out_id,
                start_unix: s.interval.start.timestamp(),
                start_utc_offset_secs: s.interval.start.offset().local_minus_utc(),
                end_unix: s.interval.end.map(|e| e.timestamp()),
                end_utc_offset_secs: s.interval.end.map(|e| e.offset().local_minus_utc()),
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

/// One row of the week table: a day or the sum of the week.
pub struct WeekRowView {
    /// `Mon 6` for a day, `Sum` for the total.
    pub label: String,
    /// `YYYY-MM-DD`; empty for the sum row.
    pub date: String,
    /// `HHh MMm`
    pub pause_text: String,
    pub target_text: String,
    pub worked_text: String,
    pub diff_text: String,
    /// Worked time as hours with two decimals, e.g. `8.50`.
    pub decimal_hours_text: String,
}

pub struct WeekView {
    pub iso_week: u32,
    pub iso_year: i32,
    /// `YYYY-MM-DD` of the Monday.
    pub first_date: String,
    /// `YYYY-MM-DD` of the Sunday.
    pub last_date: String,
    /// Monday to Sunday.
    pub days: Vec<WeekRowView>,
    pub total: WeekRowView,
}

/// A problem with a row of an imported file.
pub struct ImportConflictView {
    /// Line in the file (the header is line 1).
    pub line: u32,
    pub text: String,
    pub reason: String,
}

pub struct ImportSummary {
    /// Data rows in the file.
    pub rows: u32,
    /// Days that appear in the file and are replaced as a whole.
    pub days_replaced: u32,
    /// Stretches added (in a preview: that would be added).
    pub added: u32,
    /// Stretches in the file that the app already has.
    pub unchanged: u32,
    /// Existing stretches on replaced days that are not in the file.
    pub removed: u32,
    /// Problems with rows. If there are any, nothing is imported.
    pub conflicts: Vec<ImportConflictView>,
}

fn import_summary(r: ImportReport) -> ImportSummary {
    ImportSummary {
        rows: r.rows as u32,
        days_replaced: r.days_replaced as u32,
        added: r.added as u32,
        unchanged: r.unchanged as u32,
        removed: r.removed as u32,
        conflicts: r
            .conflicts
            .into_iter()
            .map(|c| ImportConflictView { line: c.line as u32, text: c.text, reason: c.reason })
            .collect(),
    }
}

/// What a CSV file holds, judged by its header row.
pub enum CsvFileKind {
    /// `start,stop`: punched stretches.
    Times,
    /// `date,pause,target`: pauses and targets of single days.
    Days,
}

/// What importing a `date,pause,target` file does (or would do).
pub struct DaysImportSummary {
    /// Data rows in the file.
    pub rows: u32,
    /// Days whose pause and/or target changes.
    pub updated: u32,
    /// Days that already have the given values.
    pub unchanged: u32,
    /// Of `updated`: days that replace an existing pause or manual target.
    pub replaced: u32,
    pub conflicts: Vec<ImportConflictView>,
}

fn days_import_summary(r: DaysImportReport) -> DaysImportSummary {
    DaysImportSummary {
        rows: r.rows as u32,
        updated: r.updated as u32,
        unchanged: r.unchanged as u32,
        replaced: r.replaced as u32,
        conflicts: r
            .conflicts
            .into_iter()
            .map(|c| ImportConflictView { line: c.line as u32, text: c.text, reason: c.reason })
            .collect(),
    }
}

fn decimal_hours(minutes: i64) -> String {
    format!("{:.2}", (minutes as f64 / 60.0 * 100.0).round() / 100.0)
}

fn week_view(r: &WeekReport) -> WeekView {
    let days = r
        .days
        .iter()
        .map(|d| WeekRowView {
            label: d.date.format("%a %-d").to_string(),
            date: d.date.to_string(),
            pause_text: format_duration(d.pause_min),
            target_text: format_duration(d.target_min),
            worked_text: format_duration(d.summary.worked_min),
            diff_text: format_duration(d.summary.diff_min),
            decimal_hours_text: format!("{:.2}", d.summary.decimal_hours),
        })
        .collect();
    let iso = r.monday.iso_week();
    WeekView {
        iso_week: iso.week(),
        iso_year: iso.year(),
        first_date: r.monday.to_string(),
        last_date: (r.monday + Duration::days(6)).to_string(),
        days,
        total: WeekRowView {
            label: "Sum".to_string(),
            date: String::new(),
            pause_text: format_duration(r.pause_min),
            target_text: format_duration(r.target_min),
            worked_text: format_duration(r.worked_min),
            diff_text: format_duration(r.worked_min - r.target_min),
            decimal_hours_text: decimal_hours(r.worked_min),
        },
    }
}

fn parse_date(date: &str) -> Result<NaiveDate, String> {
    date.parse().map_err(|_| format!("invalid date '{date}', expected YYYY-MM-DD"))
}

pub(crate) fn local_time(unix_secs: i64, utc_offset_secs: i32) -> Result<DateTime<FixedOffset>, String> {
    FixedOffset::east_opt(utc_offset_secs)
        .and_then(|o| o.timestamp_opt(unix_secs, 0).single())
        .ok_or_else(|| format!("invalid time {unix_secs} / offset {utc_offset_secs}"))
}

fn optional_time(
    unix_secs: Option<i64>,
    utc_offset_secs: Option<i32>,
) -> Result<Option<DateTime<FixedOffset>>, String> {
    match (unix_secs, utc_offset_secs) {
        (Some(t), Some(o)) => local_time(t, o).map(Some),
        (None, None) => Ok(None),
        _ => Err("time and offset must be given together".to_string()),
    }
}

pub(crate) fn with_store<T>(f: impl FnOnce(&Store) -> crate::db::Result<T>) -> Result<T, String> {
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

/// Adds a stretch that was not punched. Without an end it is a running one,
/// which is only possible as the last stretch.
pub fn add_interval(
    start_unix: i64,
    start_utc_offset_secs: i32,
    end_unix: Option<i64>,
    end_utc_offset_secs: Option<i32>,
) -> Result<(), String> {
    let start = local_time(start_unix, start_utc_offset_secs)?;
    let end = optional_time(end_unix, end_utc_offset_secs)?;
    with_store(|s| s.add_interval(start, end))
}

/// Changes the times of the stretch made of the punches `in_id` and `out_id`.
/// An overlap or a stop before the start is rejected and nothing is changed.
pub fn update_interval(
    in_id: i64,
    out_id: Option<i64>,
    start_unix: i64,
    start_utc_offset_secs: i32,
    end_unix: Option<i64>,
    end_utc_offset_secs: Option<i32>,
) -> Result<(), String> {
    let start = local_time(start_unix, start_utc_offset_secs)?;
    let end = optional_time(end_unix, end_utc_offset_secs)?;
    with_store(|s| s.update_interval(in_id, out_id, start, end))
}

pub fn delete_interval(in_id: i64, out_id: Option<i64>) -> Result<(), String> {
    with_store(|s| s.delete_interval(in_id, out_id))
}

/// All punched stretches as CSV text (`start,stop`), oldest first.
pub fn export_times_csv() -> Result<String, String> {
    with_store(|s| s.export_times_csv())
}

/// One CSV row per day with pause, target and statistics, for spreadsheets.
pub fn export_days_csv(now_unix: i64, utc_offset_secs: i32) -> Result<String, String> {
    let now = local_time(now_unix, utc_offset_secs)?;
    with_store(|s| s.export_days_csv(now))
}

/// Tells a times file from a pauses-and-targets file by its header. The error
/// explains the expected formats.
pub fn detect_csv_kind(csv: String) -> Result<CsvFileKind, String> {
    crate::csv_io::detect_kind(&csv)
        .map(|k| match k {
            CsvKind::Times => CsvFileKind::Times,
            CsvKind::Days => CsvFileKind::Days,
        })
        .map_err(|e| e.to_string())
}

/// What importing this pauses-and-targets CSV would do. Writes nothing.
pub fn preview_days_csv(csv: String) -> Result<DaysImportSummary, String> {
    with_store(|s| s.import_days_csv(&csv, false)).map(days_import_summary)
}

/// Sets pauses and targets of single days from a `date,pause,target` CSV,
/// replacing what is there. Empty cells keep the current value. If any row has
/// a problem nothing is imported and the problems are returned in `conflicts`.
pub fn import_days_csv(csv: String) -> Result<DaysImportSummary, String> {
    with_store(|s| s.import_days_csv(&csv, true)).map(days_import_summary)
}

/// What importing this times CSV would do. Writes nothing. If `conflicts` is
/// not empty, importing is refused.
pub fn preview_times_csv(csv: String) -> Result<ImportSummary, String> {
    with_store(|s| s.import_times_csv(&csv, false)).map(import_summary)
}

/// Replaces the times of every day that appears in the CSV with the times of
/// the file; other days are untouched. If any row has a problem nothing is
/// imported and the problems are returned in `conflicts`.
pub fn import_times_csv(csv: String) -> Result<ImportSummary, String> {
    with_store(|s| s.import_times_csv(&csv, true)).map(import_summary)
}

/// The Monday-to-Sunday week containing `date`.
pub fn get_week(date: String, now_unix: i64, utc_offset_secs: i32) -> Result<WeekView, String> {
    let date = parse_date(&date)?;
    let now = local_time(now_unix, utc_offset_secs)?;
    with_store(|s| s.get_week(date, now)).map(|r| week_view(&r))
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
        assert_eq!(v.slices[0].start_unix, at("2026-10-08T08:00:00+02:00").timestamp());
        assert_eq!(v.slices[0].start_utc_offset_secs, 7200);
        assert_eq!(v.slices[0].end_unix, Some(at("2026-10-08T17:00:00+02:00").timestamp()));
        assert!(v.slices[0].out_id.is_some());
        assert!(v.slices[1].out_id.is_none() && v.slices[1].end_unix.is_none());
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
    fn week_view_formats_days_and_sum() {
        let store = Store::open_in_memory().unwrap();
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap();
        store.punch(PunchKind::In, at("2026-10-05T08:00:00+02:00")).unwrap();
        store.punch(PunchKind::Out, at("2026-10-05T16:30:00+02:00")).unwrap();
        store.set_pause("2026-10-05".parse().unwrap(), 30).unwrap();

        let r = store
            .get_week("2026-10-09".parse().unwrap(), at("2026-10-12T12:00:00+02:00"))
            .unwrap();
        let v = week_view(&r);

        assert_eq!((v.iso_year, v.iso_week), (2026, 41));
        assert_eq!((v.first_date.as_str(), v.last_date.as_str()), ("2026-10-05", "2026-10-11"));
        assert_eq!(v.days.len(), 7);
        assert_eq!(v.days[0].label, "Mon 5");
        assert_eq!(v.days[0].date, "2026-10-05");
        assert_eq!(v.days[0].pause_text, "00h 30m");
        assert_eq!(v.days[0].worked_text, "08h 00m");
        assert_eq!(v.days[0].decimal_hours_text, "8.00");
        assert_eq!(v.days[0].diff_text, "00h 36m");
        assert_eq!(v.days[6].label, "Sun 11");
        assert_eq!(v.days[6].target_text, "00h 00m");
        assert_eq!(v.total.label, "Sum");
        assert_eq!(v.total.target_text, "37h 00m");
        assert_eq!(v.total.worked_text, "08h 00m");
        assert_eq!(v.total.diff_text, "-29h 00m");
        assert_eq!(v.total.decimal_hours_text, "8.00");
    }

    #[test]
    fn import_summary_carries_the_conflicts() {
        let store = Store::open_in_memory().unwrap();
        let report = store
            .import_times_csv("start,stop\nnonsense,\n2026-10-08T08:00:00+02:00,2026-10-08T09:00:00+02:00\n", false)
            .unwrap();
        let v = import_summary(report);
        // The counts describe the rows that could be read; the conflict still blocks the import.
        assert_eq!((v.rows, v.days_replaced, v.added, v.unchanged, v.removed), (2, 1, 1, 0, 0));
        assert_eq!(v.conflicts.len(), 1);
        assert_eq!((v.conflicts[0].line, v.conflicts[0].text.as_str()), (2, "nonsense,"));
        assert!(v.conflicts[0].reason.contains("invalid start"));
    }

    #[test]
    fn days_import_summary_carries_the_counts() {
        let store = Store::open_in_memory().unwrap();
        let report = store
            .import_days_csv("date,pause,target\n2026-10-05,00:30,\nnope,00:10,\n", false)
            .unwrap();
        let v = days_import_summary(report);
        assert_eq!((v.rows, v.updated, v.unchanged, v.replaced), (2, 1, 0, 0));
        assert_eq!((v.conflicts[0].line, v.conflicts[0].text.as_str()), (3, "nope,00:10,"));
    }

    #[test]
    fn time_and_offset_must_come_together() {
        assert_eq!(optional_time(None, None).unwrap(), None);
        assert!(optional_time(Some(0), None).is_err());
        assert!(optional_time(None, Some(0)).is_err());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_date("08.10.2026").is_err());
        assert!(local_time(0, 100_000).is_err());
        assert_eq!(local_time(0, 3600).unwrap().to_rfc3339(), "1970-01-01T01:00:00+01:00");
    }
}
