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

/// Delete one archived ride: its ride file, its sidecar and the journal it was written through.
///
/// Called with the ride's **sidecar**, because that is the name all three files were written under and the
/// file this module lists rides by. Three files are one ride, and removing only the one a rider can see
/// would leave either a row that comes back (the sidecar *is* the index, [`list_rides`]) or a file nobody
/// can see again — the journal of a ride that is no longer in the list.
///
/// The **sidecar goes last**, and that is the whole of the ordering: it is the index entry, so a deletion
/// that fails half-way leaves a ride that is still listed (and can be deleted again) rather than a row
/// whose ride file is gone. A file that is not there is not an error — an archive written before journals
/// existed, or one that was cleaned up by hand, is a ride a rider may still want to delete. What it
/// returns is what it actually removed, for the log.
pub fn delete_ride(sidecar: &Path) -> Result<Vec<PathBuf>> {
    let name = sidecar
        .file_name()
        .and_then(|name| name.to_str())
        .with_context(|| format!("not a ride sidecar: {}", sidecar.display()))?;
    let stem = name
        .strip_suffix(".meta.json")
        .with_context(|| format!("not a ride sidecar: {}", sidecar.display()))?;
    let dir = sidecar.parent().unwrap_or(Path::new("."));

    let mut gone = Vec::new();
    for suffix in [".jsonl", ".tcx", ".meta.json"] {
        let path = dir.join(format!("{stem}{suffix}"));
        match std::fs::remove_file(&path) {
            Ok(()) => gone.push(path),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(err).with_context(|| format!("cannot delete {}", path.display()));
            }
        }
    }
    Ok(gone)
}

/// Write down that a ride is on Strava.
///
/// The sidecar is the archive's index ([`list_rides`]), so marking a ride goes through the same file the
/// list is built from: the row that shows a ride as uploaded is reading this field, not a second place
/// that could disagree with it.
///
/// Written **to a file beside it and renamed**, because the sidecar is the index: a write that is
/// interrupted half-way would take the ride out of the list entirely, while a rename either happened or
/// did not. A file left by a crash (`.meta.json.tmp`) is not a sidecar and is not listed.
pub fn mark_uploaded(sidecar: &Path, activity_id: Option<u64>, at_unix: f64) -> Result<()> {
    let mut meta = read_sidecar(sidecar)?;
    meta.strava = Some(crate::record::StravaUpload {
        activity_id,
        uploaded_at_unix: at_unix,
    });
    write_sidecar(sidecar, &meta)
}

/// Write down that this ride's file was **handed to Strava by hand** — what the app did, nothing more.
///
/// No claim about Strava is written: the hand-over makes no request, so there is no answer that could say the
/// ride arrived. What the note buys is that the row stops offering the same hand-over and that the API upload
/// can say beforehand that this ride has already been taken to Strava's page once.
///
/// Written through the same file-and-rename as the upload's mark, for the same reason: the sidecar **is** the
/// index this list is built from.
pub fn mark_handed_over(sidecar: &Path, at_unix: f64) -> Result<()> {
    let mut meta = read_sidecar(sidecar)?;
    meta.handed_over = Some(crate::record::HandOver { at_unix });
    write_sidecar(sidecar, &meta)
}

