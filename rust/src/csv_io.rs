// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! CSV export of the recorded data.
//!
//! Two files are written: `times` (one row per punched stretch with full
//! timestamps, exactly what an import reads) and `days` (one row per day with
//! pause, target and the statistics, for spreadsheets).
//!
//! Import reads `times` and a separate `date,pause,target` file. Both
//! overwrite what the file covers and leave everything else alone, and both
//! are all-or-nothing: if any row is malformed (or, for times, the result would
//! overlap), nothing is imported and every offending row is reported.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, FixedOffset, NaiveDate};
use rusqlite::OptionalExtension;

use crate::aggregate;
use crate::db::{Error, PunchKind, Result, Store};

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
    /// Problems with rows. If there are any, nothing is imported.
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
    /// Days that appear in the file and are replaced as a whole.
    pub days_replaced: usize,
    /// Stretches that are (or, in a dry run, would be) added.
    pub added: usize,
    /// Stretches in the file that the app already has.
    pub unchanged: usize,
    /// Existing stretches on replaced days that are not in the file.
    pub removed: usize,
    /// Problems with rows. If there are any, nothing is imported.
    pub conflicts: Vec<ImportConflict>,
}

fn parse_time(s: &str) -> std::result::Result<DateTime<FixedOffset>, String> {
    let s = s.trim();
    DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%:z"))
        .map_err(|_| format!("'{s}' is not a timestamp like 2026-10-08T08:00:00+02:00"))
}

type Time = DateTime<FixedOffset>;

/// A stretch as read from the file.
struct FileRow {
    line: usize,
    text: String,
    start: Time,
    stop: Option<Time>,
}

fn key(start: Time, stop: Option<Time>) -> (i64, Option<i64>) {
    (start.timestamp(), stop.map(|s| s.timestamp()))
}

/// Where a stretch in the final data comes from, for reporting overlaps.
#[derive(Clone)]
enum Origin {
    File { line: usize, text: String },
    Existing,
}

struct Span {
    start: Time,
    stop: Option<Time>,
    origin: Origin,
}

impl Span {
    fn end_utc(&self) -> i64 {
        self.stop.map_or(i64::MAX, |s| s.timestamp())
    }

    fn describe(&self) -> String {
        let stop = self.stop.map_or("running".to_string(), |s| s.to_rfc3339());
        format!("{} - {}", self.start.to_rfc3339(), stop)
    }
}

impl Store {
    /// Replaces the stretches of every day that appears in a `times` CSV with
    /// the stretches of the file (a stretch belongs to the day it starts on).
    /// Other days are untouched.
    ///
    /// All or nothing: if a row is malformed, or the result would overlap, the
    /// report lists the problems and nothing is written. With
    /// `commit == false` nothing is written either (dry run for a preview);
    /// the report is the same as for the real import.
    pub fn import_times_csv(&self, text: &str, commit: bool) -> Result<ImportReport> {
        let mut reader = open(text);
        let header = read_header(&mut reader)?;
        if kind_of(&header)? != CsvKind::Times {
            return Err(Error::InvalidCsv(
                "this file holds pauses and targets, not times".to_string(),
            ));
        }

        // 1. Read every row; collect all malformed ones.
        let mut report = ImportReport::default();
        let mut rows: Vec<FileRow> = Vec::new();
        let mut seen: HashMap<(i64, Option<i64>), usize> = HashMap::new();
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
            if let Some(first) = seen.insert(key(start, stop), line) {
                conflict(format!("the same stretch as in line {first}"));
                continue;
            }
            rows.push(FileRow { line, text, start, stop });
        }

        // 2. Which existing stretches stay, and which are replaced.
        let existing = aggregate::intervals(&self.punches_before(i64::MAX)?);
        let days: HashSet<NaiveDate> = rows.iter().map(|r| r.start.date_naive()).collect();
        report.days_replaced = days.len();
        let line_of: HashMap<(i64, Option<i64>), &FileRow> =
            rows.iter().map(|r| (key(r.start, r.stop), r)).collect();

        let mut spans: Vec<Span> = Vec::new();
        let mut kept: HashSet<(i64, Option<i64>)> = HashSet::new();
        for iv in &existing {
            let k = key(iv.start, iv.end);
            if !days.contains(&iv.start.date_naive()) {
                spans.push(Span { start: iv.start, stop: iv.end, origin: Origin::Existing });
            } else if let Some(row) = line_of.get(&k) {
                kept.insert(k);
                report.unchanged += 1;
                spans.push(Span {
                    start: iv.start,
                    stop: iv.end,
                    origin: Origin::File { line: row.line, text: row.text.clone() },
                });
            } else {
                report.removed += 1;
            }
        }
        for row in rows.iter().filter(|r| !kept.contains(&key(r.start, r.stop))) {
            report.added += 1;
            spans.push(Span {
                start: row.start,
                stop: row.stop,
                origin: Origin::File { line: row.line, text: row.text.clone() },
            });
        }

