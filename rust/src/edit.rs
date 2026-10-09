// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! Correcting, deleting and manually adding punched stretches.
//!
//! A stretch is an interval: a punch-in and, unless it is still running, its
//! punch-out. Every change is validated on the complete punch sequence inside
//! a transaction and rolled back if the result would not strictly alternate
//! in/out in time order, so overlaps and negative durations can never be stored.

use chrono::{DateTime, FixedOffset, SecondsFormat};
use rusqlite::params;

use crate::db::{Error, PunchKind, Result, Store};

type Time = DateTime<FixedOffset>;

impl Store {
    /// Inserts a stretch that was not punched. `end: None` adds a running one,
    /// which is only valid as the very last punch.
    pub fn add_interval(&self, start: Time, end: Option<Time>) -> Result<()> {
        self.transaction(|| {
            self.insert(PunchKind::In, start)?;
            if let Some(end) = end {
                self.insert(PunchKind::Out, end)?;
            }
            Ok(())
        })
    }

    /// Changes the times of an existing stretch given by its punch ids.
    /// Setting `end` on a running stretch stops it; setting `end: None` on a
    /// finished one reopens it (only valid if it is the last stretch).
    pub fn update_interval(
        &self,
        in_id: i64,
        out_id: Option<i64>,
        start: Time,
        end: Option<Time>,
    ) -> Result<()> {
        self.transaction(|| {
            self.set_time(in_id, start)?;
            match (out_id, end) {
                (Some(id), Some(end)) => self.set_time(id, end)?,
                (Some(id), None) => self.remove(id)?,
                (None, Some(end)) => self.insert(PunchKind::Out, end)?,
                (None, None) => {}
            }
            Ok(())
        })
    }

    pub fn delete_interval(&self, in_id: i64, out_id: Option<i64>) -> Result<()> {
        self.transaction(|| {
            self.remove(in_id)?;
            if let Some(id) = out_id {
                self.remove(id)?;
            }
            Ok(())
        })
    }

    pub(crate) fn insert(&self, kind: PunchKind, at: Time) -> Result<()> {
        self.conn.execute(
            "INSERT INTO punches (ts, ts_utc, kind) VALUES (?1, ?2, ?3)",
            params![at.to_rfc3339_opts(SecondsFormat::Secs, false), at.timestamp(), kind.as_str()],
        )?;
        Ok(())
    }

