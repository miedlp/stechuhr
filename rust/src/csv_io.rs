// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! CSV export of the recorded data.
//!
//! Two files are written: `times` (one row per punched stretch with full
//! timestamps, exactly what an import reads) and `days` (one row per day with
//! pause, target and the statistics, for spreadsheets).
//!
//! Import reads only `times`. It merges: stretches that are already present
//! are skipped, stretches that would overlap existing ones are reported, and
//! nothing existing is ever changed or deleted.

use std::collections::HashSet;

use chrono::{DateTime, FixedOffset, NaiveDate};
use rusqlite::OptionalExtension;

use crate::aggregate;
use crate::db::{Error, Result, Store};

pub const TIMES_HEADER: [&str; 2] = ["start", "stop"];
const DAYS_HEADER: [&str; 7] = [
    "date",
    "weekday",
    "pause",
    "target",
    "recorded",
    "recorded_decimal",
    "difference_to_target",
];

/// `HH:MM`; hours may exceed two digits.
fn hhmm(minutes: i64) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// `+HH:MM` or `-HH:MM`.
fn signed_hhmm(minutes: i64) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    format!("{sign}{}", hhmm(minutes.abs()))
}

fn into_string(w: csv::Writer<Vec<u8>>) -> String {
    // Everything written is valid UTF-8 text.
    String::from_utf8(w.into_inner().expect("writing to a Vec cannot fail"))
        .expect("csv output is utf-8")
}

impl Store {
    /// One row per punched stretch, oldest first. A stretch that is still
    /// running has an empty `stop`.
    pub fn export_times_csv(&self) -> Result<String> {
        let mut w = csv::Writer::from_writer(vec![]);
        w.write_record(TIMES_HEADER).expect("writing to a Vec cannot fail");
        for iv in aggregate::intervals(&self.punches_before(i64::MAX)?) {
            let stop = iv.end.map(|e| e.to_rfc3339()).unwrap_or_default();
            w.write_record([iv.start.to_rfc3339(), stop])
                .expect("writing to a Vec cannot fail");
        }
        Ok(into_string(w))
    }

    /// One row per day from the first recorded day through today (or the last
    /// day with data, if later). Header only if nothing was recorded yet.
    pub fn export_days_csv(&self, now: DateTime<FixedOffset>) -> Result<String> {
        let mut w = csv::Writer::from_writer(vec![]);
        w.write_record(DAYS_HEADER).expect("writing to a Vec cannot fail");

        if let Some((first, last)) = self.data_range(now)? {
            for d in self.days_between(first, last, now)? {
                let s = &d.summary;
                w.write_record([
                    d.date.to_string(),
                    d.date.format("%a").to_string(),
                    hhmm(d.pause_min),
                    hhmm(d.target_min),
                    hhmm(s.worked_min),
                    format!("{:.2}", s.decimal_hours),
                    signed_hhmm(s.diff_min),
                ])
                .expect("writing to a Vec cannot fail");
            }
        }
        Ok(into_string(w))
    }

    /// First and last day that have any data; `None` if there is none.
    fn data_range(&self, now: DateTime<FixedOffset>) -> Result<Option<(NaiveDate, NaiveDate)>> {
        let intervals = aggregate::intervals(&self.punches_before(i64::MAX)?);
        let mut first = intervals.first().map(|i| i.start.date_naive());
        let mut last = intervals
            .iter()
            .map(|i| i.end.unwrap_or(now).date_naive())
            .max();

        let (min_day, max_day): (Option<String>, Option<String>) = self
            .conn
            .query_row("SELECT MIN(date), MAX(date) FROM days", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or((None, None));
        for (day, is_first) in [(min_day, true), (max_day, false)] {
            let Some(day) = day.and_then(|d| d.parse::<NaiveDate>().ok()) else { continue };
            if is_first {
                first = first.map(|f| f.min(day)).or(Some(day));
            } else {
                last = last.map(|l| l.max(day)).or(Some(day));
            }
        }

        Ok(first.map(|f| (f, last.unwrap_or(f).max(now.date_naive()).max(f))))
    }
}

/// Which kind of file a CSV is, judged by its header row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvKind {
    /// `start,stop`: punched stretches.
    Times,
    /// `date,pause,target`: pauses and targets of single days.
    Days,
}

