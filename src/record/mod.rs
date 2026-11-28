//! Recording a ride: a crash-safe journal, the finished TCX and a sidecar with
//! the data the TCX has no field for.
//!
//! Samples are appended to a JSONL journal **as they arrive** and flushed, so a
//! crash costs at most the last second — a 90-minute ride must not be lost to a
//! panic at the end. `finalize` then writes the TCX and a sidecar JSON carrying
//! the route id and the distance-bin splits (TCX has no place for either, and
//! they cannot be re-derived from an archive written without them).

pub mod splits;
pub mod tcx;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::config::Ride as RideConfig;
use crate::record::splits::BinSplits;
use crate::ride::{InputFrame, Physics, Resistance, RideEngine, Sample};
use crate::route::profile::ElevationProfile;

/// Metadata of a ride, written as a sidecar next to the TCX.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RideMeta {
    /// Stable id of the route this ride was on.
    pub route_id: String,
    pub route_name: Option<String>,
    pub started_at_unix: f64,
    pub difficulty: f64,
    pub record_gps: bool,
    pub total_distance_m: f64,
    /// Actually ridden distance.
    pub distance_m: f64,
    /// Moving time in seconds.
    pub duration_s: f64,
    pub bins: BinSplits,
    /// What the ride came to (averages, maxima, metres climbed). `default` so a
    /// sidecar written before the summary existed still parses.
    #[serde(default)]
    pub summary: RideSummary,
    /// Whether this ride is on Strava, and which activity it became.
    ///
    /// In the sidecar rather than in a file of its own, and that is deliberate: the sidecars **are** the
    /// archive's index ([`crate::history`]), so a second file per ride would be a second thing to keep in
    /// step — and one the delete would have to remember. `default`, because every sidecar written before
    /// the upload existed has no such field, and "no field" means "not uploaded".
    #[serde(default)]
    pub strava: Option<StravaUpload>,
    /// Whether this ride's file was taken to Strava **by hand** — a note about what the app did, and nothing
    /// about Strava.
    ///
    /// It says that the rider was shown the file and Strava's upload page, and when. It does **not** claim the
    /// ride is on Strava: no request was made, so no answer says so — which is why it is a field of its own
    /// rather than an upload without a number. What it is for: the row does not offer the same hand-over twice,
    /// and the API upload can say beforehand that this ride was already taken to that page. `default`, because
    /// every sidecar written before this existed has no such field, and "no field" means "never handed over".
    #[serde(default)]
    pub handed_over: Option<HandOver>,
    /// Whether this ride was a **workout**: an `.erg` file's prescription rather than a road.
    ///
    /// In the sidecar because the sidecar **is** the archive's index: the ride list says which rows were
    /// workouts from this field and nothing else — a workout has no place behind it, and its name is a
    /// prescription, so a list that could not tell the two apart would show them as if they were the same kind
    /// of ride. `default`, and the default is the honest reading of "no field": every sidecar written before
    /// workouts existed is a route ride.
    #[serde(default)]
    pub workout: bool,
    /// The prescription this ride was ridden to, when it was a **workout**: the `.erg` file's own marks.
    ///
    /// The flag above says *what the ride was*; this says *what it was ridden to*, and it is here rather than
    /// read back out of the `.erg` when the archive is opened, for two reasons: the file may be gone by then,
    /// and a file edited afterwards would hang today's prescription on a ride ridden to another one. The ride's
    /// own files are this archive's truth, so the prescription is one of them. `default`, because rides
    /// recorded before the app kept it carry the flag and no marks — those rows are marked as workouts and have
    /// no picture to draw.
    #[serde(default)]
    pub prescription: Option<crate::erg::ErgWorkout>,
    /// Whether the **app drove** this ride rather than a rider riding it: a headless `--simulate`, or a
    /// window ride without hardware (`--no-ble`, which is where `--speed` and the 180 W demo live).
    ///
    /// It exists for exactly one decision: such a ride **never goes to Strava**. Nothing on it was ridden —
    /// the speed is a flag, the power a constant (or absent), and the heart rate the demo's own number — so
    /// an activity made from it would be a lie told in the rider's name, and the archive's other rides are
    /// the only thing on Strava that should claim to be a training session. The row therefore offers no way
    /// up for it and says why ([`crate::ui::history::RowStrava`]).
    ///
    /// `default`, like its two neighbours, and here the default is the honest one: a sidecar written before
    /// this existed came from a window with hardware, or from a replay of recorded frames — neither of which
    /// is an invented ride. `false` also means "field absent", so a genuine old ride is never locked out.
    #[serde(default)]
    pub simulated: bool,
}