/// Replace a ride's sidecar in place — written beside it and renamed, because the sidecar is the archive's
/// index: a half-written one would take the ride out of the list entirely, while a rename either happened or
/// did not.
fn write_sidecar(sidecar: &Path, meta: &crate::record::RideMeta) -> Result<()> {
    let text = serde_json::to_string_pretty(meta).context("cannot write the ride's sidecar")?;
    let scratch = sidecar.with_extension("json.tmp");
    std::fs::write(&scratch, text)
        .with_context(|| format!("cannot write {}", scratch.display()))?;
    std::fs::rename(&scratch, sidecar)
        .with_context(|| format!("cannot put {} in place", sidecar.display()))?;
    Ok(())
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

    /// Deleting a ride takes **all three** of its files — the ride, its record and the journal it was
    /// written through — and leaves every other ride alone. A file that is not there (an archive from
    /// before journals, one cleaned up by hand) is not an error, and what is gone is `rides/`-local, so
    /// nothing outside the archive is touched.
    #[test]
    fn deleting_a_ride_takes_its_three_files_and_nothing_else() {
        let dir = scratch("delete");
        sidecar(&dir, "ride-100", 1_700_000_100.0, 1000.0);
        sidecar(&dir, "ride-200", 1_700_000_200.0, 2000.0);
        std::fs::write(dir.join("ride-100.jsonl"), "{}\n").unwrap();
        // A second ride with no journal at all, and a file that is none of the three.
        let keep = dir.join("notes.txt");
        std::fs::write(&keep, "mine").unwrap();

        let ride = list_rides(&dir)
            .expect("list")
            .rides
            .into_iter()
            .find(|ride| ride.sidecar.ends_with("ride-100.meta.json"))
            .expect("the ride is listed");
        let gone = delete_ride(&ride.sidecar).expect("delete it");

        let mut names: Vec<String> = gone
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["ride-100.jsonl", "ride-100.meta.json", "ride-100.tcx"],
            "the ride, its record and its journal"
        );
        for name in &names {
            assert!(!dir.join(name).exists(), "{name} is gone");
        }
        assert!(keep.exists(), "a file that is not part of a ride stays");
        let left = list_rides(&dir).expect("list again");
        assert_eq!(left.rides.len(), 1, "the other ride is still there");
        assert!(left.rides[0].sidecar.ends_with("ride-200.meta.json"));

        // Deleting it a second time is nothing to do, not a fault: the ride has no journal any more either.
        let again = delete_ride(&dir.join("ride-100.meta.json")).expect("nothing left to delete");
        assert!(again.is_empty(), "nothing was removed: {again:?}");
        // And a path that is not a sidecar is refused rather than guessed at.
        assert!(
            delete_ride(&dir.join("ride-100.tcx")).is_err(),
            "a file that is not a ride's record is not a ride"
        );
        assert!(keep.exists(), "and nothing was deleted while refusing");
    }

    /// Marking a ride as uploaded writes the fact into the file the list is built from — and leaves every
    /// other field of the sidecar exactly as it was, because the sidecar is also the ride's own record.
    #[test]
    fn marking_a_ride_as_uploaded_survives_the_round_trip() {
        let dir = scratch("mark");
        sidecar(&dir, "ride-100", 1_700_000_100.0, 1000.0);
        let path = dir.join("ride-100.meta.json");
        let before = read_sidecar(&path).expect("read it");
        assert!(before.strava.is_none(), "a fresh ride is not uploaded");

        mark_uploaded(&path, Some(91_827_364), 1_700_000_500.0).expect("mark it");

        let after = read_sidecar(&path).expect("read it back");
        let marked = after.strava.expect("the mark is there");
        assert_eq!(marked.activity_id, Some(91_827_364));
        assert_eq!(marked.uploaded_at_unix, 1_700_000_500.0);
        assert_eq!(after.distance_m, before.distance_m, "the rest is untouched");
        assert_eq!(after.summary, before.summary);
        assert_eq!(after.route_id, before.route_id);

        // The list sees it, because the list is this file.
        let listed = list_rides(&dir).expect("list");
        assert!(
            listed.rides[0].meta.strava.is_some(),
            "the row the list builds shows it as uploaded"
        );

        // A crash beside the write leaves a `.tmp` that is not a ride and not an error.
        std::fs::write(dir.join("ride-100.meta.json.tmp"), "{ half a file").unwrap();
        let listed = list_rides(&dir).expect("list again");
        assert_eq!(listed.rides.len(), 1, "the scratch file is not a ride");
        assert!(listed.unreadable.is_empty(), "{:?}", listed.unreadable);

        // A duplicate that named no activity still marks the ride — no invented id.
        mark_uploaded(&path, None, 1_700_000_600.0).expect("mark it again");
        let again = read_sidecar(&path).expect("read");
        assert_eq!(again.strava.unwrap().activity_id, None);

        // And a file that is not a sidecar is refused rather than guessed at.
        assert!(mark_uploaded(&dir.join("notes.txt"), None, 1.0).is_err());
    }

    /// A hand-over is written down as what it is — the app's own act — and **not** as an upload: the ride
    /// stays without an upload id and without a tick, because no request was made and nothing answered.
    #[test]
    fn marking_a_hand_over_claims_nothing_about_strava() {
        let dir = scratch("hand-over");
        sidecar(&dir, "ride-300", 1_700_000_300.0, 3000.0);
        let path = dir.join("ride-300.meta.json");
        let before = read_sidecar(&path).expect("read it");
        assert!(
            before.handed_over.is_none(),
            "a fresh ride was never handed over"
        );

        mark_handed_over(&path, 1_700_000_700.0).expect("mark it");

        let after = read_sidecar(&path).expect("read it back");
        let hand = after.handed_over.expect("the note is there");
        assert_eq!(hand.at_unix, 1_700_000_700.0);
        assert!(
            after.strava.is_none(),
            "a hand-over is not an upload: Strava answered nothing"
        );
        assert_eq!(after.distance_m, before.distance_m, "the rest is untouched");

        // The list sees it, because the list is this file — and a real upload still wins afterwards.
        let listed = list_rides(&dir).expect("list");
        assert!(listed.rides[0].meta.handed_over.is_some());
        mark_uploaded(&path, Some(91_827_365), 1_700_000_800.0).expect("upload it after all");
        let both = read_sidecar(&path).expect("read");
        assert!(both.handed_over.is_some(), "the note stays as a record");
        assert_eq!(both.strava.expect("uploaded").activity_id, Some(91_827_365));

        // And a file that is not a sidecar is refused rather than guessed at.
        assert!(mark_handed_over(&dir.join("notes.txt"), 1.0).is_err());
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
