//! Bin splits: the per-distance raster of a ride, for the best-time comparison.
//!
//! A comparison must be **distance-based, not time-based** (a ride with a long
//! pause has to line up with one without). So each ride stores the cumulative
//! *moving* time at which every bin boundary was reached — a split time per bin.
//! Two rides on the same route can then be compared bin by bin, and the ride
//! with the smallest split at a given bin is ahead there.

use serde::{Deserialize, Serialize};

use crate::ride::Sample;

/// Split times over a fixed-distance raster.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BinSplits {
    pub size_m: f64,
    pub count: usize,
    /// Cumulative moving time in seconds when bin `i`'s start distance was
    /// reached; `None` for bins the ride never got to.
    pub split_s: Vec<Option<f64>>,
}

impl BinSplits {
    /// Build the splits from a recorded ride.
    pub fn from_samples(samples: &[Sample], total_distance_m: f64, size_m: f64) -> Self {
        let size = if size_m > 0.0 { size_m } else { 100.0 };
        let count = if total_distance_m > 0.0 {
            (total_distance_m / size).ceil() as usize
        } else {
            1
        }
        .max(1);
        let split_s = if samples.is_empty() {
            vec![None; count]
        } else {
            (0..count)
                .map(|i| {
                    if i == 0 {
                        // The ride starts at distance 0, moving time 0 — the
                        // first recorded sample is already a metre in.
                        Some(0.0)
                    } else {
                        elapsed_at(samples, i as f64 * size)
                    }
                })
                .collect()
        };
        Self {
            size_m: size,
            count,
            split_s,
        }
    }

    /// The moving time at which the ride finished (its last reached split).
    pub fn finish_s(&self) -> Option<f64> {
        self.split_s.iter().rev().flatten().copied().next()
    }

    /// The moving time spent between bin `i` and `i + 1`.
    pub fn bin_time_s(&self, i: usize) -> Option<f64> {
        let here = self.split_s.get(i).copied().flatten()?;
        let next = self.split_s.get(i + 1).copied().flatten()?;
        Some(next - here)
    }
}

/// The moving time (seconds) at which the ride first reached `distance_m`,
/// interpolated between the two bracketing samples. `None` past the end.
fn elapsed_at(samples: &[Sample], distance_m: f64) -> Option<f64> {
    let first = samples.first()?;
    if distance_m <= first.distance_m {
        return Some(first.elapsed_s);
    }
    for pair in samples.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b.distance_m >= distance_m {
            let span = b.distance_m - a.distance_m;
            let t = if span > 0.0 {
                (distance_m - a.distance_m) / span
            } else {
                0.0
            };
            return Some(a.elapsed_s + t * (b.elapsed_s - a.elapsed_s));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sample at a given distance with the given moving time.
    fn sample(distance_m: f64, elapsed_s: f64) -> Sample {
        Sample {
            trainer_speed_kmh: 0.0,
            wall_s: elapsed_s,
            elapsed_s,
            distance_m,
            lat: None,
            lon: None,
            elevation_m: None,
            gradient_real_pct: 0.0,
            gradient_ridden_pct: 0.0,
            speed_kmh: 25.0,
            power_w: None,
            cadence_rpm: None,
            heart_rate_bpm: None,
            paused: false,
        }
    }

    #[test]
    fn splits_are_the_time_at_each_bin() {
        // 20 m/s (72 km/h for the maths), samples every 20 m -> 1 s apart.
        let samples: Vec<Sample> = (0..=10)
            .map(|i| sample(i as f64 * 20.0, i as f64))
            .collect();
        let splits = BinSplits::from_samples(&samples, 200.0, 100.0);
        assert_eq!(splits.count, 2);
        assert_eq!(splits.split_s[0], Some(0.0));
        // 100 m at 20 m/s -> 5 s.
        assert!((splits.split_s[1].unwrap() - 5.0).abs() < 1e-9);
        assert_eq!(splits.finish_s(), Some(5.0));
    }

    #[test]
    fn a_pause_does_not_move_the_splits() {
        // Two rides cover the same 200 m; the second stands still for 60 s at
        // 100 m. The splits are *moving* time, so the pause must not shift them
        // — that is what makes the comparison distance- and not time-based.
        let fast: Vec<Sample> = (0..=10)
            .map(|i| sample(i as f64 * 20.0, i as f64))
            .collect();
        let mut slow = Vec::new();
        for i in 0..=5 {
            slow.push(sample(i as f64 * 20.0, i as f64)); // 0..100 m, 0..5 s
        }
        // Stand still at 100 m: wall time jumps by 60 s, moving time does not.
        slow.push(Sample {
            wall_s: 65.0,
            paused: true,
            ..sample(100.0, 5.0)
        });
        for i in 6..=10 {
            // Moving time continues 6..10 s, wall time is 60 s behind.
            slow.push(Sample {
                wall_s: 60.0 + i as f64,
                ..sample(i as f64 * 20.0, i as f64)
            });
        }
        let fast_splits = BinSplits::from_samples(&fast, 200.0, 100.0);
        let slow_splits = BinSplits::from_samples(&slow, 200.0, 100.0);
        assert_eq!(fast_splits.split_s[0], slow_splits.split_s[0]);
        assert!(
            (fast_splits.split_s[1].unwrap() - slow_splits.split_s[1].unwrap()).abs() < 1e-9,
            "fast {:?} slow {:?}",
            fast_splits.split_s,
            slow_splits.split_s
        );
    }

    #[test]
    fn unreached_bins_are_none() {
        let samples = vec![sample(0.0, 0.0), sample(50.0, 2.0)];
        let splits = BinSplits::from_samples(&samples, 500.0, 100.0);
        assert_eq!(splits.count, 5);
        assert_eq!(splits.split_s[0], Some(0.0));
        assert_eq!(splits.split_s[1], None);
        assert_eq!(splits.finish_s(), Some(0.0));
    }

    #[test]
    fn an_empty_ride_has_one_bin_and_no_finish() {
        let splits = BinSplits::from_samples(&[], 200.0, 100.0);
        assert_eq!(splits.count, 2);
        assert_eq!(splits.finish_s(), None);
    }
}