/// That a ride's file was shown to Strava **by hand** once — when, and by nobody's confirmation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandOver {
    /// Seconds since the epoch, as the file was shown and the page opened.
    pub at_unix: f64,
}

/// That a ride was handed to Strava — what keeps it from being uploaded twice.
///
/// It records the **fact and the number**, not a promise: it is written once Strava has answered that the
/// upload became an activity, so a failed or interrupted upload leaves the ride unmarked and repeatable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StravaUpload {
    /// The activity Strava made of it, where Strava named one. A duplicate names the activity that was
    /// already there, and an answer that names none leaves this empty rather than invented.
    pub activity_id: Option<u64>,
    /// Seconds since the epoch, as the upload was finished.
    pub uploaded_at_unix: f64,
}

/// What `finalize` produced.
#[derive(Debug, Clone)]
pub struct Finalized {
    pub tcx: PathBuf,
    pub sidecar: PathBuf,
    pub journal: PathBuf,
    pub meta: RideMeta,
}

impl RideMeta {
    /// The metadata of a ride that is about to start.
    ///
    /// `distance_m`, `duration_s` and the bins are placeholders until
    /// [`Recorder::finalize`] fills them from the samples — they cannot be known
    /// at the start, and a ride that never reaches the end keeps them.
    pub fn new(
        route_id: String,
        route_name: Option<String>,
        started_at_unix: f64,
        difficulty: f64,
        record_gps: bool,
        total_distance_m: f64,
        bin_size_m: f64,
    ) -> Self {
        Self {
            route_id,
            route_name,
            started_at_unix,
            difficulty,
            record_gps,
            total_distance_m,
            distance_m: 0.0,
            duration_s: 0.0,
            bins: BinSplits {
                size_m: bin_size_m,
                count: 1,
                split_s: vec![None],
            },
            summary: RideSummary::default(),
            strava: None,
            handed_over: None,
            workout: false,
            prescription: None,
            simulated: false,
        }
    }

    /// The same metadata, marked as a ride the app **drove** rather than one a rider rode.
    ///
    /// A method rather than an eighth argument to [`Self::new`], because the flag is not part of what a ride
    /// *is* at its start — it is decided by where the numbers come from, and the two callers that know that
    /// are the headless `--simulate` and the window without a session. Read as
    /// `RideMeta::new(...).simulated()`.
    pub fn simulated(mut self) -> Self {
        self.simulated = true;
        self
    }

    /// Mark this ride as a **workout** — a load prescribed over time rather than a road (see
    /// [`crate::erg`]). Written once, when the recording is opened, and read back by the ride list.
    pub fn workout(mut self) -> Self {
        self.workout = true;
        self
    }

    /// The **prescription** this ride is being ridden to, from the workout the engine holds.
    ///
    /// Set beside [`Self::workout`] and at the same moment — the start of the ride — because that is when both
    /// are known and neither can be recovered afterwards: the `.erg` may be gone or edited by the time the
    /// archive is opened. A ride with the flag and no prescription is a workout recorded before the app kept
    /// one, and it says so by having no marks.
    pub fn prescription(mut self, workout: Option<&crate::erg::ErgWorkout>) -> Self {
        self.prescription = workout.cloned();
        self
    }
}

