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

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::Ride as RideConfig;
use crate::record::splits::BinSplits;
use crate::ride::{InputFrame, RideEngine, Sample};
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
        }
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

/// Replay recorded input frames through the engine, recording a ride.
///
/// Deterministic: the only clock is the `t` in the frames. This is how the M0
/// recording drives the M2 engine without any hardware.
#[allow(clippy::too_many_arguments)]
pub fn replay(
    profile: ElevationProfile,
    ride_cfg: &RideConfig,
    difficulty: f64,
    record_gps: bool,
    bin_size_m: f64,
    route_name: Option<String>,
    started_at_unix: f64,
    frames: &[InputFrame],
    out_dir: &Path,
) -> Result<Finalized> {
    let total_distance_m = profile.total_distance_m;
    let meta = RideMeta::new(
        route_id(&profile),
        route_name,
        started_at_unix,
        difficulty,
        record_gps,
        total_distance_m,
        bin_size_m,
    );
    let mut recorder = Recorder::create(out_dir, meta, bin_size_m)?;
    let mut engine = RideEngine::new(profile, ride_cfg, difficulty, record_gps);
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
                power_w: Some(200),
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
    }
}