const DAYS_IMPORT_HEADER: [&str; 3] = ["date", "pause", "target"];

fn open(text: &str) -> csv::Reader<&[u8]> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text); // spreadsheet BOM
    // Spreadsheets in some locales save with ';'.
    let first_line = text.lines().next().unwrap_or("");
    let delimiter = if first_line.contains(';') && !first_line.contains(',') { b';' } else { b',' };
    csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .from_reader(text.as_bytes())
}

fn read_header(reader: &mut csv::Reader<&[u8]>) -> Result<Vec<String>> {
    Ok(reader
        .headers()
        .map_err(|e| Error::InvalidCsv(e.to_string()))?
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect())
}

fn kind_of(header: &[String]) -> Result<CsvKind> {
    let is = |expected: &[&str]| header.iter().map(String::as_str).eq(expected.iter().copied());
    if is(&TIMES_HEADER) {
        Ok(CsvKind::Times)
    } else if is(&DAYS_IMPORT_HEADER) || is(&["date", "pauses", "target"]) {
        Ok(CsvKind::Days)
    } else if header.get(..2).is_some_and(|h| h[0] == "date" && h[1] == "weekday") {
        Err(Error::InvalidCsv(
            "this is the exported days file, which is meant for spreadsheets and cannot be \
             imported. To set pauses and targets use the columns date,pause,target"
                .to_string(),
        ))
    } else {
        Err(Error::InvalidCsv(format!(
            "the first row must be 'start,stop' (times) or 'date,pause,target' \
             (pauses and targets), but it is '{}'",
            header.join(",")
        )))
    }
}

/// Tells times files and pauses/targets files apart.
pub fn detect_kind(text: &str) -> Result<CsvKind> {
    let mut reader = open(text);
    kind_of(&read_header(&mut reader)?)
}

/// `HH:MM` (or `H:MM`, or `HH:MM:00`) as minutes, at most 24:00.
fn parse_hhmm(s: &str) -> std::result::Result<i64, String> {
    let bad = || format!("'{}' is not a duration like 07:24 (at most 24:00)", s.trim());
    let parts: Vec<&str> = s.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return Err(bad());
    }
    let (hours, minutes): (i64, i64) = (parts[0].parse().map_err(|_| bad())?, parts[1].parse().map_err(|_| bad())?);
    let seconds: i64 = parts.get(2).map_or(Ok(0), |p| p.parse()).map_err(|_| bad())?;
    if minutes >= 60 || seconds != 0 || hours * 60 + minutes > 24 * 60 {
        return Err(bad());
    }
    Ok(hours * 60 + minutes)
}

/// An empty cell means "leave as it is".
fn parse_optional_hhmm(s: &str) -> std::result::Result<Option<i64>, String> {
    if s.trim().is_empty() { Ok(None) } else { parse_hhmm(s).map(Some) }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DaysImportReport {
    /// Data rows in the file.
    pub rows: usize,
    /// Days whose pause and/or target is (or, in a dry run, would be) changed.
    pub updated: usize,
    /// Days that already have the given values.
    pub unchanged: usize,
    /// Of `updated`: days that replace a pause or a manually set target.
    pub replaced: usize,
    pub conflicts: Vec<ImportConflict>,
}

/// A row of an imported file that was not taken over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportConflict {
    /// Line in the file (the header is line 1).
    pub line: usize,
    pub text: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Data rows in the file.
    pub rows: usize,
    /// Stretches that were (or, in a dry run, would be) added.
    pub added: usize,
    /// Rows that match a stretch that is already present.
    pub duplicates: usize,
    pub conflicts: Vec<ImportConflict>,
}

fn parse_time(s: &str) -> std::result::Result<DateTime<FixedOffset>, String> {
    let s = s.trim();
    DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%:z"))
        .map_err(|_| format!("'{s}' is not a timestamp like 2026-10-08T08:00:00+02:00"))
}

