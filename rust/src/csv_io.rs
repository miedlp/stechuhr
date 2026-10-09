// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! CSV export of the recorded data.
//!
//! Two files are written: `times` (one row per punched stretch with full
//! timestamps, exactly what an import reads) and `days` (one row per day with
//! pause, target and the statistics, for spreadsheets).

use chrono::{DateTime, FixedOffset, NaiveDate};
use rusqlite::OptionalExtension;

use crate::aggregate;
use crate::db::{Result, Store};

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
}