/// A stable id for a route: an FNV-1a hash of the profile's rounded
/// `(distance, elevation)` shape, so two files of the same route get the same id
/// regardless of formatting or file name. (Not `DefaultHasher` — that is not
/// guaranteed stable across Rust releases, and this id outlives the session.)
pub fn route_id(profile: &ElevationProfile) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for sample in &profile.samples {
        let entry = format!("{:.2}:{:.2};", sample.distance_m, sample.elevation_m);
        for byte in entry.as_bytes() {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// What a ride came to — the numbers a rider looks for when it is over.
///
/// Averages are over the samples that **carry** the value: a ride without a
/// chest strap must not have its power average dragged down by a heart rate of
/// zero, and an interval at 300 W must not be averaged away by coasting. Maxima
/// come from the same subset, so "max 0 W" can never mean "no power reported".
///
/// A **paused** sample is not part of the ride at all. Standing at the start line
/// with nobody on the pedals writes a zero every second, and those zeros are not a
/// ride that was ridden gently: counted, they turned a real 152 W into "avg 143 W"
/// (and an older ride's 151 W into 136 W). Paused samples are therefore left out of
/// the averages, the maxima and the count — and out of the TCX
/// ([`crate::record::tcx`]), so that the file Strava gets says the same thing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RideSummary {
    pub samples: usize,
    pub avg_power_w: Option<f64>,
    pub max_power_w: Option<i16>,
    pub avg_cadence_rpm: Option<f64>,
    pub avg_heart_rate_bpm: Option<f64>,
    pub max_heart_rate_bpm: Option<u16>,
    /// Metres climbed: the integral of the *positive* route gradient over the
    /// recorded distance. Taken from the gradient rather than from elevation
    /// differences because GPS height wobbles by metres — summing those deltas
    /// invents climbs that were never ridden — and the route's own gradient is
    /// independent of the difficulty scaling.
    pub ascent_m: f64,
}

impl RideSummary {
    /// Fold the recorded samples into the summary.
    ///
    /// Paused samples are skipped: see the note on the struct.
    pub fn from_samples(samples: &[Sample]) -> Self {
        let mut summary = Self::default();
        let mut power_sum = 0.0;
        let mut power_count = 0usize;
        let mut cadence_sum = 0.0;
        let mut cadence_count = 0usize;
        let mut hr_sum = 0.0;
        let mut hr_count = 0usize;
        let mut previous: Option<&Sample> = None;
        for sample in samples.iter().filter(|sample| !sample.paused) {
            summary.samples += 1;
            if let Some(power) = sample.power_w {
                power_sum += power as f64;
                power_count += 1;
                summary.max_power_w = Some(summary.max_power_w.map_or(power, |max| max.max(power)));
            }
            if let Some(cadence) = sample.cadence_rpm {
                cadence_sum += cadence;
                cadence_count += 1;
            }
            if let Some(hr) = sample.heart_rate_bpm {
                hr_sum += hr as f64;
                hr_count += 1;
                summary.max_heart_rate_bpm =
                    Some(summary.max_heart_rate_bpm.map_or(hr, |max| max.max(hr)));
            }
            if let Some(previous) = previous {
                let step_m = (sample.distance_m - previous.distance_m).max(0.0);
                if sample.gradient_real_pct > 0.0 {
                    summary.ascent_m += step_m * sample.gradient_real_pct / 100.0;
                }
            }
            previous = Some(sample);
        }
        if power_count > 0 {
            summary.avg_power_w = Some(power_sum / power_count as f64);
        }
        if cadence_count > 0 {
            summary.avg_cadence_rpm = Some(cadence_sum / cadence_count as f64);
        }
        if hr_count > 0 {
            summary.avg_heart_rate_bpm = Some(hr_sum / hr_count as f64);
        }
        summary
    }
}

/// The recorder.
pub struct Recorder {
    dir: PathBuf,
    stem: String,
    bin_size_m: f64,
    journal_path: PathBuf,
    journal: BufWriter<File>,
    samples: Vec<Sample>,
    meta: RideMeta,
}

impl Recorder {
    /// Start a recording in `dir`. The journal file is created immediately.
    pub fn create(dir: &Path, meta: RideMeta, bin_size_m: f64) -> Result<Self> {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("cannot create data directory {}", dir.display()))?;
        let stem = format!("ride-{}", meta.started_at_unix as i64);
        let journal_path = dir.join(format!("{stem}.jsonl"));
        let journal = BufWriter::new(
            File::create(&journal_path)
                .with_context(|| format!("cannot create journal {}", journal_path.display()))?,
        );
        Ok(Self {
            dir: dir.to_path_buf(),
            stem,
            bin_size_m,
            journal_path,
            journal,
            samples: Vec::new(),
            meta,
        })
    }

    pub fn journal_path(&self) -> &Path {
        &self.journal_path
    }

    /// Append a sample to the journal and flush it — the crash-safe part.
    pub fn record(&mut self, sample: Sample) -> Result<()> {
        serde_json::to_writer(&mut self.journal, &sample).context("serialising a sample")?;
        self.journal.write_all(b"\n")?;
        self.journal.flush()?;
        self.samples.push(sample);
        Ok(())
    }

    /// What this recording says about the ride: the route's id and name, what it was ridden with, and the two
    /// flags the archive needs — `simulated` (the app drove it) and `workout` (an `.erg` prescription rather
    /// than a road). Readable while the ride runs, because those flags are decided at the start and a screen
    /// may legitimately want to say so before the end.
    pub fn meta(&self) -> &RideMeta {
        &self.meta
    }

    /// The samples recorded so far, in order.
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    /// Finish: compute the splits, write the TCX and the sidecar.
    pub fn finalize(mut self) -> Result<Finalized> {
        if let Some(last) = self.samples.last() {
            self.meta.distance_m = last.distance_m;
            self.meta.duration_s = last.elapsed_s;
        }
        self.meta.bins =
            BinSplits::from_samples(&self.samples, self.meta.total_distance_m, self.bin_size_m);
        self.meta.summary = RideSummary::from_samples(&self.samples);

        let tcx_path = self.dir.join(format!("{}.tcx", self.stem));
        std::fs::write(&tcx_path, tcx::write(&self.samples, &self.meta))
            .with_context(|| format!("cannot write {}", tcx_path.display()))?;

        let sidecar_path = self.dir.join(format!("{}.meta.json", self.stem));
        let json = serde_json::to_string_pretty(&self.meta).context("serialising the sidecar")?;
        std::fs::write(&sidecar_path, json)
            .with_context(|| format!("cannot write {}", sidecar_path.display()))?;

        Ok(Finalized {
            tcx: tcx_path,
            sidecar: sidecar_path,
            journal: self.journal_path.clone(),
            meta: self.meta,
        })
    }
}

