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
const DAYS_HEADER: [&str; 8] = [
    "date",
    "weekday",
    "pause",
    "target",
    "target_set_manually",
    "recorded",
    "recorded_decimal",
    "difference",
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
                    if d.target_is_override { "yes" } else { "no" }.to_string(),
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
        let text = text.strip_prefix('\u{feff}').unwrap_or(text); // spreadsheet BOM
        // Spreadsheets in some locales save with ';'.
        let first_line = text.lines().next().unwrap_or("");
        let delimiter = if first_line.contains(';') && !first_line.contains(',') { b';' } else { b',' };

        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .flexible(true)
            .from_reader(text.as_bytes());
        let header: Vec<String> = reader
            .headers()
            .map_err(|e| Error::InvalidCsv(e.to_string()))?
            .iter()
            .map(|h| h.trim().to_lowercase())
            .collect();
        if header != TIMES_HEADER {
            return Err(Error::InvalidCsv(format!(
                "expected the header 'start,stop' but found '{}'",
                header.join(",")
            )));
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
            ["date,weekday,pause,target,target_set_manually,recorded,recorded_decimal,difference"]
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
                "date,weekday,pause,target,target_set_manually,recorded,recorded_decimal,difference",
                // 4h + 4h30 + 1h - 30min pause = 9h; target 7h24
                "2026-10-08,Thu,00:30,07:24,no,09:00,9.00,+01:36",
                // 2h after midnight; manual target 4h
                "2026-10-09,Fri,00:00,04:00,yes,02:00,2.00,-02:00",
                "2026-10-10,Sat,00:00,00:00,no,00:00,0.00,+00:00",
                "2026-10-11,Sun,00:00,00:00,no,00:00,0.00,+00:00",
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
        assert_eq!(lines(&csv)[1], "2026-10-09,Fri,00:00,07:24,no,02:30,2.50,-04:54");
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
}