impl Store {
    /// Merges the stretches of a `times` CSV into the database. With
    /// `commit == false` nothing is written (dry run for a preview); the
    /// report is the same as for the real import.
    pub fn import_times_csv(&self, text: &str, commit: bool) -> Result<ImportReport> {
        let mut reader = open(text);
        let header = read_header(&mut reader)?;
        if kind_of(&header)? != CsvKind::Times {
            return Err(Error::InvalidCsv(
                "this file holds pauses and targets, not times".to_string(),
            ));
        }

        let mut known: HashSet<(i64, Option<i64>)> =
            aggregate::intervals(&self.punches_before(i64::MAX)?)
                .iter()
                .map(|i| (i.start.timestamp(), i.end.map(|e| e.timestamp())))
                .collect();

        self.conn.execute_batch("BEGIN")?;
        let result = self.import_rows(&mut reader, &mut known);
        let finish = if commit && result.is_ok() { "COMMIT" } else { "ROLLBACK" };
        self.conn.execute_batch(finish)?;
        result
    }

    fn import_rows(
        &self,
        reader: &mut csv::Reader<&[u8]>,
        known: &mut HashSet<(i64, Option<i64>)>,
    ) -> Result<ImportReport> {
        let mut report = ImportReport::default();
        for record in reader.records() {
            report.rows += 1;
            let record = record.map_err(|e| Error::InvalidCsv(e.to_string()))?;
            let line = record.position().map_or(0, |p| p.line() as usize);
            let text = record.iter().collect::<Vec<_>>().join(",");
            let mut conflict = |reason: String| {
                report.conflicts.push(ImportConflict { line, text: text.clone(), reason });
            };

            let start = match parse_time(record.get(0).unwrap_or("")) {
                Ok(t) => t,
                Err(e) => {
                    conflict(format!("invalid start: {e}"));
                    continue;
                }
            };
            let stop_text = record.get(1).unwrap_or("").trim();
            let stop = if stop_text.is_empty() {
                None
            } else {
                match parse_time(stop_text) {
                    Ok(t) => Some(t),
                    Err(e) => {
                        conflict(format!("invalid stop: {e}"));
                        continue;
                    }
                }
            };
            if stop.is_some_and(|s| s < start) {
                conflict("stop is before start".to_string());
                continue;
            }

            let key = (start.timestamp(), stop.map(|s| s.timestamp()));
            if known.contains(&key) {
                report.duplicates += 1;
                continue;
            }
            match self.add_interval(start, stop) {
                Ok(()) => {
                    known.insert(key);
                    report.added += 1;
                }
                Err(Error::InvalidSequence) => conflict(
                    "overlaps another stretch, or a stretch is still running".to_string(),
                ),
                Err(e) => return Err(e),
            }
        }
        Ok(report)
    }
}

impl Store {
    /// Sets pauses and targets of single days from a `date,pause,target` CSV.
    /// Empty cells leave the value alone. A target equal to the day's schedule
    /// removes a manual target instead of creating a redundant one. With
    /// `commit == false` nothing is written (dry run for a preview).
    pub fn import_days_csv(&self, text: &str, commit: bool) -> Result<DaysImportReport> {
        let mut reader = open(text);
        let header = read_header(&mut reader)?;
        if kind_of(&header)? != CsvKind::Days {
            return Err(Error::InvalidCsv(
                "this file holds times, not pauses and targets".to_string(),
            ));
        }

        self.conn.execute_batch("BEGIN")?;
        let result = self.import_day_rows(&mut reader);
        let finish = if commit && result.is_ok() { "COMMIT" } else { "ROLLBACK" };
        self.conn.execute_batch(finish)?;
        result
    }