/// Read a ride's journal back — the samples the recorder wrote, one JSON object per line.
///
/// The journal **is** the ride (the TCX and the sidecar are derived from it), which is why a ride's card
/// takes its profile from here and not from the sidecar: the sidecar carries the numbers, the journal
/// carries the shape. A blank line is skipped rather than refused — an interrupted write can leave one, and
/// the samples after it are still the truth.
pub fn read_journal(path: &Path) -> Result<Vec<Sample>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read the ride journal {}", path.display()))?;
    let mut samples = Vec::new();
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let sample: Sample = serde_json::from_str(line)
            .with_context(|| format!("{}: line {}", path.display(), number + 1))?;
        samples.push(sample);
    }
    Ok(samples)
}

/// What re-deriving a ride from its journal changed.
#[derive(Debug)]
pub struct Rewritten {
    /// The ride's stem (`ride-1795893187`), for the log.
    pub stem: String,
    /// The sidecar as it now stands.
    pub meta: RideMeta,
    /// The summary as it stood before, for the report.
    pub before: RideSummary,
    /// Whether the TCX was written again — `false` means it already said this.
    pub tcx_written: bool,
    /// The same for the sidecar.
    pub sidecar_written: bool,
}

impl Rewritten {
    /// Whether anything was written at all: a ride that already agrees with its
    /// journal is left alone, file and timestamp.
    pub fn changed(&self) -> bool {
        self.tcx_written || self.sidecar_written
    }
}