        // 3. The result must not overlap; blame the rows of the file. (This is
        // checked among the rows that could be read, so that all problems are
        // reported in one go.)
        spans.sort_by_key(|s| (s.start.timestamp(), s.end_utc()));
        let mut reach: Option<&Span> = None; // the span reaching furthest so far
        for span in &spans {
            if let Some(prev) = reach.filter(|p| span.start.timestamp() < p.end_utc()) {
                let (line, text, reason) = match (&span.origin, &prev.origin) {
                    (Origin::File { line, text }, Origin::File { line: other, .. }) => {
                        (*line, text.clone(), format!("overlaps the stretch in line {other}"))
                    }
                    (Origin::File { line, text }, Origin::Existing) => (
                        *line,
                        text.clone(),
                        format!(
                            "overlaps the existing stretch {}, which is on a day that is not in the file",
                            prev.describe()
                        ),
                    ),
                    (Origin::Existing, Origin::File { line, text }) => (
                        *line,
                        text.clone(),
                        format!(
                            "overlaps the existing stretch {}, which is on a day that is not in the file",
                            span.describe()
                        ),
                    ),
                    (Origin::Existing, Origin::Existing) => continue,
                };
                report.conflicts.push(ImportConflict { line, text, reason });
            }
            if reach.is_none_or(|p| span.end_utc() > p.end_utc()) {
                reach = Some(span);
            }
        }
        if !report.conflicts.is_empty() {
            report.conflicts.sort_by_key(|c| c.line);
            report.conflicts.dedup();
            return Ok(report);
        }

        // 4. Write: rebuild the punches in time order, so that the ids follow
        // the order of the stretches (touching stretches then sort correctly).
        if commit && (report.added > 0 || report.removed > 0) {
            self.conn.execute_batch("BEGIN")?;
            let written = (|| -> Result<()> {
                self.conn.execute_batch("DELETE FROM punches")?;
                for span in &spans {
                    self.insert(PunchKind::In, span.start)?;
                    if let Some(stop) = span.stop {
                        self.insert(PunchKind::Out, stop)?;
                    }
                }
                self.check_sequence()
            })();
            self.conn.execute_batch(if written.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
            written?;
        }
        Ok(report)
    }
}

impl Store {
    /// Sets pauses and targets of single days from a `date,pause,target` CSV,
    /// replacing what is there. Empty cells leave the value alone. A target
    /// equal to the day's schedule removes a manual target instead of creating
    /// a redundant one.
    ///
    /// All or nothing: if a row is malformed the report lists the problems and
    /// nothing is written. With `commit == false` nothing is written either
    /// (dry run for a preview); the report is the same as for the real import.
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
        // Any malformed row means nothing is imported.
        let clean = result.as_ref().is_ok_and(|r| r.conflicts.is_empty());
        let finish = if commit && clean { "COMMIT" } else { "ROLLBACK" };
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

    // ---- times import -----------------------------------------------------

    fn store_with(stretches: &[(&str, &str)]) -> Store {
        let store = Store::open_in_memory().unwrap();
        for (a, b) in stretches {
            store.add_interval(at(a), Some(at(b))).unwrap();
        }
        store
    }

    fn file(rows: &[(&str, &str)]) -> String {
        let mut csv = String::from("start,stop\n");
        for (a, b) in rows {
            csv.push_str(&format!("{a},{b}\n"));
        }
        csv
    }

    /// The stored stretches, as the exported rows without the header.
    fn rows_of(store: &Store) -> Vec<String> {
        store.export_times_csv().unwrap().lines().skip(1).map(String::from).collect()
    }

    const A: (&str, &str) = ("2026-10-08T08:00:00+02:00", "2026-10-08T12:00:00+02:00");
    const B: (&str, &str) = ("2026-10-08T13:00:00+02:00", "2026-10-08T17:00:00+02:00");
    const C: (&str, &str) = ("2026-10-08T18:00:00+02:00", "2026-10-08T19:00:00+02:00");
    const NEXT_DAY: (&str, &str) = ("2026-10-09T09:00:00+02:00", "2026-10-09T10:00:00+02:00");

