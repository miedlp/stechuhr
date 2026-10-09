// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! SQLite storage for punches, per-day settings and target schedules.
//!
//! Punches are stored as RFC 3339 text *with* the UTC offset that was valid
//! when they were made (e.g. `2026-10-08T23:00:12+02:00`), so they stay human
//! readable in local time, plus the UTC instant as an integer for ordering.

use chrono::{DateTime, FixedOffset, SecondsFormat};
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("already punched in")]
    AlreadyPunchedIn,
    #[error("not punched in")]
    NotPunchedIn,
    #[error("punch at {0} is earlier than the latest punch")]
    BeforeLatestPunch(String),
    #[error("invalid timestamp in database: {0}")]
    InvalidTimestamp(String),
    #[error("punch {0} does not exist")]
    NotFound(i64),
    #[error("the times would overlap other punches or end before they start")]
    InvalidSequence,
    #[error("cannot read the CSV file: {0}")]
    InvalidCsv(String),
    #[error("cannot use the sync file: {0}")]
    InvalidSync(String),
}

pub type Result<T> = std::result::Result<T, Error>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS punches (
    id      INTEGER PRIMARY KEY,
    ts      TEXT    NOT NULL,                       -- RFC 3339 with local offset
    ts_utc  INTEGER NOT NULL,                       -- unix seconds, for ordering
    kind    TEXT    NOT NULL CHECK (kind IN ('in', 'out'))
);
CREATE INDEX IF NOT EXISTS punches_ts_utc ON punches (ts_utc);

-- Per-day data. `target_min` is an override; NULL means 'use the schedule'.
CREATE TABLE IF NOT EXISTS days (
    date       TEXT    PRIMARY KEY,                 -- YYYY-MM-DD
    pause_min  INTEGER NOT NULL DEFAULT 0,
    target_min INTEGER
);

-- Default target per weekday (0 = Monday .. 6 = Sunday), valid from a date on.
-- The schedule with the latest `valid_from` <= a day applies to that day, so
-- changing it never rewrites the past.
CREATE TABLE IF NOT EXISTS target_schedules (
    valid_from TEXT    NOT NULL,                    -- YYYY-MM-DD
    weekday    INTEGER NOT NULL CHECK (weekday BETWEEN 0 AND 6),
    minutes    INTEGER NOT NULL CHECK (minutes >= 0),
    PRIMARY KEY (valid_from, weekday)
);

-- Small key/value store for sync state and settings of this device. Never synced.
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PunchKind {
    In,
    Out,
}