/// Work a finished ride out again from its journal, and write the TCX and the
/// sidecar over themselves when they no longer say what the samples say.
///
/// The journal **is** the ride: the two files next to it are derived from it
/// ([`Recorder::finalize`]), so a change in how they are derived — the paused
/// samples that used to drag a 152 W ride down to "avg 143 W", say — can be
/// applied to the archive from what is still on disk. What is a **measurement**
/// is worked out again (distance, duration, the summary, the bin splits); what was
/// a decision is kept as it was, because it cannot be derived: the route and its
/// name, the difficulty, the workout prescription, the Strava marker, the record
/// flags.
///
/// Two guards, both about not losing a ride to a tidy-up: a journal that is not
/// there or holds no samples is an **error**, not an empty ride — a sidecar whose
/// samples are gone is worth more than a sidecar that says 0 km — and a file that
/// already says the right thing is not rewritten, so the timestamps of an
/// untouched archive stay as they were.
pub fn rewrite_from_journal(journal: &Path, meta: &RideMeta) -> Result<Rewritten> {
    let samples = read_journal(journal)?;
    if samples.is_empty() {
        bail!(
            "{} holds no samples - nothing to re-derive this ride from",
            journal.display()
        );
    }
    let mut meta = meta.clone();
    if let Some(last) = samples.last() {
        meta.distance_m = last.distance_m;
        meta.duration_s = last.elapsed_s;
    }
    // The raster the ride was written with, not the one the config names today:
    // the bin splits are compared across rides, and a ride cannot change its
    // raster afterwards.
    meta.bins = BinSplits::from_samples(&samples, meta.total_distance_m, meta.bins.size_m);
    let before = meta.summary.clone();
    meta.summary = RideSummary::from_samples(&samples);

    let stem = journal
        .file_stem()
        .and_then(|stem| stem.to_str())
        .with_context(|| format!("not a ride journal: {}", journal.display()))?
        .to_string();
    let dir = journal.parent().unwrap_or(Path::new("."));

    let tcx_path = dir.join(format!("{stem}.tcx"));
    let tcx_text = tcx::write(&samples, &meta);
    let tcx_written = write_if_changed(&tcx_path, tcx_text.as_bytes())?;

    let sidecar_path = dir.join(format!("{stem}.meta.json"));
    let json = serde_json::to_string_pretty(&meta).context("serialising the sidecar")?;
    let sidecar_written = write_if_changed(&sidecar_path, json.as_bytes())?;

    Ok(Rewritten {
        stem,
        meta,
        before,
        tcx_written,
        sidecar_written,
    })
}

/// Write `bytes` to `path` unless the file already holds exactly them. Returns
/// whether it wrote — the answer a report needs, and the reason an unchanged ride
/// keeps its timestamp.
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool> {
    if std::fs::read(path).is_ok_and(|current| current == bytes) {
        return Ok(false);
    }
    std::fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(true)
}

/// Copy a finished ride — the TCX and its sidecar — into `dir`, and report where
/// the copies landed.
///
/// A **copy**, not a move: the ride in `rides/` is the history, and the export
/// exists for the programs that want a file somewhere else (Strava's web upload,
/// Garmin, a USB stick). Overwriting an earlier export of the same ride is
/// intended — the file name carries the ride's start time.
pub fn export(finished: &Finalized, dir: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("cannot create the export directory {}", dir.display()))?;
    let mut written = Vec::new();
    for source in [&finished.tcx, &finished.sidecar] {
        let name = source
            .file_name()
            .with_context(|| format!("{} has no file name", source.display()))?;
        let target = dir.join(name);
        std::fs::copy(source, &target)
            .with_context(|| format!("cannot copy {} to {}", source.display(), target.display()))?;
        written.push(target);
    }
    Ok(written)
}

