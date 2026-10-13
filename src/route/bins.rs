//! The distance raster used to compare rides on the same route.
//!
//! A comparison against a personal best must be **distance-based, not
//! time-based**: two rides on the same route with a long pause in one of them
//! have to line up at the same places. So the route is cut into fixed-distance
//! bins (100 m by default) and every recorded sample is filed into the bin its
//! travelled distance falls into. This module is only the raster itself — the
//! recorder (M2) writes the per-bin values, and the UI (M3) reads them.

use serde::{Deserialize, Serialize};

/// A fixed-width distance raster over a route.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistanceBins {
    pub bin_size_m: f64,
    pub count: usize,
}

impl DistanceBins {
    /// Cover `total_m` with bins of `bin_size_m`. Always at least one bin, even
    /// for an empty route, so callers never have to special-case zero.
    pub fn new(total_m: f64, bin_size_m: f64) -> Self {
        let size = if bin_size_m > 0.0 { bin_size_m } else { 100.0 };
        let count = if total_m > 0.0 {
            (total_m / size).ceil() as usize
        } else {
            1
        };
        Self {
            bin_size_m: size,
            count: count.max(1),
        }
    }

    /// The bin a travelled distance falls into, clamped to the raster. A
    /// distance at the very end lands in the last bin, never one past it.
    pub fn index_of(&self, distance_m: f64) -> usize {
        if distance_m <= 0.0 {
            return 0;
        }
        let idx = (distance_m / self.bin_size_m).floor() as usize;
        idx.min(self.count - 1)
    }

    /// Distance at the start of a bin.
    pub fn start_m(&self, index: usize) -> f64 {
        index.min(self.count) as f64 * self.bin_size_m
    }

    /// Distance at the centre of a bin — the point a comparison reads.
    pub fn center_m(&self, index: usize) -> f64 {
        self.start_m(index) + self.bin_size_m / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bins_cover_the_route() {
        // 250 m at 100 m per bin -> 3 bins (0..100, 100..200, 200..250).
        let bins = DistanceBins::new(250.0, 100.0);
        assert_eq!(bins.count, 3);
        assert_eq!(bins.index_of(0.0), 0);
        assert_eq!(bins.index_of(99.9), 0);
        assert_eq!(bins.index_of(100.0), 1);
        assert_eq!(bins.index_of(199.9), 1);
        assert_eq!(bins.index_of(200.0), 2);
    }

    #[test]
    fn the_end_is_clamped_into_the_last_bin() {
        // Exactly at the total distance the index must not run past the raster.
        let bins = DistanceBins::new(200.0, 100.0);
        assert_eq!(bins.count, 2);
        assert_eq!(bins.index_of(200.0), 1);
        assert_eq!(bins.index_of(5000.0), 1);
        assert_eq!(bins.index_of(-3.0), 0);
    }

    #[test]
    fn an_empty_route_still_has_one_bin() {
        let bins = DistanceBins::new(0.0, 100.0);
        assert_eq!(bins.count, 1);
        assert_eq!(bins.index_of(0.0), 0);
    }

    #[test]
    fn a_broken_bin_size_falls_back_to_100() {
        let bins = DistanceBins::new(500.0, 0.0);
        assert_eq!(bins.bin_size_m, 100.0);
        assert_eq!(bins.count, 5);
    }

    #[test]
    fn centers_sit_half_a_bin_in() {
        let bins = DistanceBins::new(1000.0, 100.0);
        assert_eq!(bins.start_m(0), 0.0);
        assert_eq!(bins.center_m(0), 50.0);
        assert_eq!(bins.center_m(3), 350.0);
    }
}