    fn set_time(&self, id: i64, at: Time) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE punches SET ts = ?1, ts_utc = ?2 WHERE id = ?3",
            params![at.to_rfc3339_opts(SecondsFormat::Secs, false), at.timestamp(), id],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        Ok(())
    }

    fn remove(&self, id: i64) -> Result<()> {
        if self.conn.execute("DELETE FROM punches WHERE id = ?1", [id])? == 0 {
            return Err(Error::NotFound(id));
        }
        Ok(())
    }

    /// Runs `change` and keeps it only if the punch sequence is still valid.
    /// Uses a savepoint, so it also works inside a larger transaction.
    pub(crate) fn transaction(&self, change: impl FnOnce() -> Result<()>) -> Result<()> {
        self.conn.execute_batch("SAVEPOINT edit")?;
        match change().and_then(|_| self.check_sequence()) {
            Ok(()) => {
                self.conn.execute_batch("RELEASE edit")?;
                Ok(())
            }
            Err(e) => {
                // Best effort: the original error is the one worth reporting.
                let _ = self.conn.execute_batch("ROLLBACK TO edit; RELEASE edit");
                Err(e)
            }
        }
    }

    /// Punches, ordered like everywhere else (time, then id), must read
    /// in, out, in, out, ...; the last one may be an `in` (running).
    pub(crate) fn check_sequence(&self) -> Result<()> {
        let punches = self.punches_before(i64::MAX)?;
        let alternates = punches.iter().enumerate().all(|(i, p)| {
            p.kind == if i % 2 == 0 { PunchKind::In } else { PunchKind::Out }
        });
        if alternates {
            Ok(())
        } else {
            Err(Error::InvalidSequence)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::{self, Interval};

    fn at(s: &str) -> Time {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    /// The stored stretches as `start..end` text, oldest first.
    fn stretches(store: &Store) -> Vec<String> {
        aggregate::intervals(&store.punches_before(i64::MAX).unwrap())
            .iter()
            .map(|i| {
                let end = i.end.map(|e| e.to_rfc3339()).unwrap_or_else(|| "running".into());
                format!("{}..{}", i.start.to_rfc3339(), end)
            })
            .collect()
    }

    fn interval(store: &Store, n: usize) -> Interval {
        aggregate::intervals(&store.punches_before(i64::MAX).unwrap())[n].clone()
    }

    fn store_with_two_stretches() -> Store {
        let store = Store::open_in_memory().unwrap();
        store.add_interval(at("2026-10-08T08:00:00+02:00"), Some(at("2026-10-08T12:00:00+02:00"))).unwrap();
        store.add_interval(at("2026-10-08T13:00:00+02:00"), Some(at("2026-10-08T17:00:00+02:00"))).unwrap();
        store
    }

    #[test]
    fn adds_a_forgotten_stretch_between_existing_ones() {
        let store = store_with_two_stretches();
        store.add_interval(at("2026-10-08T12:15:00+02:00"), Some(at("2026-10-08T12:45:00+02:00"))).unwrap();
        assert_eq!(stretches(&store).len(), 3);
        assert_eq!(interval(&store, 1).start, at("2026-10-08T12:15:00+02:00"));
    }

    #[test]
    fn adds_a_running_stretch_only_at_the_end() {
        let store = store_with_two_stretches();
        store.add_interval(at("2026-10-08T18:00:00+02:00"), None).unwrap();
        assert!(store.is_punched_in().unwrap());
        // Another one anywhere else would leave a punch-in open in the middle.
        assert!(matches!(
            store.add_interval(at("2026-10-08T09:00:00+02:00"), None),
            Err(Error::InvalidSequence)
        ));
    }

    #[test]
    fn corrects_the_times_of_a_stretch() {
        let store = store_with_two_stretches();
        let iv = interval(&store, 0);
        store
            .update_interval(iv.in_id, iv.out_id, at("2026-10-08T07:45:00+02:00"), Some(at("2026-10-08T12:30:00+02:00")))
            .unwrap();
        assert_eq!(interval(&store, 0).start, at("2026-10-08T07:45:00+02:00"));
        assert_eq!(interval(&store, 0).end, Some(at("2026-10-08T12:30:00+02:00")));
        assert_eq!(stretches(&store).len(), 2);
    }

    #[test]
    fn extends_a_stretch_over_midnight() {
        let store = store_with_two_stretches();
        let iv = interval(&store, 1);
        store
            .update_interval(iv.in_id, iv.out_id, iv.start, Some(at("2026-10-09T02:00:00+02:00")))
            .unwrap();
        assert_eq!(interval(&store, 1).end, Some(at("2026-10-09T02:00:00+02:00")));
    }

    #[test]
    fn rejects_overlap_and_changes_nothing() {
        let store = store_with_two_stretches();
        let before = stretches(&store);
        let iv = interval(&store, 0);
        // The first stretch would reach into the second (13:00-17:00).
        let res = store.update_interval(iv.in_id, iv.out_id, iv.start, Some(at("2026-10-08T14:00:00+02:00")));
        assert!(matches!(res, Err(Error::InvalidSequence)));
        assert_eq!(stretches(&store), before, "rolled back");
    }

    #[test]
    fn rejects_stop_before_start() {
        let store = store_with_two_stretches();
        let before = stretches(&store);
        let iv = interval(&store, 0);
        let res = store.update_interval(iv.in_id, iv.out_id, at("2026-10-08T12:30:00+02:00"), iv.end);
        assert!(matches!(res, Err(Error::InvalidSequence)));
        assert_eq!(stretches(&store), before);
    }

    #[test]
    fn rejects_adding_an_overlapping_stretch() {
        let store = store_with_two_stretches();
        let before = stretches(&store);
        let res = store.add_interval(at("2026-10-08T11:00:00+02:00"), Some(at("2026-10-08T14:00:00+02:00")));
        assert!(matches!(res, Err(Error::InvalidSequence)));
        assert_eq!(stretches(&store), before);
    }

    #[test]
    fn stops_a_running_stretch_and_reopens_a_finished_one() {
        let store = Store::open_in_memory().unwrap();
        store.add_interval(at("2026-10-08T08:00:00+02:00"), None).unwrap();
        let iv = interval(&store, 0);
        store.update_interval(iv.in_id, None, iv.start, Some(at("2026-10-08T16:00:00+02:00"))).unwrap();
        assert!(!store.is_punched_in().unwrap());

        let iv = interval(&store, 0);
        store.update_interval(iv.in_id, iv.out_id, iv.start, None).unwrap();
        assert!(store.is_punched_in().unwrap());
    }

    #[test]
    fn cannot_reopen_a_stretch_that_is_followed_by_another() {
        let store = store_with_two_stretches();
        let iv = interval(&store, 0);
        let res = store.update_interval(iv.in_id, iv.out_id, iv.start, None);
        assert!(matches!(res, Err(Error::InvalidSequence)));
        assert_eq!(stretches(&store).len(), 2);
    }

    #[test]
    fn deletes_finished_and_running_stretches() {
        let store = store_with_two_stretches();
        store.add_interval(at("2026-10-08T18:00:00+02:00"), None).unwrap();

        let running = interval(&store, 2);
        store.delete_interval(running.in_id, running.out_id).unwrap();
        assert!(!store.is_punched_in().unwrap());

        let first = interval(&store, 0);
        store.delete_interval(first.in_id, first.out_id).unwrap();
        assert_eq!(stretches(&store), ["2026-10-08T13:00:00+02:00..2026-10-08T17:00:00+02:00"]);
    }

    #[test]
    fn unknown_ids_are_reported_and_roll_back() {
        let store = store_with_two_stretches();
        let before = stretches(&store);
        let iv = interval(&store, 0);
        let res = store.update_interval(iv.in_id, Some(9999), at("2026-10-08T07:00:00+02:00"), Some(at("2026-10-08T11:00:00+02:00")));
        assert!(matches!(res, Err(Error::NotFound(9999))));
        assert_eq!(stretches(&store), before, "the start change was rolled back too");
        assert!(matches!(store.delete_interval(9999, None), Err(Error::NotFound(9999))));
    }

    #[test]
    fn edited_times_keep_their_own_offset_in_the_text() {
        let store = Store::open_in_memory().unwrap();
        store.add_interval(at("2026-10-08T08:00:00+02:00"), Some(at("2026-10-08T09:00:00+02:00"))).unwrap();
        let iv = interval(&store, 0);
        store.update_interval(iv.in_id, iv.out_id, at("2026-10-08T02:00:00-04:00"), iv.end).unwrap();
        assert_eq!(stretches(&store)[0], "2026-10-08T02:00:00-04:00..2026-10-08T09:00:00+02:00");
    }

    #[test]
    fn edits_flow_into_the_day_report() {
        let store = store_with_two_stretches();
        let day = "2026-10-08".parse().unwrap();
        let now = at("2026-10-09T12:00:00+02:00");
        assert_eq!(store.get_day(day, now).unwrap().summary.worked_min, 8 * 60);
        let iv = interval(&store, 0);
        store.update_interval(iv.in_id, iv.out_id, iv.start, Some(at("2026-10-08T12:30:00+02:00"))).unwrap();
        assert_eq!(store.get_day(day, now).unwrap().summary.worked_min, 8 * 60 + 30);
    }
}