/// Replay recorded input frames through the engine, recording a ride.
///
/// Deterministic: the only clock is the `t` in the frames. This is how the M0
/// recording drives the M2 engine without any hardware.
#[allow(clippy::too_many_arguments)]
pub fn replay(
    profile: ElevationProfile,
    ride_cfg: &RideConfig,
    resistance: Resistance,
    physics: Physics,
    record_gps: bool,
    bin_size_m: f64,
    route_name: Option<String>,
    started_at_unix: f64,
    frames: &[InputFrame],
    out_dir: &Path,
    // Whether these frames are the app's own invention (`--simulate`) rather than the rider's recorded
    // inputs replayed (`--replay`) — the flag travels into the sidecar and locks the ride out of Strava.
    simulated: bool,
) -> Result<Finalized> {
    let total_distance_m = profile.total_distance_m;
    let mut meta = RideMeta::new(
        route_id(&profile),
        route_name,
        started_at_unix,
        resistance.difficulty,
        record_gps,
        total_distance_m,
        bin_size_m,
    );
    if simulated {
        meta = meta.simulated();
    }
    let mut recorder = Recorder::create(out_dir, meta, bin_size_m)?;
    let mut engine = RideEngine::new(profile, ride_cfg, resistance, physics, record_gps);
    engine.start();

    let mut previous_t = 0.0;
    for frame in frames {
        let dt = (frame.t - previous_t).clamp(0.0, 1.0);
        previous_t = frame.t;
        let tick = engine.tick(dt, frame.inputs);
        if let Some(sample) = tick.sample {
            recorder.record(sample)?;
        }
    }
    // A final sample so the very last position is in the file even if the ride
    // ended between two 1 Hz ticks.
    if let Some(last) = frames.last() {
        let tick = engine.tick(0.5, last.inputs);
        if let Some(sample) = tick.sample {
            recorder.record(sample)?;
        }
    }
    recorder.finalize()
}

