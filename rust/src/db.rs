// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! SQLite storage for punches, per-day settings and target schedules.
//!
//! Punches are stored as RFC 3339 text *with* the UTC offset that was valid
//! when they were made (e.g. `2026-10-08T23:00:12+02:00`), so they stay human
//! readable in local time, plus the UTC instant as an integer for ordering.

use rusqlite::Connection;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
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
";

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
        Ok(Store { conn })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(tables(&store), ["days", "punches", "target_schedules"]);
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
}