impl PunchKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            PunchKind::In => "in",
            PunchKind::Out => "out",
        }
    }

    fn from_db(s: &str) -> Self {
        // Guaranteed by the CHECK constraint on the column.
        if s == "in" {
            PunchKind::In
        } else {
            PunchKind::Out
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Punch {
    pub id: i64,
    /// Local time with the offset that was valid when punching.
    pub ts: DateTime<FixedOffset>,
    pub kind: PunchKind,
}

/// Minutes per weekday, Monday first.
pub const DEFAULT_TARGETS: [i64; 7] = [444, 444, 444, 444, 444, 0, 0];
const DEFAULT_SCHEDULE_FROM: &str = "0001-01-01";

pub struct Store {
    pub(crate) conn: Connection,
}

impl Store {
    /// Opens (and if necessary creates) the database at `path`.
    pub fn open(path: &str) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        Self::seed_default_schedule(&conn)?;
        Ok(Store { conn })
    }

    /// Built-in default (7h 24m, Mon-Fri) so a schedule always exists.
    pub(crate) fn seed_default_schedule(conn: &Connection) -> Result<()> {
        for (weekday, minutes) in DEFAULT_TARGETS.iter().enumerate() {
            conn.execute(
                "INSERT OR IGNORE INTO target_schedules (valid_from, weekday, minutes)
                 VALUES (?1, ?2, ?3)",
                params![DEFAULT_SCHEDULE_FROM, weekday as i64, minutes],
            )?;
        }
        Ok(())
    }

    /// Kind and instant of the most recent punch, if any.
    fn latest_punch(&self) -> Result<Option<Punch>> {
        let row = self
            .conn
            .query_row(
                "SELECT id, ts, kind FROM punches ORDER BY ts_utc DESC, id DESC LIMIT 1",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
            )
            .optional()?;
        row.map(|(id, ts, kind)| {
            let ts = DateTime::parse_from_rfc3339(&ts).map_err(|_| Error::InvalidTimestamp(ts))?;
            Ok(Punch { id, ts, kind: PunchKind::from_db(&kind) })
        })
        .transpose()
    }

    /// All punches strictly before `limit_utc` (unix seconds), oldest first.
    pub(crate) fn punches_before(&self, limit_utc: i64) -> Result<Vec<Punch>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, ts, kind FROM punches WHERE ts_utc < ?1 ORDER BY ts_utc, id",
        )?;
        let rows = stmt.query_map([limit_utc], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?;
        rows.map(|row| {
            let (id, ts, kind) = row?;
            let ts = DateTime::parse_from_rfc3339(&ts).map_err(|_| Error::InvalidTimestamp(ts))?;
            Ok(Punch { id, ts, kind: PunchKind::from_db(&kind) })
        })
        .collect()
    }

    pub fn is_punched_in(&self) -> Result<bool> {
        Ok(matches!(self.latest_punch()?, Some(Punch { kind: PunchKind::In, .. })))
    }

    /// Records a punch made at `now`. Punches must alternate in/out and may not
    /// precede the latest existing punch.
    pub fn punch(&self, kind: PunchKind, now: DateTime<FixedOffset>) -> Result<Punch> {
        let latest = self.latest_punch()?;
        match (latest.as_ref().map(|p| p.kind), kind) {
            (Some(PunchKind::In), PunchKind::In) => return Err(Error::AlreadyPunchedIn),
            (Some(PunchKind::Out) | None, PunchKind::Out) => return Err(Error::NotPunchedIn),
            _ => {}
        }
        if latest.is_some_and(|p| now < p.ts) {
            return Err(Error::BeforeLatestPunch(now.to_rfc3339()));
        }

        // Whole seconds are plenty and keep the stored text short.
        let ts = now.to_rfc3339_opts(SecondsFormat::Secs, false);
        self.conn.execute(
            "INSERT INTO punches (ts, ts_utc, kind) VALUES (?1, ?2, ?3)",
            params![ts, now.timestamp(), kind.as_str()],
        )?;
        Ok(Punch { id: self.conn.last_insert_rowid(), ts: DateTime::parse_from_rfc3339(&ts).unwrap(), kind })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    fn tables(store: &Store) -> Vec<String> {
        let mut stmt = store
            .conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    #[test]
    fn creates_schema() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(tables(&store), ["days", "meta", "punches", "target_schedules"]);
        let rows: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM target_schedules", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 7, "default schedule is seeded exactly once");
    }

    #[test]
    fn opening_twice_keeps_data() {
        let dir = std::env::temp_dir().join(format!("stechuhr-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        let path = path.to_str().unwrap();
        {
            let store = Store::open(path).unwrap();
            store
                .conn
                .execute("INSERT INTO days (date, pause_min) VALUES ('2026-10-08', 30)", [])
                .unwrap();
        }
        let store = Store::open(path).unwrap();
        let pause: i64 = store
            .conn
            .query_row("SELECT pause_min FROM days", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pause, 30);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_unknown_punch_kind() {
        let store = Store::open_in_memory().unwrap();
        let res = store.conn.execute(
            "INSERT INTO punches (ts, ts_utc, kind) VALUES ('x', 0, 'sideways')",
            [],
        );
        assert!(res.is_err());
    }

    #[test]
    fn punch_toggles_state() {
        let store = Store::open_in_memory().unwrap();
        assert!(!store.is_punched_in().unwrap());
        store.punch(PunchKind::In, at("2026-10-08T08:00:00+02:00")).unwrap();
        assert!(store.is_punched_in().unwrap());
        store.punch(PunchKind::Out, at("2026-10-08T17:00:00+02:00")).unwrap();
        assert!(!store.is_punched_in().unwrap());
    }

    #[test]
    fn punch_keeps_local_offset_in_text() {
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-08T23:00:12+02:00")).unwrap();
        let (ts, utc): (String, i64) = store
            .conn
            .query_row("SELECT ts, ts_utc FROM punches", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(ts, "2026-10-08T23:00:12+02:00");
        assert_eq!(utc, at("2026-10-08T21:00:12Z").timestamp());
    }

    #[test]
    fn rejects_consecutive_punches_of_same_kind() {
        let store = Store::open_in_memory().unwrap();
        assert!(matches!(
            store.punch(PunchKind::Out, at("2026-10-08T08:00:00+02:00")),
            Err(Error::NotPunchedIn)
        ));
        store.punch(PunchKind::In, at("2026-10-08T08:00:00+02:00")).unwrap();
        assert!(matches!(
            store.punch(PunchKind::In, at("2026-10-08T09:00:00+02:00")),
            Err(Error::AlreadyPunchedIn)
        ));
        store.punch(PunchKind::Out, at("2026-10-08T10:00:00+02:00")).unwrap();
        assert!(matches!(
            store.punch(PunchKind::Out, at("2026-10-08T11:00:00+02:00")),
            Err(Error::NotPunchedIn)
        ));
        assert_eq!(store.conn.query_row("SELECT COUNT(*) FROM punches", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    }

    #[test]
    fn rejects_punch_before_latest() {
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-08T08:00:00+02:00")).unwrap();
        assert!(matches!(
            store.punch(PunchKind::Out, at("2026-10-08T07:59:59+02:00")),
            Err(Error::BeforeLatestPunch(_))
        ));
    }

    #[test]
    fn offset_change_is_compared_as_instants() {
        // Flying west: local wall clock goes backwards but the instant moves on.
        let store = Store::open_in_memory().unwrap();
        store.punch(PunchKind::In, at("2026-10-08T20:00:00+02:00")).unwrap();
        store.punch(PunchKind::Out, at("2026-10-08T15:00:00-04:00")).unwrap();
        assert!(!store.is_punched_in().unwrap());
    }
}