/// Synthesise 1 Hz input frames for a route at a constant speed — a ride with no
/// hardware, for a headless end-to-end run.
pub fn simulate_frames(profile: &ElevationProfile, speed_kmh: f64) -> Vec<InputFrame> {
    let speed = speed_kmh.max(1.0);
    let total = profile.total_distance_m;
    let seconds = (total / (speed / 3.6)).ceil().max(1.0) as usize;
    (1..=seconds)
        .map(|t| InputFrame {
            t: t as f64,
            inputs: crate::ride::Inputs {
                speed_kmh: speed,
                // No power: these frames say how fast the ride goes, not how hard — a demo would otherwise
                // be at the mercy of the physics, and its `--speed` flag would mean nothing.
                power_w: None,
                cadence_rpm: Some(85.0),
                heart_rate_bpm: Some(140),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ride's metadata starts as a placeholder: the numbers only exist once
    /// the samples do. Pinned because `finalize` overwrites them — and a wrong
    /// placeholder (an empty bin raster, say) would ship in every ride that
    /// never reaches the end of its route.
    #[test]
    fn a_started_ride_carries_the_route_and_placeholder_numbers() {
        let meta = RideMeta::new(
            "abc123".into(),
            Some("Vils".into()),
            1_700_000_000.0,
            0.5,
            true,
            5180.0,
            100.0,
        );
        assert_eq!(meta.route_id, "abc123");
        assert_eq!(meta.route_name.as_deref(), Some("Vils"));
        assert_eq!(meta.total_distance_m, 5180.0);
        assert_eq!(meta.distance_m, 0.0, "nothing ridden yet");
        assert_eq!(meta.duration_s, 0.0, "nothing ridden yet");
        assert_eq!(meta.difficulty, 0.5);
        assert_eq!(meta.bins.size_m, 100.0);
        assert_eq!(meta.bins.count, 1, "one open bin until the samples arrive");
        assert_eq!(meta.summary.samples, 0, "nothing ridden yet");
    }

    /// The mark travels in the sidecar — that file is what the next start reads — and a sidecar written
    /// before the field existed parses as a **ridden** ride, so a genuine old ride is never locked out of
    /// Strava by a default that went the wrong way.
    #[test]
    fn the_simulated_mark_survives_the_sidecar() {
        let ridden = RideMeta::new("id".into(), None, 0.0, 1.0, true, 100.0, 100.0);
        assert!(!ridden.simulated, "a ride a rider rode is not marked");

        let driven = ridden.clone().simulated();
        assert!(driven.simulated);
        assert_eq!(
            driven.route_id, ridden.route_id,
            "marking it changes nothing else about the ride"
        );

        let text = serde_json::to_string(&driven).expect("serialise the sidecar");
        let back: RideMeta = serde_json::from_str(&text).expect("parse it back");
        assert!(back.simulated, "the mark is in the file: {text}");

        let mut value: serde_json::Value = serde_json::from_str(&text).expect("as json");
        value
            .as_object_mut()
            .expect("a sidecar is an object")
            .remove("simulated");
        let older: RideMeta =
            serde_json::from_value(value).expect("a sidecar without the field still parses");
        assert!(
            !older.simulated,
            "a sidecar from before this existed is a ride somebody rode"
        );
    }

    fn sample(
        distance_m: f64,
        power_w: Option<i16>,
        gradient_real_pct: f64,
        heart_rate_bpm: Option<u16>,
    ) -> Sample {
        Sample {
            trainer_speed_kmh: 0.0,
            wall_s: distance_m / 10.0,
            elapsed_s: distance_m / 10.0,
            distance_m,
            lat: None,
            lon: None,
            elevation_m: None,
            gradient_real_pct,
            gradient_ridden_pct: gradient_real_pct,
            speed_kmh: 36.0,
            power_w,
            cadence_rpm: None,
            heart_rate_bpm,
            paused: false,
        }
    }

    /// The summary says what a rider reads: averages over the values that were
    /// there, maxima from the same ones, and metres climbed only where the road
    /// went up. A missing chest strap must not become "avg 0 bpm".
    #[test]
    fn a_summary_ignores_what_a_ride_did_not_report() {
        let samples = vec![
            sample(0.0, Some(100), 0.0, None),
            sample(10.0, Some(200), 5.0, Some(120)),
            sample(20.0, Some(300), -5.0, Some(150)),
            sample(30.0, None, 0.0, Some(150)),
        ];
        let summary = RideSummary::from_samples(&samples);
        assert_eq!(summary.samples, 4);
        assert_eq!(summary.avg_power_w, Some(200.0), "the gap is not a zero");
        assert_eq!(summary.max_power_w, Some(300));
        assert_eq!(summary.avg_heart_rate_bpm, Some(140.0));
        assert_eq!(summary.max_heart_rate_bpm, Some(150));
        assert_eq!(summary.avg_cadence_rpm, None, "nothing reported a cadence");
        assert!(
            (summary.ascent_m - 0.5).abs() < 1e-9,
            "10 m at 5 % up is 0.5 m, and the descent and the flat step add \
             nothing: ascent = {}",
            summary.ascent_m
        );

        let empty = RideSummary::from_samples(&[]);
        assert_eq!(empty.samples, 0);
        assert_eq!(empty.avg_power_w, None);
        assert_eq!(empty.ascent_m, 0.0);
    }

    /// Waiting at the start line is not riding. A paused sample carries a 0 W and a
    /// resting heart rate, and counting them turned a real 152 W ride into "avg
    /// 143 W" — and an older one's 151 W into 136 W.
    #[test]
    fn a_summary_leaves_the_pause_out() {
        let mut samples = vec![
            sample(0.0, Some(0), 0.0, Some(80)),
            sample(0.0, Some(0), 0.0, Some(82)),
            sample(10.0, Some(150), 0.0, Some(130)),
            sample(20.0, Some(150), 0.0, Some(132)),
        ];
        for sample in samples.iter_mut().take(2) {
            sample.paused = true;
        }
        let summary = RideSummary::from_samples(&samples);
        assert_eq!(
            summary.samples, 2,
            "the waiting seconds are not samples of a ride"
        );
        assert_eq!(
            summary.avg_power_w,
            Some(150.0),
            "the zeros are not pedalling"
        );
        assert_eq!(summary.avg_heart_rate_bpm, Some(131.0));
        assert_eq!(summary.max_heart_rate_bpm, Some(132));
    }

    /// A ride written before the pause was understood is brought up to date from its
    /// journal: the **measurements** are worked out again, and what was a decision —
    /// the route, the difficulty, the Strava marker — survives untouched. Run twice,
    /// the second run writes nothing: an archive that already agrees with its
    /// journals keeps its timestamps.
    #[test]
    fn a_ride_is_derived_again_from_its_journal() {
        let dir = std::env::temp_dir().join("rustbike-recompute");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let journal = dir.join("ride-1700000000.jsonl");

        // A minute of standing at the start line, then two minutes at 200 W.
        let mut samples = Vec::new();
        for second in 0..60 {
            let mut waiting = sample(0.0, Some(0), 0.0, Some(80));
            waiting.wall_s = second as f64;
            waiting.elapsed_s = 0.0;
            waiting.paused = true;
            samples.push(waiting);
        }
        for second in 0..120 {
            let mut riding = sample(second as f64 * 10.0, Some(200), 0.0, Some(150));
            riding.wall_s = 60.0 + second as f64;
            riding.elapsed_s = second as f64;
            riding.cadence_rpm = Some(90.0);
            samples.push(riding);
        }
        let mut text = String::new();
        for sample in &samples {
            text.push_str(&serde_json::to_string(sample).unwrap());
            text.push('\n');
        }
        std::fs::write(&journal, text).unwrap();

        // The sidecar as the old writer left it: the pause averaged in, and a Strava
        // marker that nothing in the journal could reproduce.
        let mut meta = RideMeta::new(
            "abc123".into(),
            Some("Vils".into()),
            1_700_000_000.0,
            0.5,
            true,
            1200.0,
            100.0,
        );
        meta.distance_m = 1190.0;
        meta.duration_s = 119.0;
        meta.summary = RideSummary {
            samples: 180,
            avg_power_w: Some(133.33),
            max_power_w: Some(200),
            avg_cadence_rpm: Some(90.0),
            avg_heart_rate_bpm: Some(126.67),
            max_heart_rate_bpm: Some(150),
            ascent_m: 0.0,
        };
        meta.strava = Some(StravaUpload {
            activity_id: Some(42),
            uploaded_at_unix: 1_700_000_100.0,
        });

        let done = rewrite_from_journal(&journal, &meta).expect("the journal is right there");
        assert!(done.changed(), "the old numbers are not the samples");
        assert_eq!(done.before.avg_power_w, Some(133.33), "what it said before");
        assert_eq!(
            done.meta.summary.avg_power_w,
            Some(200.0),
            "200 W is what was ridden"
        );
        assert_eq!(done.meta.summary.avg_heart_rate_bpm, Some(150.0));
        assert_eq!(
            done.meta.summary.samples, 120,
            "the standing minute is not a sample"
        );
        assert_eq!(
            done.meta.duration_s, 119.0,
            "the ride's clock, from the samples"
        );
        assert_eq!(done.meta.distance_m, 1190.0);
        assert_eq!(
            done.meta.route_id, "abc123",
            "a decision, not a measurement"
        );
        assert_eq!(done.meta.route_name.as_deref(), Some("Vils"));
        assert_eq!(done.meta.difficulty, 0.5);
        assert_eq!(
            done.meta.strava.as_ref().and_then(|up| up.activity_id),
            Some(42),
            "the ride is still on Strava"
        );

        // What landed on disk: the sidecar carries the new numbers, the TCX carries
        // the riding trackpoints and the ridden time.
        let sidecar: RideMeta = serde_json::from_str(
            &std::fs::read_to_string(dir.join("ride-1700000000.meta.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(sidecar.summary.avg_power_w, Some(200.0));
        let tcx = std::fs::read_to_string(dir.join("ride-1700000000.tcx")).unwrap();
        assert_eq!(tcx.matches("<Trackpoint>").count(), 120);
        assert!(
            tcx.contains("<TotalTimeSeconds>119</TotalTimeSeconds>"),
            "{tcx}"
        );

        // Second run: nothing to say, nothing written.
        let again = rewrite_from_journal(&journal, &sidecar).expect("again");
        assert!(
            !again.changed(),
            "a ride that agrees with its journal is left alone"
        );
        assert_eq!(again.meta.summary.avg_power_w, Some(200.0));

        // And a journal with no samples is refused rather than turned into an empty ride.
        let empty = dir.join("ride-1700000001.jsonl");
        std::fs::write(&empty, "\n").unwrap();
        assert!(rewrite_from_journal(&empty, &sidecar).is_err());
    }
}
