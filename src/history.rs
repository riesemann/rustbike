//! Reading the ride history: the sidecars in `rides/` **are** the index.
//!
//! Every recorded ride writes a `.meta.json` next to its TCX
//! ([`crate::record::RideMeta`]), and that sidecar carries everything a list
//! needs — when the ride started, on which route, how far, how long and what it
//! came to. So the history is a directory scan and a parse, not a database: no
//! index to keep in sync with the files, and a ride that is still being written
//! (its sidecar does not exist yet) is simply not listed.
//!
//! A sidecar that cannot be read is **reported, not dropped**: a history that
//! silently loses a ride is worse than one that says which file is broken.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use time::{OffsetDateTime, UtcOffset};

use crate::record::RideMeta;

/// One archived ride.
#[derive(Debug, Clone)]
pub struct RideEntry {
    pub meta: RideMeta,
    /// The ride itself; the list does not need it, the export and a later
    /// best-time comparison do.
    pub tcx: PathBuf,
    pub sidecar: PathBuf,
}

/// What the history directory held.
#[derive(Debug, Default)]
pub struct History {
    /// Newest ride first — the one a rider looks for is the one he just did.
    pub rides: Vec<RideEntry>,
    /// Sidecars that could not be read, each with its reason.
    pub unreadable: Vec<String>,
}

impl History {
    /// Total distance of everything ridden, for a line under the list.
    pub fn total_distance_m(&self) -> f64 {
        self.rides.iter().map(|ride| ride.meta.distance_m).sum()
    }
}

/// Read every ride in `dir`, newest first.
///
/// A missing directory is an empty history and not an error — it is what a fresh
/// installation has before the first ride.
pub fn list_rides(dir: &Path) -> Result<History> {
    let mut history = History::default();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(history),
        Err(err) => {
            return Err(err)
                .with_context(|| format!("cannot read the ride directory {}", dir.display()));
        }
    };
    for entry in entries {
        let path = entry
            .with_context(|| format!("cannot read an entry of {}", dir.display()))?
            .path();
        let name = match path.file_name().and_then(|name| name.to_str()) {
            Some(name) => name,
            None => continue,
        };
        if !name.ends_with(".meta.json") {
            continue;
        }
        match read_sidecar(&path) {
            Ok(meta) => {
                let stem = &name[..name.len() - ".meta.json".len()];
                history.rides.push(RideEntry {
                    meta,
                    tcx: dir.join(format!("{stem}.tcx")),
                    sidecar: path,
                });
            }
            Err(err) => history.unreadable.push(format!("{name}: {err:#}")),
        }
    }
    history
        .rides
        .sort_by(|a, b| b.meta.started_at_unix.total_cmp(&a.meta.started_at_unix));
    Ok(history)
}

fn read_sidecar(path: &Path) -> Result<RideMeta> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&text).context("not a ride sidecar")
}

/// The offset ride times are displayed in, or UTC when the system will not say
/// (a container without a timezone, say). The list is still correct, just in UTC.
pub fn local_offset() -> UtcOffset {
    UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC)
}

/// A ride's start, as `2026-10-24 10:49` in `offset`.
pub fn format_started(started_at_unix: f64, offset: UtcOffset) -> String {
    match OffsetDateTime::from_unix_timestamp(started_at_unix as i64) {
        Ok(time) => {
            let time = time.to_offset(offset);
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                time.year(),
                time.month() as u8,
                time.day(),
                time.hour(),
                time.minute()
            )
        }
        // A timestamp from the future or before the epoch: say so rather than
        // showing a made-up date.
        Err(_) => "?".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::RideSummary;

    /// A directory of its own per test, emptied first.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustbike-history-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create the scratch dir");
        dir
    }

    fn sidecar(dir: &Path, stem: &str, started_at_unix: f64, distance_m: f64) {
        let meta = RideMeta::new(
            "route".into(),
            Some("Flat Loop".into()),
            started_at_unix,
            1.0,
            true,
            1200.0,
            100.0,
        );
        let mut meta = meta;
        meta.distance_m = distance_m;
        meta.summary = RideSummary {
            samples: 15,
            ..RideSummary::default()
        };
        std::fs::write(
            dir.join(format!("{stem}.meta.json")),
            serde_json::to_string(&meta).unwrap(),
        )
        .expect("write the sidecar");
        std::fs::write(dir.join(format!("{stem}.tcx")), "<TrainingCenterDatabase/>")
            .expect("write a stand-in tcx");
    }

    /// The list is the sidecars, newest first — and it says what it could not
    /// read instead of quietly losing that ride.
    #[test]
    fn the_history_is_the_sidecars_newest_first() {
        let dir = scratch("list");
        sidecar(&dir, "ride-100", 1_700_000_100.0, 1000.0);
        sidecar(&dir, "ride-300", 1_700_000_300.0, 3000.0);
        sidecar(&dir, "ride-200", 1_700_000_200.0, 2000.0);
        // A journal has no sidecar yet (the ride is still running), and this one
        // is simply damaged.
        std::fs::write(dir.join("ride-400.jsonl"), "{}\n").unwrap();
        std::fs::write(dir.join("ride-999.meta.json"), "{ not json").unwrap();

        let history = list_rides(&dir).expect("list the rides");
        let started: Vec<f64> = history
            .rides
            .iter()
            .map(|ride| ride.meta.started_at_unix)
            .collect();
        assert_eq!(
            started,
            vec![1_700_000_300.0, 1_700_000_200.0, 1_700_000_100.0]
        );
        assert_eq!(history.rides[0].tcx, dir.join("ride-300.tcx"));
        assert_eq!(history.rides.len(), 3, "the journal is not a ride yet");
        assert_eq!(history.unreadable.len(), 1, "{:?}", history.unreadable);
        assert!(
            history.unreadable[0].starts_with("ride-999.meta.json"),
            "{:?}",
            history.unreadable
        );
        assert!((history.total_distance_m() - 6000.0).abs() < 1e-9);
    }

    /// A fresh installation has no `rides/` at all, and that is not a fault.
    #[test]
    fn a_missing_ride_directory_is_an_empty_history() {
        let dir = std::env::temp_dir().join("rustbike-history-does-not-exist");
        let _ = std::fs::remove_dir_all(&dir);
        let history = list_rides(&dir).expect("a missing directory is not an error");
        assert!(history.rides.is_empty());
        assert!(history.unreadable.is_empty());
    }

    /// The list shows times the rider recognises. The offset comes in as an
    /// argument so the test does not depend on the machine's timezone.
    #[test]
    fn a_ride_time_is_shown_in_the_given_offset() {
        // The start of the first ride of the end-screen check, 1792831731:
        // 2026-10-24 08:48 UTC, which was 10:48 in CEST.
        let unix = 1_792_831_731.0;
        assert_eq!(format_started(unix, UtcOffset::UTC), "2026-10-24 08:48");
        let cest = UtcOffset::from_hms(2, 0, 0).unwrap();
        assert_eq!(format_started(unix, cest), "2026-10-24 10:48");
        // A timezone west of Greenwich keeps the previous day, and the date has
        // to follow the offset rather than stay UTC's.
        let pst = UtcOffset::from_hms(-8, 0, 0).unwrap();
        assert_eq!(format_started(unix, pst), "2026-10-24 00:48");
        // Nonsense in, a question mark out - never a made-up date.
        assert_eq!(format_started(f64::MAX, UtcOffset::UTC), "?");
    }
}