    #[test]
    fn export_then_import_round_trips() {
        let source = store_with(&[A, B, ("2026-10-08T23:00:00+02:00", "2026-10-09T02:00:00+02:00")]);
        source.punch(PunchKind::In, at("2026-10-09T08:00:00+02:00")).unwrap();
        let csv = source.export_times_csv().unwrap();

        let target = Store::open_in_memory().unwrap();
        let report = target.import_times_csv(&csv, true).unwrap();
        assert_eq!((report.rows, report.days_replaced, report.added, report.unchanged, report.removed), (4, 2, 4, 0, 0));
        assert!(report.conflicts.is_empty());
        assert_eq!(target.export_times_csv().unwrap(), csv);
        assert!(target.is_punched_in().unwrap());
    }

    #[test]
    fn importing_the_same_file_again_changes_nothing() {
        let store = store_with(&[A, B]);
        let csv = store.export_times_csv().unwrap();
        let report = store.import_times_csv(&csv, true).unwrap();
        assert_eq!((report.added, report.unchanged, report.removed), (0, 2, 0));
        assert_eq!(store.export_times_csv().unwrap(), csv);
    }

    #[test]
    fn a_day_in_the_file_is_replaced_as_a_whole() {
        let store = store_with(&[A, B, C, NEXT_DAY]);
        // The file corrects the first stretch, keeps B and leaves C out.
        let csv = file(&[("2026-10-08T08:00:00+02:00", "2026-10-08T12:30:00+02:00"), B]);
        let report = store.import_times_csv(&csv, true).unwrap();
        assert_eq!((report.rows, report.days_replaced), (2, 1));
        assert_eq!((report.added, report.unchanged, report.removed), (1, 1, 2));
        assert_eq!(
            rows_of(&store),
            [
                "2026-10-08T08:00:00+02:00,2026-10-08T12:30:00+02:00",
                "2026-10-08T13:00:00+02:00,2026-10-08T17:00:00+02:00",
                "2026-10-09T09:00:00+02:00,2026-10-09T10:00:00+02:00", // other day untouched
            ]
        );
    }

    #[test]
    fn days_not_in_the_file_are_left_alone() {
        let store = store_with(&[A, B]);
        let report = store.import_times_csv(&file(&[NEXT_DAY]), true).unwrap();
        assert_eq!((report.added, report.removed, report.days_replaced), (1, 0, 1));
        assert_eq!(rows_of(&store).len(), 3);
    }

    #[test]
    fn a_stretch_belongs_to_the_day_it_starts_on() {
        // Night shift 23:00 -> 02:00 starts on the 8th.
        let night = ("2026-10-08T23:00:00+02:00", "2026-10-09T02:00:00+02:00");
        let store = store_with(&[night]);
        // A file for the 9th does not touch it...
        store.import_times_csv(&file(&[NEXT_DAY]), true).unwrap();
        assert_eq!(rows_of(&store).len(), 2);
        // ...but a file with a stretch on the 8th replaces it.
        let r = store.import_times_csv(&file(&[A]), true).unwrap();
        assert_eq!(r.removed, 1);
        assert_eq!(rows_of(&store), [format!("{},{}", A.0, A.1), format!("{},{}", NEXT_DAY.0, NEXT_DAY.1)]);
    }

    #[test]
    fn the_day_of_a_stretch_is_its_own_local_date() {
        // 23:30 in UTC-4 on the 8th is already the 9th in UTC+2.
        let store = store_with(&[("2026-10-08T23:30:00-04:00", "2026-10-09T00:30:00-04:00")]);
        let r = store.import_times_csv(&file(&[A]), true).unwrap();
        assert_eq!((r.added, r.removed), (1, 1), "same local date 2026-10-08");
    }

    #[test]
    fn same_instant_in_another_offset_counts_as_unchanged() {
        let store = store_with(&[A]);
        let csv = file(&[("2026-10-08T06:00:00Z", "2026-10-08T10:00:00Z")]);
        let r = store.import_times_csv(&csv, true).unwrap();
        assert_eq!((r.added, r.unchanged, r.removed), (0, 1, 0));
    }

