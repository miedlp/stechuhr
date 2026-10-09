// Copyright (c) 2025 Philipp Miedl
//
// SPDX-License-Identifier: EUPL-1.2

//! What the sync layer in Flutter needs. The file transfer to and from Google
//! Drive happens in Dart; everything about the data and the decisions is here.

use crate::api::timelog::{local_time, with_store};
use crate::db::Store;
use crate::sync::{SnapshotInfo, SyncAction, SyncPlan};

pub enum SyncActionView {
    /// Both sides have the same data.
    UpToDate,
    /// Only this device changed: write the shared file.
    Upload,
    /// Only the shared file changed: replace the data on this device.
    Download,
    /// Both changed: the user has to choose which side to keep.
    Conflict,
}

/// What one side holds, for showing in a conflict dialog.
pub struct SnapshotInfoView {
    /// When the shared file was written (`None` for this device).
    pub exported_at: Option<String>,
    pub stretches: u32,
    /// Days with a pause or a manually set target.
    pub days: u32,
    /// Start of the most recent stretch.
    pub latest_stretch: Option<String>,
}

pub struct SyncPlanView {
    pub action: SyncActionView,
    pub local: SnapshotInfoView,
    /// `None` if there is no shared file yet.
    pub remote: Option<SnapshotInfoView>,
}

fn info_view(i: SnapshotInfo) -> SnapshotInfoView {
    SnapshotInfoView {
        exported_at: i.exported_at,
        stretches: i.stretches as u32,
        days: i.days as u32,
        latest_stretch: i.latest_stretch,
    }
}

fn plan_view(p: SyncPlan) -> SyncPlanView {
    SyncPlanView {
        action: match p.action {
            SyncAction::UpToDate => SyncActionView::UpToDate,
            SyncAction::Upload => SyncActionView::Upload,
            SyncAction::Download => SyncActionView::Download,
            SyncAction::Conflict => SyncActionView::Conflict,
        },
        local: info_view(p.local),
        remote: p.remote.map(info_view),
    }
}

/// Decides what to do with the shared file's content (`None` if it does not
/// exist yet). Fails with a readable message if the file is not a Stechuhr file.
pub fn sync_plan(remote_json: Option<String>) -> Result<SyncPlanView, String> {
    with_store(|s| s.sync_plan(remote_json.as_deref())).map(plan_view)
}

/// The data on this device as the JSON document to store in the shared file.
pub fn sync_snapshot(now_unix: i64, utc_offset_secs: i32) -> Result<String, String> {
    let now = local_time(now_unix, utc_offset_secs)?;
    with_store(|s| s.sync_snapshot(now))
}

/// After a successful upload: remember that this device and the shared file
/// hold this data.
pub fn sync_mark_synced(json: String) -> Result<(), String> {
    with_store(|s| s.sync_mark_synced(&json))
}

/// Replaces all data on this device with the shared file's and marks it synced.
/// All or nothing.
pub fn sync_accept_remote(json: String) -> Result<(), String> {
    with_store(|s| s.sync_accept_remote(&json))
}

/// Settings and state of this device (never synced), e.g. the sync account.
pub fn get_meta(key: String) -> Result<Option<String>, String> {
    with_store(|s| s.get_meta(&key))
}

/// `None` removes the key.
pub fn set_meta(key: String, value: Option<String>) -> Result<(), String> {
    with_store(|s| s.set_meta(&key, value.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    #[test]
    fn plan_view_describes_both_sides() {
        let phone = Store::open_in_memory().unwrap();
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap();
        phone.add_interval(at("2026-10-08T08:00:00+02:00"), Some(at("2026-10-08T12:00:00+02:00"))).unwrap();
        let shared = phone.sync_snapshot(at("2026-10-09T12:00:00+02:00")).unwrap();

        let laptop = Store::open_in_memory().unwrap();
        let v = plan_view(laptop.sync_plan(Some(&shared)).unwrap());
        assert!(matches!(v.action, SyncActionView::Download));
        assert_eq!(v.local.stretches, 0);
        let remote = v.remote.unwrap();
        assert_eq!(remote.stretches, 1);
        assert_eq!(remote.exported_at.as_deref(), Some("2026-10-09T12:00:00+02:00"));
        assert_eq!(remote.latest_stretch.as_deref(), Some("2026-10-08T08:00:00+02:00"));

        let v = plan_view(laptop.sync_plan(None).unwrap());
        assert!(matches!(v.action, SyncActionView::Upload));
        assert!(v.remote.is_none());
    }
}
