// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! Snapshot sync between devices through one shared file (Google Drive).
//!
//! The whole data set is written as one readable JSON snapshot. Whether to
//! push, pull or ask is decided from three content hashes, like fast-forward
//! in git:
//!
//! * `local`  - hash of the data on this device now,
//! * `remote` - hash of the data in the shared file,
//! * `last`   - hash both sides had when this device last synced.
//!
//! Only the data is hashed (not the export time), so equal data gives equal
//! hashes on every device. Because whole snapshots are exchanged, deleting and
//! editing stretches syncs correctly, and nothing is ever overwritten that
//! changed on both sides without the user choosing.

use chrono::{DateTime, FixedOffset, NaiveDate, SecondsFormat};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::aggregate;
use crate::db::{Error, PunchKind, Result, Store};

const FORMAT: &str = "stechuhr-sync";
const VERSION: u32 = 1;
const LAST_HASH_KEY: &str = "sync_last_hash";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Data {
    stretches: Vec<StretchRec>,
    days: Vec<DayRec>,
    schedules: Vec<ScheduleRec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StretchRec {
    start: String,
    /// `null` while the stretch is still running.
    stop: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DayRec {
    date: String,
    pause_min: i64,
    /// A manually set target; `null` means the weekday's default applies.
    target_min: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ScheduleRec {
    valid_from: String,
    /// Minutes per weekday, Monday first.
    minutes: [i64; 7],
}

#[derive(Debug, Serialize, Deserialize)]
struct Snapshot {
    format: String,
    version: u32,
    exported_at: String,
    #[serde(flatten)]
    data: Data,
}

fn hash_of(data: &Data) -> String {
    let canonical = serde_json::to_string(data).expect("plain data serialises");
    Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn parse(json: &str) -> Result<Snapshot> {
    let snapshot: Snapshot = serde_json::from_str(json)
        .map_err(|e| Error::InvalidSync(format!("not a Stechuhr sync file ({e})")))?;
    if snapshot.format != FORMAT {
        return Err(Error::InvalidSync("not a Stechuhr sync file".to_string()));
    }
    if snapshot.version > VERSION {
        return Err(Error::InvalidSync(format!(
            "the file was written by a newer version of the app (file version {}, \
             this app understands up to {VERSION}); please update the app",
            snapshot.version
        )));
    }
    Ok(snapshot)
}

/// What a snapshot contains, for showing to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub hash: String,
    /// When the file was written; `None` for the data on this device.
    pub exported_at: Option<String>,
    pub stretches: usize,
    pub days: usize,
    /// Start of the most recent stretch.
    pub latest_stretch: Option<String>,
}

fn info_of(data: &Data, exported_at: Option<String>) -> SnapshotInfo {
    SnapshotInfo {
        hash: hash_of(data),
        exported_at,
        stretches: data.stretches.len(),
        days: data.days.len(),
        latest_stretch: data.stretches.last().map(|s| s.start.clone()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncAction {
    /// Both sides have the same data.
    UpToDate,
    /// Only this device changed: write the shared file.
    Upload,
    /// Only the shared file changed: replace the data on this device.
    Download,
    /// Both changed: the user has to choose.
    Conflict,
}

/// The decision table. `empty` is the hash of a fresh installation: a device
/// that has never recorded anything counts as unchanged.
pub fn decide(local: &str, remote: Option<&str>, last: Option<&str>, empty: &str) -> SyncAction {
    let Some(remote) = remote else { return SyncAction::Upload };
    if remote == local {
        return SyncAction::UpToDate;
    }
    let remote_unchanged = last == Some(remote) || remote == empty;
    let local_unchanged = last == Some(local) || local == empty;
    match (local_unchanged, remote_unchanged) {
        (_, true) => SyncAction::Upload,
        (true, false) => SyncAction::Download,
        (false, false) => SyncAction::Conflict,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPlan {
    pub action: SyncAction,
    pub local: SnapshotInfo,
    pub remote: Option<SnapshotInfo>,
}

impl Store {
    pub fn get_meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// `None` removes the key.
    pub fn set_meta(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, v],
            )?,
            None => self.conn.execute("DELETE FROM meta WHERE key = ?1", [key])?,
        };
        Ok(())
    }

    fn snapshot_data(&self) -> Result<Data> {
        let stretches = aggregate::intervals(&self.punches_before(i64::MAX)?)
            .iter()
            .map(|i| StretchRec {
                start: i.start.to_rfc3339_opts(SecondsFormat::Secs, false),
                stop: i.end.map(|e| e.to_rfc3339_opts(SecondsFormat::Secs, false)),
            })
            .collect();

        // Days without any setting are not data, so they are left out.
        let mut stmt = self.conn.prepare(
            "SELECT date, pause_min, target_min FROM days
             WHERE pause_min != 0 OR target_min IS NOT NULL ORDER BY date",
        )?;
        let days = stmt
            .query_map([], |r| {
                Ok(DayRec { date: r.get(0)?, pause_min: r.get(1)?, target_min: r.get(2)? })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut stmt = self.conn.prepare(
            "SELECT valid_from, weekday, minutes FROM target_schedules ORDER BY valid_from, weekday",
        )?;
        let mut schedules: Vec<ScheduleRec> = Vec::new();
        for row in stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })? {
            let (valid_from, weekday, minutes) = row?;
            if schedules.last().is_none_or(|s| s.valid_from != valid_from) {
                schedules.push(ScheduleRec { valid_from, minutes: [0; 7] });
            }
            schedules.last_mut().expect("just pushed").minutes[weekday as usize] = minutes;
        }
        Ok(Data { stretches, days, schedules })
    }

    /// Hash of the data on this device.
    pub fn sync_hash(&self) -> Result<String> {
        Ok(hash_of(&self.snapshot_data()?))
    }

    /// The data on this device as a readable JSON document.
    pub fn sync_snapshot(&self, exported_at: DateTime<FixedOffset>) -> Result<String> {
        let snapshot = Snapshot {
            format: FORMAT.to_string(),
            version: VERSION,
            exported_at: exported_at.to_rfc3339_opts(SecondsFormat::Secs, false),
            data: self.snapshot_data()?,
        };
        Ok(serde_json::to_string_pretty(&snapshot).expect("plain data serialises"))
    }

    /// Checks a document from the shared file and describes it.
    pub fn describe_snapshot(json: &str) -> Result<SnapshotInfo> {
        let s = parse(json)?;
        Ok(info_of(&s.data, Some(s.exported_at)))
    }

    /// What to do with the shared file (`None` if there is none yet).
    pub fn sync_plan(&self, remote_json: Option<&str>) -> Result<SyncPlan> {
        let local_data = self.snapshot_data()?;
        let local = info_of(&local_data, None);
        let remote = remote_json.map(Self::describe_snapshot).transpose()?;
        let empty = Store::open_in_memory()?.sync_hash()?;
        let last = self.get_meta(LAST_HASH_KEY)?;
        let action = decide(
            &local.hash,
            remote.as_ref().map(|r| r.hash.as_str()),
            last.as_deref(),
            &empty,
        );
        Ok(SyncPlan { action, local, remote })
    }

    /// Remembers that this device and the shared file hold `json`'s data.
    pub fn sync_mark_synced(&self, json: &str) -> Result<()> {
        let hash = Self::describe_snapshot(json)?.hash;
        self.set_meta(LAST_HASH_KEY, Some(&hash))
    }

    /// Replaces all data on this device with the snapshot and marks it synced.
    /// All or nothing: an invalid snapshot changes nothing.
    pub fn sync_accept_remote(&self, json: &str) -> Result<()> {
        let snapshot = parse(json)?;
        self.restore(&snapshot.data)?;
        self.set_meta(LAST_HASH_KEY, Some(&hash_of(&snapshot.data)))
    }

    fn restore(&self, data: &Data) -> Result<()> {
        // Validate everything before touching the database.
        let bad = |what: String| Error::InvalidSync(what);
        let mut stretches = Vec::new();
        for s in &data.stretches {
            let start = DateTime::parse_from_rfc3339(&s.start)
                .map_err(|_| bad(format!("'{}' is not a timestamp", s.start)))?;
            let stop = s
                .stop
                .as_deref()
                .map(|t| {
                    DateTime::parse_from_rfc3339(t).map_err(|_| bad(format!("'{t}' is not a timestamp")))
                })
                .transpose()?;
            if stop.is_some_and(|t| t < start) {
                return Err(bad(format!("the stretch starting {} stops before it starts", s.start)));
            }
            stretches.push((start, stop));
        }
        stretches.sort_by_key(|(a, b)| (a.timestamp(), b.map_or(i64::MAX, |b| b.timestamp())));
        for d in &data.days {
            d.date.parse::<NaiveDate>().map_err(|_| bad(format!("'{}' is not a date", d.date)))?;
            if d.pause_min < 0 || d.target_min.is_some_and(|t| t < 0) {
                return Err(bad(format!("negative duration on {}", d.date)));
            }
        }
        for sch in &data.schedules {
            sch.valid_from
                .parse::<NaiveDate>()
                .map_err(|_| bad(format!("'{}' is not a date", sch.valid_from)))?;
            if sch.minutes.iter().any(|&m| m < 0) {
                return Err(bad(format!("negative target in the schedule from {}", sch.valid_from)));
            }
        }

        self.conn.execute_batch("BEGIN")?;
        let written = (|| -> Result<()> {
            self.conn.execute_batch("DELETE FROM punches; DELETE FROM days; DELETE FROM target_schedules")?;
            for (start, stop) in &stretches {
                self.insert(PunchKind::In, *start)?;
                if let Some(stop) = stop {
                    self.insert(PunchKind::Out, *stop)?;
                }
            }
            for d in &data.days {
                self.conn.execute(
                    "INSERT INTO days (date, pause_min, target_min) VALUES (?1, ?2, ?3)",
                    params![d.date, d.pause_min, d.target_min],
                )?;
            }
            for sch in &data.schedules {
                for (weekday, minutes) in sch.minutes.iter().enumerate() {
                    self.conn.execute(
                        "INSERT INTO target_schedules (valid_from, weekday, minutes) VALUES (?1, ?2, ?3)",
                        params![sch.valid_from, weekday as i64, minutes],
                    )?;
                }
            }
            Self::seed_default_schedule(&self.conn)?;
            self.check_sequence().map_err(|e| match e {
                Error::InvalidSequence => bad("the stretches overlap each other".to_string()),
                other => other,
            })
        })();
        self.conn.execute_batch(if written.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    const NOW: &str = "2026-10-20T12:00:00+02:00";

    fn device(stretches: &[(&str, &str)]) -> Store {
        let store = Store::open_in_memory().unwrap();
        for (a, b) in stretches {
            store.add_interval(at(a), Some(at(b))).unwrap();
        }
        store
    }

    const A: (&str, &str) = ("2026-10-08T08:00:00+02:00", "2026-10-08T12:00:00+02:00");
    const B: (&str, &str) = ("2026-10-08T13:00:00+02:00", "2026-10-08T17:00:00+02:00");

    fn json(store: &Store) -> String {
        store.sync_snapshot(at(NOW)).unwrap()
    }

    // ---- the decision table ---------------------------------------------

    #[test]
    fn decision_table() {
        use SyncAction::*;
        let d = |local, remote, last| decide(local, remote, last, "empty");
        // No shared file yet.
        assert_eq!(d("L", None, None), Upload);
        assert_eq!(d("L", None, Some("L")), Upload);
        // Same data.
        assert_eq!(d("L", Some("L"), None), UpToDate);
        assert_eq!(d("L", Some("L"), Some("old")), UpToDate);
        // Only this device changed since the last sync.
        assert_eq!(d("L2", Some("R"), Some("R")), Upload);
        // Only the shared file changed.
        assert_eq!(d("L", Some("R2"), Some("L")), Download);
        // Both changed.
        assert_eq!(d("L2", Some("R2"), Some("old")), Conflict);
        // Never synced, both have data.
        assert_eq!(d("L", Some("R"), None), Conflict);
        // A fresh install takes what is there; an empty file takes what we have.
        assert_eq!(d("empty", Some("R"), None), Download);
        assert_eq!(d("L", Some("empty"), None), Upload);
        assert_eq!(d("empty", Some("empty"), None), UpToDate);
    }

    // ---- the snapshot --------------------------------------------------

    #[test]
    fn snapshot_is_readable_json_with_all_data() {
        let store = device(&[A, B]);
        store.punch(PunchKind::In, at("2026-10-09T08:00:00+02:00")).unwrap();
        store.set_pause(day("2026-10-08"), 30).unwrap();
        store.set_target(day("2026-10-09"), Some(240)).unwrap();
        let text = json(&store);

        assert!(text.contains("\n  \"stretches\""), "pretty printed:\n{text}");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["format"], "stechuhr-sync");
        assert_eq!(v["version"], 1);
        assert_eq!(v["exported_at"], NOW);
        assert_eq!(v["stretches"][0]["start"], A.0);
        assert_eq!(v["stretches"][0]["stop"], A.1);
        assert_eq!(v["stretches"][2]["stop"], serde_json::Value::Null, "running");
        assert_eq!(v["days"][0], serde_json::json!({"date": "2026-10-08", "pause_min": 30, "target_min": null}));
        assert_eq!(v["days"][1], serde_json::json!({"date": "2026-10-09", "pause_min": 0, "target_min": 240}));
        assert_eq!(
            v["schedules"][0],
            serde_json::json!({"valid_from": "0001-01-01", "minutes": [444, 444, 444, 444, 444, 0, 0]})
        );
    }

    #[test]
    fn the_hash_depends_on_the_data_only() {
        let store = device(&[A]);
        let h = store.sync_hash().unwrap();
        // Another export time does not matter.
        let a = Store::describe_snapshot(&store.sync_snapshot(at(NOW)).unwrap()).unwrap();
        let b = Store::describe_snapshot(&store.sync_snapshot(at("2027-01-01T00:00:00+01:00")).unwrap()).unwrap();
        assert_eq!((a.hash.as_str(), b.hash.as_str()), (h.as_str(), h.as_str()));
        assert_eq!(a.exported_at.as_deref(), Some(NOW));

        // Days without a setting are not data.
        store.set_pause(day("2026-10-08"), 0).unwrap();
        assert_eq!(store.sync_hash().unwrap(), h);
        // Real changes are.
        store.set_pause(day("2026-10-08"), 15).unwrap();
        assert_ne!(store.sync_hash().unwrap(), h);
        store.set_pause(day("2026-10-08"), 0).unwrap();
        assert_eq!(store.sync_hash().unwrap(), h, "back to the same data");
        assert_ne!(device(&[A, B]).sync_hash().unwrap(), h);
    }

    #[test]
    fn describes_a_snapshot() {
        let store = device(&[A, B]);
        store.set_pause(day("2026-10-08"), 30).unwrap();
        let info = Store::describe_snapshot(&json(&store)).unwrap();
        assert_eq!((info.stretches, info.days), (2, 1));
        assert_eq!(info.latest_stretch.as_deref(), Some(B.0));
    }

    // ---- restoring -----------------------------------------------------

    #[test]
    fn restoring_gives_the_same_data_everywhere() {
        let source = device(&[A, B, ("2026-10-08T23:00:00-04:00", "2026-10-09T02:00:00-04:00")]);
        source.punch(PunchKind::In, at("2026-10-12T08:00:00+02:00")).unwrap();
        source.set_pause(day("2026-10-08"), 30).unwrap();
        source.set_target(day("2026-10-09"), Some(100)).unwrap();
        source.set_target_schedule(day("2026-10-12"), [480, 480, 480, 480, 0, 0, 0]).unwrap();

        let target = Store::open_in_memory().unwrap();
        target.sync_accept_remote(&json(&source)).unwrap();
        assert_eq!(target.sync_hash().unwrap(), source.sync_hash().unwrap());
        assert_eq!(target.export_times_csv().unwrap(), source.export_times_csv().unwrap());
        assert_eq!(
            target.export_days_csv(at(NOW)).unwrap(),
            source.export_days_csv(at(NOW)).unwrap()
        );
        assert!(target.is_punched_in().unwrap());
    }

    #[test]
    fn restoring_replaces_everything() {
        let target = device(&[A]);
        target.set_pause(day("2026-10-01"), 45).unwrap();
        target.set_target_schedule(day("2026-09-01"), [1; 7]).unwrap();
        let source = device(&[B]);
        target.sync_accept_remote(&json(&source)).unwrap();
        assert_eq!(target.sync_hash().unwrap(), source.sync_hash().unwrap());
        assert_eq!(target.export_times_csv().unwrap().lines().count(), 2);
        assert_eq!(target.get_day(day("2026-10-01"), at(NOW)).unwrap().pause_min, 0);
    }

    #[test]
    fn a_missing_default_schedule_is_restored() {
        let mut v: serde_json::Value = serde_json::from_str(&json(&device(&[A]))).unwrap();
        v["schedules"] = serde_json::json!([]);
        let target = Store::open_in_memory().unwrap();
        target.sync_accept_remote(&v.to_string()).unwrap();
        assert_eq!(target.target_schedule(day("2026-10-08")).unwrap(), [444, 444, 444, 444, 444, 0, 0]);
    }

    #[test]
    fn an_invalid_file_changes_nothing() {
        let target = device(&[A]);
        let before = json(&target);
        let good = json(&device(&[B]));
        let with = |f: &dyn Fn(&mut serde_json::Value)| {
            let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
            f(&mut v);
            v.to_string()
        };
        let cases = [
            ("garbage".to_string(), "not a Stechuhr sync file"),
            (r#"{"hello": 1}"#.to_string(), "not a Stechuhr sync file"),
            (with(&|v| v["format"] = "other".into()), "not a Stechuhr sync file"),
            (with(&|v| v["version"] = 99.into()), "newer version"),
            (with(&|v| v["stretches"][0]["start"] = "yesterday".into()), "not a timestamp"),
            (with(&|v| v["stretches"][0]["stop"] = "2020-01-01T00:00:00+00:00".into()), "stops before it starts"),
            (with(&|v| v["days"] = serde_json::json!([{"date": "x", "pause_min": 0, "target_min": 1}])), "not a date"),
            (with(&|v| v["days"] = serde_json::json!([{"date": "2026-10-08", "pause_min": -5, "target_min": null}])), "negative"),
            (
                with(&|v| {
                    v["stretches"] = serde_json::json!([
                        {"start": "2026-10-08T08:00:00+02:00", "stop": "2026-10-08T12:00:00+02:00"},
                        {"start": "2026-10-08T11:00:00+02:00", "stop": "2026-10-08T13:00:00+02:00"},
                    ])
                }),
                "overlap",
            ),
        ];
        for (text, expected) in cases {
            let err = target.sync_accept_remote(&text).unwrap_err().to_string();
            assert!(err.contains(expected), "{err} should mention {expected}");
            assert_eq!(json(&target), before, "unchanged after: {err}");
        }
    }

    // ---- two devices ------------------------------------------------------

    #[test]
    fn two_devices_syncing() {
        let phone = device(&[A]);
        let laptop = Store::open_in_memory().unwrap();

        // Nothing shared yet: the phone uploads.
        let plan = phone.sync_plan(None).unwrap();
        assert_eq!(plan.action, SyncAction::Upload);
        let shared = json(&phone);
        phone.sync_mark_synced(&shared).unwrap();
        assert_eq!(phone.sync_plan(Some(&shared)).unwrap().action, SyncAction::UpToDate);

        // The fresh laptop takes it.
        let plan = laptop.sync_plan(Some(&shared)).unwrap();
        assert_eq!(plan.action, SyncAction::Download);
        assert_eq!(plan.remote.as_ref().unwrap().stretches, 1);
        assert_eq!(plan.local.stretches, 0);
        laptop.sync_accept_remote(&shared).unwrap();
        assert_eq!(laptop.sync_plan(Some(&shared)).unwrap().action, SyncAction::UpToDate);

        // The laptop records more and pushes; the phone then pulls, even though
        // the laptop deleted something the phone still has.
        let extra = laptop.punch(PunchKind::In, at("2026-10-09T08:00:00+02:00"));
        extra.unwrap();
        assert_eq!(laptop.sync_plan(Some(&shared)).unwrap().action, SyncAction::Upload);
        let shared2 = json(&laptop);
        laptop.sync_mark_synced(&shared2).unwrap();
        assert_eq!(phone.sync_plan(Some(&shared2)).unwrap().action, SyncAction::Download);
        phone.sync_accept_remote(&shared2).unwrap();
        assert_eq!(phone.sync_hash().unwrap(), laptop.sync_hash().unwrap());

        // Deleting on the phone is a change like any other and syncs to the laptop.
        let a = aggregate::intervals(&phone.punches_before(i64::MAX).unwrap())[0].clone();
        phone.delete_interval(a.in_id, a.out_id).unwrap();
        assert_eq!(phone.sync_plan(Some(&shared2)).unwrap().action, SyncAction::Upload);
        let shared3 = json(&phone);
        phone.sync_mark_synced(&shared3).unwrap();
        assert_eq!(laptop.sync_plan(Some(&shared3)).unwrap().action, SyncAction::Download);
        laptop.sync_accept_remote(&shared3).unwrap();
        assert_eq!(laptop.export_times_csv().unwrap().lines().count(), 2, "A is gone");
    }

    #[test]
    fn changes_on_both_devices_are_a_conflict() {
        let phone = device(&[A]);
        let laptop = Store::open_in_memory().unwrap();
        let shared = json(&phone);
        phone.sync_mark_synced(&shared).unwrap();
        laptop.sync_accept_remote(&shared).unwrap();

        phone.add_interval(at(B.0), Some(at(B.1))).unwrap();
        let from_phone = json(&phone);
        phone.sync_mark_synced(&from_phone).unwrap(); // phone synced first
        laptop.set_pause(day("2026-10-08"), 30).unwrap(); // laptop changed meanwhile

        let plan = laptop.sync_plan(Some(&from_phone)).unwrap();
        assert_eq!(plan.action, SyncAction::Conflict);
        assert_eq!((plan.local.stretches, plan.remote.as_ref().unwrap().stretches), (1, 2));
    }

    #[test]
    fn first_sync_with_data_on_both_sides_is_a_conflict() {
        let phone = device(&[A]);
        let laptop = device(&[B]);
        assert_eq!(laptop.sync_plan(Some(&json(&phone))).unwrap().action, SyncAction::Conflict);
    }

    #[test]
    fn plan_rejects_a_foreign_file() {
        let store = Store::open_in_memory().unwrap();
        assert!(matches!(store.sync_plan(Some("{}")), Err(Error::InvalidSync(_))));
    }

    #[test]
    fn meta_values() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.get_meta("k").unwrap(), None);
        store.set_meta("k", Some("v1")).unwrap();
        store.set_meta("k", Some("v2")).unwrap();
        assert_eq!(store.get_meta("k").unwrap().as_deref(), Some("v2"));
        store.set_meta("k", None).unwrap();
        assert_eq!(store.get_meta("k").unwrap(), None);
    }
}