    #[test]
    fn rows_may_come_in_any_order() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.import_times_csv(&file(&[B, A]), true).unwrap().added, 2);
        assert_eq!(rows_of(&store)[0], format!("{},{}", A.0, A.1));
    }

    #[test]
    fn a_malformed_row_aborts_everything_and_all_are_listed() {
        let store = store_with(&[A]);
        let before = store.export_times_csv().unwrap();
        let csv = "start,stop\n\
            08.10.2026 08:00,2026-10-08T12:00:00+02:00\n\
            2026-10-09T09:00:00+02:00,2026-10-09T10:00:00+02:00\n\
            2026-10-08T13:00:00+02:00,tomorrow\n\
            2026-10-08T17:00:00+02:00,2026-10-08T16:00:00+02:00\n\
            2026-10-09T09:00:00+02:00,2026-10-09T10:00:00+02:00\n";
        for commit in [false, true] {
            let r = store.import_times_csv(csv, commit).unwrap();
            let lines: Vec<_> = r.conflicts.iter().map(|c| c.line).collect();
            assert_eq!(lines, [2, 4, 5, 6]);
            assert!(r.conflicts[0].reason.contains("invalid start"));
            assert_eq!(r.conflicts[0].text, "08.10.2026 08:00,2026-10-08T12:00:00+02:00");
            assert!(r.conflicts[1].reason.contains("invalid stop"));
            assert_eq!(r.conflicts[2].reason, "stop is before start");
            assert_eq!(r.conflicts[3].reason, "the same stretch as in line 3");
            assert_eq!(store.export_times_csv().unwrap(), before, "valid rows are not imported either");
        }
    }

    #[test]
    fn malformed_and_overlapping_rows_are_reported_together() {
        let store = Store::open_in_memory().unwrap();
        let csv = "start,stop\n\
            2026-10-08T08:00:00+02:00,2026-10-08T12:00:00+02:00\n\
            garbage,\n\
            2026-10-08T11:00:00+02:00,2026-10-08T13:00:00+02:00\n";
        let r = store.import_times_csv(&csv, true).unwrap();
        let lines: Vec<_> = r.conflicts.iter().map(|c| c.line).collect();
        assert_eq!(lines, [3, 4], "sorted by line");
        assert!(r.conflicts[0].reason.contains("invalid start"));
        assert!(r.conflicts[1].reason.contains("overlaps"));
        assert!(rows_of(&store).is_empty());
    }

    #[test]
    fn overlap_inside_the_file_names_the_other_line() {
        let store = Store::open_in_memory().unwrap();
        let csv = file(&[A, ("2026-10-08T11:00:00+02:00", "2026-10-08T13:00:00+02:00")]);
        let r = store.import_times_csv(&csv, true).unwrap();
        assert_eq!(r.conflicts.len(), 1);
        assert_eq!(r.conflicts[0].line, 3);
        assert_eq!(r.conflicts[0].reason, "overlaps the stretch in line 2");
        assert!(rows_of(&store).is_empty());
    }

    #[test]
    fn overlap_with_a_day_outside_the_file_is_reported() {
        // The existing night shift starts on the 8th, the file only covers the 9th.
        let night = ("2026-10-08T23:00:00+02:00", "2026-10-09T02:00:00+02:00");
        let store = store_with(&[night]);
        let before = store.export_times_csv().unwrap();
        let csv = file(&[("2026-10-09T01:00:00+02:00", "2026-10-09T03:00:00+02:00")]);
        let r = store.import_times_csv(&csv, true).unwrap();
        assert_eq!(r.conflicts.len(), 1);
        assert_eq!(r.conflicts[0].line, 2);
        assert!(r.conflicts[0].reason.contains("not in the file"), "{}", r.conflicts[0].reason);
        assert!(r.conflicts[0].reason.contains("2026-10-08T23:00:00+02:00"));
        assert_eq!(store.export_times_csv().unwrap(), before);
    }

    #[test]
    fn overlaps_between_several_rows_are_all_reported() {
        let store = Store::open_in_memory().unwrap();
        let csv = file(&[("2026-10-08T08:00:00+02:00", "2026-10-08T18:00:00+02:00"), A, B]);
        let r = store.import_times_csv(&csv, true).unwrap();
        // Line 2 overlaps line 3, and line 4 overlaps line 2: both overlaps
        // are reported, each on one of the rows involved.
        let lines: Vec<_> = r.conflicts.iter().map(|c| c.line).collect();
        assert_eq!(lines, [2, 4]);
        assert_eq!(r.conflicts[0].reason, "overlaps the stretch in line 3");
        assert_eq!(r.conflicts[1].reason, "overlaps the stretch in line 2");
        assert!(rows_of(&store).is_empty());
    }

    #[test]
    fn touching_stretches_are_fine_even_next_to_existing_ones() {
        // Existing stretch starts exactly when the imported one ends: the ids of
        // the existing punches are lower, so this needs the rebuild in time order.
        let store = store_with(&[("2026-10-09T12:00:00+02:00", "2026-10-09T13:00:00+02:00")]);
        let csv = file(&[("2026-10-08T11:00:00+02:00", "2026-10-08T12:00:00+02:00")]);
        // Different days, so the file's stretch is simply added next to it.
        let r = store.import_times_csv(&csv, true).unwrap();
        assert!(r.conflicts.is_empty());
        let same_day = file(&[("2026-10-09T11:00:00+02:00", "2026-10-09T12:00:00+02:00"), ("2026-10-09T12:00:00+02:00", "2026-10-09T13:00:00+02:00")]);
        let r = store.import_times_csv(&same_day, true).unwrap();
        assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
        assert_eq!(rows_of(&store).len(), 3);
        assert!(!store.is_punched_in().unwrap());
        // The sequence is valid: day reports work and add up.
        let d = store.get_day("2026-10-09".parse().unwrap(), at("2026-10-10T12:00:00+02:00")).unwrap();
        assert_eq!(d.summary.worked_min, 120);
    }

    #[test]
    fn running_stretch_only_at_the_end() {
        let store = store_with(&[A]);
        let ok = "start,stop\n2026-10-09T13:00:00+02:00,\n";
        assert_eq!(store.import_times_csv(ok, true).unwrap().added, 1);
        assert!(store.is_punched_in().unwrap());
        // The same again is unchanged; one before the end is an overlap.
        assert_eq!(store.import_times_csv(ok, true).unwrap().unchanged, 1);
        let bad = "start,stop\n2026-10-08T14:00:00+02:00,\n";
        let r = store.import_times_csv(bad, true).unwrap();
        assert_eq!(r.conflicts.len(), 1);
        assert!(r.conflicts[0].reason.contains("overlaps"));
    }

    #[test]
    fn a_running_stretch_on_a_replaced_day_is_removed_and_counted() {
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-08T08:00:00+02:00")).unwrap();
        let r = store.import_times_csv(&file(&[B]), true).unwrap();
        assert_eq!((r.added, r.removed), (1, 1));
        assert!(!store.is_punched_in().unwrap());
    }

    #[test]
    fn dry_run_reports_the_same_but_writes_nothing() {
        let store = store_with(&[A, B, C]);
        let before = store.export_times_csv().unwrap();
        let csv = file(&[("2026-10-08T08:00:00+02:00", "2026-10-08T12:30:00+02:00"), NEXT_DAY]);
        let preview = store.import_times_csv(&csv, false).unwrap();
        assert_eq!(store.export_times_csv().unwrap(), before);
        assert_eq!((preview.added, preview.unchanged, preview.removed, preview.days_replaced), (2, 0, 3, 2));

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
    fn header_only_file_changes_nothing() {
        let store = store_with(&[A]);
        let before = store.export_times_csv().unwrap();
        let report = store.import_times_csv("start,stop\n", true).unwrap();
        assert_eq!(report, ImportReport::default());
        assert_eq!(store.export_times_csv().unwrap(), before);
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
    fn a_bad_day_row_aborts_everything_and_all_are_listed() {
        let store = Store::open_in_memory().unwrap();
        let csv = "date,pause,target\n\
            08.10.2026,00:30,\n\
            2026-10-06,7.4,\n\
            2026-10-07,,25:00\n\
            2026-10-08,,\n\
            2026-10-09,00:20,\n\
            2026-10-09,00:40,\n";
        for commit in [false, true] {
            let r = store.import_days_csv(csv, commit).unwrap();
            let lines: Vec<_> = r.conflicts.iter().map(|c| c.line).collect();
            assert_eq!(lines, [2, 3, 4, 5, 7]);
            assert!(r.conflicts[0].reason.contains("not a date"));
            assert!(r.conflicts[1].reason.contains("invalid pause"));
            assert!(r.conflicts[2].reason.contains("invalid target"));
            assert!(r.conflicts[3].reason.contains("neither"));
            assert!(r.conflicts[4].reason.contains("already appears in line 6"));
            assert_eq!(settings(&store, "2026-10-09"), (0, 444, false), "valid rows are not imported either");
        }
    }

    #[test]
    fn days_dry_run_reports_the_same_but_writes_nothing() {
        let store = Store::open_in_memory().unwrap();
        store.set_pause(day("2026-10-05"), 30).unwrap();
        let csv = "date,pause,target\n2026-10-05,00:45,\n2026-10-06,,05:00\n";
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