    fn import_day_rows(&self, reader: &mut csv::Reader<&[u8]>) -> Result<DaysImportReport> {
        let mut report = DaysImportReport::default();
        let mut seen: std::collections::HashMap<NaiveDate, usize> = Default::default();
        for record in reader.records() {
            report.rows += 1;
            let record = record.map_err(|e| Error::InvalidCsv(e.to_string()))?;
            let line = record.position().map_or(0, |p| p.line() as usize);
            let text = record.iter().collect::<Vec<_>>().join(",");
            let mut conflict = |reason: String| {
                report.conflicts.push(ImportConflict { line, text: text.clone(), reason });
            };

            let date_text = record.get(0).unwrap_or("").trim();
            let Ok(date) = date_text.parse::<NaiveDate>() else {
                conflict(format!("'{date_text}' is not a date like 2026-10-08"));
                continue;
            };
            let (pause, target) = match (
                parse_optional_hhmm(record.get(1).unwrap_or("")),
                parse_optional_hhmm(record.get(2).unwrap_or("")),
            ) {
                (Ok(p), Ok(t)) => (p, t),
                (Err(e), _) => {
                    conflict(format!("invalid pause: {e}"));
                    continue;
                }
                (_, Err(e)) => {
                    conflict(format!("invalid target: {e}"));
                    continue;
                }
            };
            if pause.is_none() && target.is_none() {
                conflict("neither a pause nor a target is given".to_string());
                continue;
            }
            if let Some(first) = seen.insert(date, line) {
                conflict(format!("{date} already appears in line {first}"));
                continue;
            }

            let (current_pause, current_override) = self.day_settings(date)?;
            let scheduled = self.scheduled_target(date)?;
            let current_target = current_override.unwrap_or(scheduled);
            let (mut changed, mut replaced) = (false, false);
            if let Some(p) = pause.filter(|&p| p != current_pause) {
                replaced |= current_pause != 0;
                self.set_pause(date, p)?;
                changed = true;
            }
            if let Some(t) = target.filter(|&t| t != current_target) {
                replaced |= current_override.is_some();
                self.set_target(date, if t == scheduled { None } else { Some(t) })?;
                changed = true;
            }
            match (changed, replaced) {
                (false, _) => report.unchanged += 1,
                (true, r) => {
                    report.updated += 1;
                    report.replaced += r as usize;
                }
            }
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::PunchKind;

    fn at(s: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    fn lines(csv: &str) -> Vec<&str> {
        csv.lines().collect()
    }

    #[test]
    fn formats_durations() {
        assert_eq!(hhmm(0), "00:00");
        assert_eq!(hhmm(444), "07:24");
        assert_eq!(hhmm(6000), "100:00");
        assert_eq!(signed_hhmm(66), "+01:06");
        assert_eq!(signed_hhmm(0), "+00:00");
        assert_eq!(signed_hhmm(-324), "-05:24");
    }

    #[test]
    fn empty_database_exports_headers_only() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(lines(&store.export_times_csv().unwrap()), ["start,stop"]);
        assert_eq!(
            lines(&store.export_days_csv(at("2026-10-09T12:00:00+02:00")).unwrap()),
            ["date,weekday,pause,target,recorded,recorded_decimal,difference_to_target"]
        );
    }

    #[test]
    fn times_has_one_row_per_stretch_with_offsets() {
        let store = Store::open_in_memory().unwrap();
        store.add_interval(at("2026-10-08T08:00:00+02:00"), Some(at("2026-10-08T12:00:00+02:00"))).unwrap();
        store.add_interval(at("2026-10-08T23:00:00+02:00"), Some(at("2026-10-09T02:00:00+02:00"))).unwrap();
        store.punch(PunchKind::In, at("2026-10-09T08:00:00+02:00")).unwrap();
        assert_eq!(
            lines(&store.export_times_csv().unwrap()),
            [
                "start,stop",
                "2026-10-08T08:00:00+02:00,2026-10-08T12:00:00+02:00",
                "2026-10-08T23:00:00+02:00,2026-10-09T02:00:00+02:00",
                "2026-10-09T08:00:00+02:00,", // still running
            ]
        );
    }

    #[test]
    fn days_has_statistics_and_covers_every_day_through_today() {
        let store = Store::open_in_memory().unwrap();
        store.add_interval(at("2026-10-08T08:00:00+02:00"), Some(at("2026-10-08T12:00:00+02:00"))).unwrap();
        store.add_interval(at("2026-10-08T13:00:00+02:00"), Some(at("2026-10-08T17:30:00+02:00"))).unwrap();
        store.add_interval(at("2026-10-08T23:00:00+02:00"), Some(at("2026-10-09T02:00:00+02:00"))).unwrap();
        store.set_pause("2026-10-08".parse().unwrap(), 30).unwrap();
        store.set_target("2026-10-09".parse().unwrap(), Some(240)).unwrap();

        let csv = store.export_days_csv(at("2026-10-11T12:00:00+02:00")).unwrap();
        assert_eq!(
            lines(&csv),
            [
                "date,weekday,pause,target,recorded,recorded_decimal,difference_to_target",
                // 4h + 4h30 + 1h - 30min pause = 9h; target 7h24
                "2026-10-08,Thu,00:30,07:24,09:00,9.00,+01:36",
                // 2h after midnight; the manually set target 4h is what counts
                "2026-10-09,Fri,00:00,04:00,02:00,2.00,-02:00",
                "2026-10-10,Sat,00:00,00:00,00:00,0.00,+00:00",
                "2026-10-11,Sun,00:00,00:00,00:00,0.00,+00:00",
            ]
        );
    }

    #[test]
    fn days_range_includes_manual_entries_outside_the_punches() {
        let store = Store::open_in_memory().unwrap();
        store.add_interval(at("2026-10-08T08:00:00+02:00"), Some(at("2026-10-08T09:00:00+02:00"))).unwrap();
        store.set_pause("2026-10-06".parse().unwrap(), 15).unwrap();
        store.set_target("2026-10-14".parse().unwrap(), Some(60)).unwrap();

        let csv = store.export_days_csv(at("2026-10-09T12:00:00+02:00")).unwrap();
        let dates: Vec<_> = csv.lines().skip(1).map(|l| &l[..10]).collect();
        assert_eq!(dates.first(), Some(&"2026-10-06"));
        assert_eq!(dates.last(), Some(&"2026-10-14"));
        assert_eq!(dates.len(), 9);
    }

    #[test]
    fn a_running_stretch_counts_up_to_now_in_days() {
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-09T08:00:00+02:00")).unwrap();
        let csv = store.export_days_csv(at("2026-10-09T10:30:00+02:00")).unwrap();
        assert_eq!(lines(&csv)[1], "2026-10-09,Fri,00:00,07:24,02:30,2.50,-04:54");
    }

    // ---- import -------------------------------------------------------

    fn store_with(stretches: &[(&str, &str)]) -> Store {
        let store = Store::open_in_memory().unwrap();
        for (a, b) in stretches {
            store.add_interval(at(a), Some(at(b))).unwrap();
        }
        store
    }

    const A: (&str, &str) = ("2026-10-08T08:00:00+02:00", "2026-10-08T12:00:00+02:00");
    const B: (&str, &str) = ("2026-10-08T13:00:00+02:00", "2026-10-08T17:00:00+02:00");

    #[test]
    fn export_then_import_round_trips() {
        let source = store_with(&[A, B, ("2026-10-08T23:00:00+02:00", "2026-10-09T02:00:00+02:00")]);
        source.punch(PunchKind::In, at("2026-10-09T08:00:00+02:00")).unwrap();
        let csv = source.export_times_csv().unwrap();

        let target = Store::open_in_memory().unwrap();
        let report = target.import_times_csv(&csv, true).unwrap();
        assert_eq!((report.rows, report.added, report.duplicates), (4, 4, 0));
        assert!(report.conflicts.is_empty());
        assert_eq!(target.export_times_csv().unwrap(), csv);
        assert!(target.is_punched_in().unwrap());
    }

    #[test]
    fn importing_twice_skips_duplicates() {
        let store = store_with(&[A, B]);
        let csv = store.export_times_csv().unwrap();
        let report = store.import_times_csv(&csv, true).unwrap();
        assert_eq!((report.added, report.duplicates), (0, 2));
        assert_eq!(store.export_times_csv().unwrap(), csv);
    }

    #[test]
    fn same_instant_in_another_offset_is_a_duplicate() {
        let store = store_with(&[A]);
        let csv = "start,stop\n2026-10-08T06:00:00Z,2026-10-08T10:00:00Z\n";
        let report = store.import_times_csv(csv, true).unwrap();
        assert_eq!((report.added, report.duplicates), (0, 1));
    }

    #[test]
    fn overlapping_rows_are_reported_and_the_rest_is_imported() {
        let store = store_with(&[A]);
        let csv = "start,stop\n\
            2026-10-08T11:00:00+02:00,2026-10-08T13:00:00+02:00\n\
            2026-10-08T13:00:00+02:00,2026-10-08T17:00:00+02:00\n\
            2026-10-08T16:00:00+02:00,2026-10-08T18:00:00+02:00\n";
        let report = store.import_times_csv(csv, true).unwrap();
        assert_eq!((report.rows, report.added, report.duplicates), (3, 1, 0));
        assert_eq!(report.conflicts.len(), 2);
        assert_eq!(report.conflicts[0].line, 2);
        assert_eq!(report.conflicts[0].text, "2026-10-08T11:00:00+02:00,2026-10-08T13:00:00+02:00");
        assert!(report.conflicts[0].reason.contains("overlaps"));
        assert_eq!(report.conflicts[1].line, 4, "overlaps the row imported just before");
        // Existing data untouched, only the good row added.
        assert_eq!(store.export_times_csv().unwrap().lines().count(), 3);
    }

    #[test]
    fn touching_stretches_are_fine() {
        let store = store_with(&[A]);
        let csv = "start,stop\n2026-10-08T12:00:00+02:00,2026-10-08T13:00:00+02:00\n";
        assert_eq!(store.import_times_csv(csv, true).unwrap().added, 1);
    }

    #[test]
    fn rows_may_come_in_any_order() {
        let store = Store::open_in_memory().unwrap();
        let csv = format!("start,stop\n{},{}\n{},{}\n", B.0, B.1, A.0, A.1);
        assert_eq!(store.import_times_csv(&csv, true).unwrap().added, 2);
        assert_eq!(store.export_times_csv().unwrap().lines().nth(1).unwrap(), format!("{},{}", A.0, A.1));
    }

    #[test]
    fn bad_rows_are_reported_with_their_line() {
        let store = Store::open_in_memory().unwrap();
        let csv = "start,stop\n\
            08.10.2026 08:00,2026-10-08T12:00:00+02:00\n\
            2026-10-08T13:00:00+02:00,tomorrow\n\
            2026-10-08T17:00:00+02:00,2026-10-08T16:00:00+02:00\n\
            2026-10-08T08:00:00+02:00,2026-10-08T12:00:00+02:00\n";
        let report = store.import_times_csv(csv, true).unwrap();
        assert_eq!((report.rows, report.added), (4, 1));
        let lines: Vec<_> = report.conflicts.iter().map(|c| c.line).collect();
        assert_eq!(lines, [2, 3, 4]);
        assert!(report.conflicts[0].reason.contains("invalid start"));
        assert!(report.conflicts[1].reason.contains("invalid stop"));
        assert_eq!(report.conflicts[2].reason, "stop is before start");
    }

    #[test]
    fn running_stretch_only_at_the_end() {
        let store = store_with(&[A]);
        let ok = "start,stop\n2026-10-08T13:00:00+02:00,\n";
        assert_eq!(store.import_times_csv(ok, true).unwrap().added, 1);
        assert!(store.is_punched_in().unwrap());
        // Importing the same running row again is a duplicate, an earlier one conflicts.
        assert_eq!(store.import_times_csv(ok, true).unwrap().duplicates, 1);
        let bad = "start,stop\n2026-10-08T09:00:00+02:00,\n";
        assert_eq!(store.import_times_csv(bad, true).unwrap().conflicts.len(), 1);
    }

    #[test]
    fn dry_run_reports_the_same_but_writes_nothing() {
        let store = store_with(&[A]);
        let csv = format!("start,stop\n{},{}\n{},{}\n2026-10-08T11:00:00+02:00,2026-10-08T14:00:00+02:00\n", A.0, A.1, B.0, B.1);
        let before = store.export_times_csv().unwrap();

        let preview = store.import_times_csv(&csv, false).unwrap();
        assert_eq!(store.export_times_csv().unwrap(), before);
        assert_eq!((preview.added, preview.duplicates, preview.conflicts.len()), (1, 1, 1));

        let real = store.import_times_csv(&csv, true).unwrap();
        assert_eq!(real, preview);
        assert_ne!(store.export_times_csv().unwrap(), before);
    }

    #[test]
    fn tolerates_spreadsheet_quirks() {
        // BOM, semicolons, odd header case/spacing, quotes, a space instead of 'T'.
        let store = Store::open_in_memory().unwrap();
        let csv = "\u{feff}Start; Stop\n\"2026-10-08 08:00:00+02:00\";2026-10-08T12:00:00+02:00\n";
        let report = store.import_times_csv(csv, true).unwrap();
        assert_eq!((report.added, report.conflicts.len()), (1, 0));
    }

    #[test]
    fn wrong_header_rejects_the_whole_file() {
        let store = store_with(&[A]);
        let before = store.export_times_csv().unwrap();
        // That is the days file: it must not be mistaken for times.
        let csv = "date,weekday,pause,target\n2026-10-08,Thu,00:30,07:24\n";
        assert!(matches!(store.import_times_csv(csv, true), Err(Error::InvalidCsv(_))));
        assert!(matches!(store.import_times_csv("", true), Err(Error::InvalidCsv(_))));
        assert_eq!(store.export_times_csv().unwrap(), before);
    }

    #[test]
    fn header_only_file_imports_nothing() {
        let store = Store::open_in_memory().unwrap();
        let report = store.import_times_csv("start,stop\n", true).unwrap();
        assert_eq!(report, ImportReport::default());
    }

    // ---- pauses and targets import ---------------------------------------

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn settings(store: &Store, date: &str) -> (i64, i64, bool) {
        let d = store.get_day(day(date), at("2026-10-20T12:00:00+02:00")).unwrap();
        (d.pause_min, d.target_min, d.target_is_override)
    }

    #[test]
    fn detects_the_kind_of_file() {
        assert_eq!(detect_kind("start,stop\n").unwrap(), CsvKind::Times);
        assert_eq!(detect_kind("date,pause,target\n").unwrap(), CsvKind::Days);
        assert_eq!(detect_kind("\u{feff}Date; Pauses; Target\n").unwrap(), CsvKind::Days);
        let exported = detect_kind("date,weekday,pause,target,recorded,recorded_decimal,difference_to_target\n");
        assert!(exported.unwrap_err().to_string().contains("exported days file"));
        let other = detect_kind("a,b\n").unwrap_err().to_string();
        assert!(other.contains("start,stop") && other.contains("date,pause,target"), "{other}");
        assert!(detect_kind("").is_err());
    }

    #[test]
    fn parses_durations() {
        assert_eq!(parse_hhmm("07:24").unwrap(), 444);
        assert_eq!(parse_hhmm(" 7:24 ").unwrap(), 444);
        assert_eq!(parse_hhmm("00:30:00").unwrap(), 30);
        assert_eq!(parse_hhmm("24:00").unwrap(), 1440);
        for bad in ["", "7", "7.4", "07:60", "24:01", "-01:00", "07:24:30", "ab:cd", "07::24", "1:2:3:4"] {
            assert!(parse_hhmm(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_optional_hhmm("  ").unwrap(), None);
    }

    #[test]
    fn sets_pauses_and_targets_in_bulk() {
        let store = Store::open_in_memory().unwrap();
        let csv = "date,pause,target\n2026-10-05,00:30,08:00\n2026-10-06,00:45,\n2026-10-07,,06:00\n";
        let report = store.import_days_csv(csv, true).unwrap();
        assert_eq!((report.rows, report.updated, report.unchanged, report.replaced), (3, 3, 0, 0));
        assert!(report.conflicts.is_empty());
        assert_eq!(settings(&store, "2026-10-05"), (30, 480, true));
        assert_eq!(settings(&store, "2026-10-06"), (45, 444, false), "empty target keeps the schedule");
        assert_eq!(settings(&store, "2026-10-07"), (0, 360, true), "empty pause keeps the pause");
    }

    #[test]
    fn values_that_already_apply_change_nothing() {
        let store = Store::open_in_memory().unwrap();
        // Tuesday: schedule is 07:24 and there is no pause.
        let csv = "date,pause,target\n2026-10-06,00:00,07:24\n";
        let report = store.import_days_csv(csv, true).unwrap();
        assert_eq!((report.updated, report.unchanged), (0, 1));
        assert_eq!(settings(&store, "2026-10-06"), (0, 444, false), "no redundant override");
    }

    #[test]
    fn a_target_equal_to_the_schedule_clears_a_manual_one() {
        let store = Store::open_in_memory().unwrap();
        store.set_target(day("2026-10-06"), Some(100)).unwrap();
        let report = store.import_days_csv("date,pause,target\n2026-10-06,,07:24\n", true).unwrap();
        assert_eq!((report.updated, report.replaced), (1, 1));
        assert_eq!(settings(&store, "2026-10-06"), (0, 444, false));
    }

    #[test]
    fn counts_replaced_values() {
        let store = Store::open_in_memory().unwrap();
        store.set_pause(day("2026-10-05"), 30).unwrap();
        store.set_target(day("2026-10-06"), Some(100)).unwrap();
        store.set_pause(day("2026-10-07"), 15).unwrap();
        let csv = "date,pause,target\n\
            2026-10-05,00:45,\n\
            2026-10-06,,05:00\n\
            2026-10-07,00:15,\n\
            2026-10-08,00:20,\n";
        let r = store.import_days_csv(csv, true).unwrap();
        assert_eq!((r.rows, r.updated, r.unchanged, r.replaced), (4, 3, 1, 2));
        assert_eq!(settings(&store, "2026-10-05").0, 45);
        assert_eq!(settings(&store, "2026-10-06").1, 300);
        assert_eq!(settings(&store, "2026-10-08").0, 20);
    }

    #[test]
    fn bad_day_rows_are_reported_and_the_rest_is_imported() {
        let store = Store::open_in_memory().unwrap();
        let csv = "date,pause,target\n\
            08.10.2026,00:30,\n\
            2026-10-06,7.4,\n\
            2026-10-07,,25:00\n\
            2026-10-08,,\n\
            2026-10-09,00:20,\n\
            2026-10-09,00:40,\n";
        let r = store.import_days_csv(csv, true).unwrap();
        assert_eq!((r.rows, r.updated), (6, 1));
        let lines: Vec<_> = r.conflicts.iter().map(|c| c.line).collect();
        assert_eq!(lines, [2, 3, 4, 5, 7]);
        assert!(r.conflicts[0].reason.contains("not a date"));
        assert!(r.conflicts[1].reason.contains("invalid pause"));
        assert!(r.conflicts[2].reason.contains("invalid target"));
        assert!(r.conflicts[3].reason.contains("neither"));
        assert!(r.conflicts[4].reason.contains("already appears in line 6"));
        assert_eq!(settings(&store, "2026-10-09").0, 20, "the first of two rows wins");
    }

    #[test]
    fn days_dry_run_reports_the_same_but_writes_nothing() {
        let store = Store::open_in_memory().unwrap();
        store.set_pause(day("2026-10-05"), 30).unwrap();
        let csv = "date,pause,target\n2026-10-05,00:45,\n2026-10-06,,05:00\nbad,,\n";
        let preview = store.import_days_csv(csv, false).unwrap();
        assert_eq!(settings(&store, "2026-10-05"), (30, 444, false));
        assert_eq!(settings(&store, "2026-10-06"), (0, 444, false));
        let real = store.import_days_csv(csv, true).unwrap();
        assert_eq!(real, preview);
        assert_eq!(settings(&store, "2026-10-05").0, 45);
    }

    #[test]
    fn tolerates_spreadsheet_quirks_in_days_files() {
        let store = Store::open_in_memory().unwrap();
        let csv = "\u{feff}Date;Pauses;Target\n2026-10-05;0:30;07:00:00\n";
        let r = store.import_days_csv(csv, true).unwrap();
        assert_eq!((r.updated, r.conflicts.len()), (1, 0));
        assert_eq!(settings(&store, "2026-10-05"), (30, 420, true));
    }

    #[test]
    fn each_import_rejects_the_other_kind_of_file() {
        let store = Store::open_in_memory().unwrap();
        let err = store.import_days_csv("start,stop\n", true).unwrap_err().to_string();
        assert!(err.contains("holds times"), "{err}");
        let err = store.import_times_csv("date,pause,target\n", true).unwrap_err().to_string();
        assert!(err.contains("pauses and targets"), "{err}");
        let exported = "date,weekday,pause,target,recorded,recorded_decimal,difference_to_target\n";
        assert!(store.import_days_csv(exported, true).is_err());
    }
}
