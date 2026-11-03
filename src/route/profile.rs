//! Elevation profile of a route: smoothed elevation and gradient along the
//! track, plus the summary figures.
//!
//! Raw GPS elevation jitters by several metres, so the elevation is **smoothed
//! over a distance window**, and the **gradient is computed over a distance
//! window** as well (not point-to-point) — otherwise a single noisy sample
//! produces a 20 % ramp out of nowhere. Everything here is pure; the drawing
//! lives in the UI layer (M3).

use crate::config::Profile;
use crate::geo::{LatLon, bearing_deg, haversine_m};
use crate::route::{Route, WalkedPoint};

/// One point of the finished profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileSample {
    /// Distance travelled from the start of the route, in metres.
    pub distance_m: f64,
    /// Smoothed elevation in metres.
    pub elevation_m: f64,
    /// Gradient over the configured window, in percent (positive = uphill).
    pub gradient_pct: f64,
    /// Which track segment this sample belongs to; the profile must not be
    /// drawn continuously across a segment break.
    pub segment: usize,
    /// Where on the map this sample sits. Keeps the profile and the map marker
    /// on one source of truth instead of a second lookup into the route.
    pub latlon: LatLon,
    /// Seconds since the start of the ride, when the file carried timestamps.
    pub elapsed_s: Option<f64>,
}

/// A reading from the profile at a travelled distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileReading {
    pub distance_m: f64,
    pub elevation_m: f64,
    pub gradient_pct: f64,
    pub segment: usize,
    pub latlon: LatLon,
}

/// The finished profile plus its summary figures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElevationProfile {
    pub samples: Vec<ProfileSample>,
    pub total_distance_m: f64,
    pub min_elevation_m: Option<f64>,
    pub max_elevation_m: Option<f64>,
    /// Climbed metres (sum of the positive deltas above the noise threshold).
    pub ascent_m: f64,
    /// Descended metres.
    pub descent_m: f64,
    /// The steepest gradient found, in percent.
    pub max_gradient_pct: f64,
    /// Whether the route carried timestamps (the ride simulation needs them).
    pub timed: bool,
}

impl ElevationProfile {
    pub fn is_empty(&self) -> bool {
        self.samples.len() < 2
    }

    /// Build the profile from a route.
    ///
    /// Points without elevation are skipped (they carry no height information)
    /// while still contributing to the distance, so the horizontal axis stays
    /// correct. Routes without any elevation yield an empty profile.
    pub fn from_route(route: &Route, cfg: &Profile) -> Self {
        /// One sample-worthy point of the route, before smoothing.
        struct Raw {
            distance_m: f64,
            elevation_m: f64,
            latlon: LatLon,
            segment: usize,
            time_s: Option<f64>,
        }

        // 1) walk the route once. The ride simulation walks it through the same
        //    helper, so both agree on where a point sits.
        let walked: Vec<WalkedPoint> = route.walk().collect();
        let total_distance_m = walked.last().map(|p| p.distance_m).unwrap_or(0.0);
        let raw: Vec<Raw> = walked
            .iter()
            .filter_map(|p| {
                p.ele.map(|elevation_m| Raw {
                    distance_m: p.distance_m,
                    elevation_m,
                    latlon: p.latlon,
                    segment: p.segment,
                    time_s: p.time,
                })
            })
            .collect();
        if raw.len() < 2 {
            return Self::default();
        }

        // A ride can only be simulated along real timestamps when *every*
        // sample has one; mixing measured and guessed times would be worse than
        // falling back to a single cruise speed, so that decision is made here
        // once and handed to the samples.
        let t0 = raw.first().and_then(|r| r.time_s).unwrap_or(0.0);
        let timed = raw.first().is_some_and(|r| r.time_s.is_some())
            && raw.iter().all(|r| r.time_s.is_some());

        // 2) smooth the elevation over a distance window
        let distances: Vec<f64> = raw.iter().map(|r| r.distance_m).collect();
        let elevations: Vec<f64> = raw.iter().map(|r| r.elevation_m).collect();
        let segments: Vec<usize> = raw.iter().map(|r| r.segment).collect();
        // A median pass first: a moving average cannot remove a **single** outlier, it spreads it over the
        // whole window, and at the first sample there is nothing in front of it to average against. The
        // Falkenstein export starts 114 m too high (966 m, then 852 m), and the app took that literally — it
        // ramped the sent gradient towards −45 % and the physics, told a 19 % descent, ran the bike to its
        // 55 km/h cap on flat ground for the first half minute (measured on the rider's own ride,
        // 2026-11-03). One median over the same window drops a lone spike wherever it sits.
        let flattened = median(&distances, &elevations, &segments, cfg.smoothing_m);
        let smoothed = smooth(&distances, &flattened, &segments, cfg.smoothing_m);

        // 3) gradient over a distance window, from the smoothed elevations
        let gradients = gradient(&distances, &smoothed, &segments, cfg.gradient_window_m);

        let samples: Vec<ProfileSample> = (0..raw.len())
            .map(|i| ProfileSample {
                distance_m: raw[i].distance_m,
                elevation_m: smoothed[i],
                gradient_pct: gradients[i],
                segment: raw[i].segment,
                latlon: raw[i].latlon,
                elapsed_s: if timed {
                    raw[i].time_s.map(|t| t - t0)
                } else {
                    None
                },
            })
            .collect();

        // 4) summary figures
        let min_elevation_m = smoothed.iter().copied().reduce(f64::min);
        let max_elevation_m = smoothed.iter().copied().reduce(f64::max);
        let (ascent_m, descent_m) = climb_and_descent(&samples, cfg.min_climb_m);
        let max_gradient_pct = gradients.iter().copied().fold(f64::NEG_INFINITY, f64::max);

        Self {
            total_distance_m,
            min_elevation_m,
            max_elevation_m,
            ascent_m,
            descent_m,
            max_gradient_pct: if max_gradient_pct.is_finite() {
                max_gradient_pct
            } else {
                0.0
            },
            timed,
            samples,
        }
    }

    /// Interpolated reading at a travelled distance.
    ///
    /// Used by the per-pixel drawing, the hover readout **and the map marker**,
    /// so the number shown, the pixel drawn and the marker placed all come from
    /// the same function.
    pub fn at_distance(&self, distance_m: f64) -> Option<ProfileReading> {
        if self.samples.is_empty() {
            return None;
        }
        let first = self.samples[0];
        let last = *self.samples.last()?;
        if distance_m <= first.distance_m {
            return Some(reading_of(&first, first.distance_m));
        }
        if distance_m >= last.distance_m {
            return Some(reading_of(&last, last.distance_m));
        }
        // Distance is monotonic, so a binary search finds the bracketing pair.
        let hi = self.samples.partition_point(|s| s.distance_m <= distance_m);
        let a = self.samples[hi - 1];
        let b = self.samples[hi];
        if a.segment != b.segment {
            // Inside a break: report the left sample rather than inventing a line.
            return Some(reading_of(&a, a.distance_m));
        }
        let span = b.distance_m - a.distance_m;
        let t = if span > 0.0 {
            (distance_m - a.distance_m) / span
        } else {
            0.0
        };
        Some(ProfileReading {
            distance_m,
            elevation_m: a.elevation_m + t * (b.elevation_m - a.elevation_m),
            gradient_pct: a.gradient_pct + t * (b.gradient_pct - a.gradient_pct),
            segment: a.segment,
            // Straight lerp between two samples ~metres apart: at marker scale
            // the difference to a geodesic is far below a pixel.
            latlon: LatLon::new(
                a.latlon.lat + t * (b.latlon.lat - a.latlon.lat),
                a.latlon.lon + t * (b.latlon.lon - a.latlon.lon),
            ),
        })
    }

    /// Direction of travel at a travelled distance, in degrees clockwise from
    /// north (`0` = north, `90` = east).
    ///
    /// Measured over `window_m` of track, not between two raw samples: on a 1 Hz
    /// recording the point-to-point course of two samples a few metres apart is
    /// mostly GPS noise and would make the arrow twitch.
    ///
    /// Returns `None` when there is no usable direction (empty profile, standing
    /// still, or a single-sample segment).
    pub fn heading_at(&self, distance_m: f64, window_m: f64) -> Option<f64> {
        let window = window_m.max(1.0);
        let half = window / 2.0;
        // Prefer a centred window. Near a segment break the centred window would
        // straddle the gap (and the course across a gap is meaningless), so fall
        // back to a window that lies entirely inside one segment.
        for (before, after) in [
            (distance_m - half, distance_m + half),
            (distance_m, distance_m + window),
            (distance_m - window, distance_m),
        ] {
            let a = self.at_distance(before)?;
            let b = self.at_distance(after)?;
            if a.segment != b.segment {
                continue;
            }
            if haversine_m(a.latlon, b.latlon) < 0.5 {
                continue;
            }
            return Some(bearing_deg(a.latlon, b.latlon));
        }
        None
    }
}

/// A reading that sits exactly on a sample.
fn reading_of(sample: &ProfileSample, distance_m: f64) -> ProfileReading {
    ProfileReading {
        distance_m,
        elevation_m: sample.elevation_m,
        gradient_pct: sample.gradient_pct,
        segment: sample.segment,
        latlon: sample.latlon,
    }
}

/// Climbed and descended metres, summable per segment.
///
/// A delta only counts once the elevation has moved `threshold` metres away
/// from the last extreme (a hysteresis). Summing raw positive deltas would be
/// wrong in both directions: with a per-step threshold a steady 8 % ramp on
/// 10 m spacing (0.8 m per step) would count as *nothing*, and without any
/// threshold the few metres of GPS noise would add up to hundreds of fake
/// climbing metres over a long track.
///
/// Segments are handled separately — the jump between two segments never
/// happened on the road.
fn climb_and_descent(samples: &[ProfileSample], threshold: f64) -> (f64, f64) {
    let mut ascent = 0.0;
    let mut descent = 0.0;
    let mut start = 0;
    while start < samples.len() {
        let segment = samples[start].segment;
        let end = start + samples[start..].partition_point(|s| s.segment == segment);
        let part = &samples[start..end];
        if let Some(first) = part.first() {
            let mut low = first.elevation_m;
            let mut high = first.elevation_m;
            for sample in part {
                let ele = sample.elevation_m;
                if ele - low >= threshold {
                    ascent += ele - low;
                    low = ele;
                } else if ele < low {
                    low = ele;
                }
                if high - ele >= threshold {
                    descent += high - ele;
                    high = ele;
                } else if ele > high {
                    high = ele;
                }
            }
        }
        start = end;
    }
    (ascent, descent)
}

/// First and last index of the run each sample belongs to.
///
/// The smoothing and gradient windows must stay inside one segment: a break
/// between two segments is a hole in the data, and letting the window reach
/// across it turns the jump into a very steep ramp — and into hundreds of
/// climbed metres that nobody rode.
fn segment_group_bounds(segments: &[usize]) -> (Vec<usize>, Vec<usize>) {
    let n = segments.len();
    let mut start = vec![0usize; n];
    let mut end = vec![n; n];
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j < n && segments[j] == segments[i] {
            j += 1;
        }
        for k in i..j {
            start[k] = i;
            end[k] = j;
        }
        i = j;
    }
    (start, end)
}

/// Moving average of `values` over a ±`window_m / 2` distance window, never
/// across a segment break.
fn smooth(distances: &[f64], values: &[f64], segments: &[usize], window_m: f64) -> Vec<f64> {
    let half = (window_m.max(0.0)) / 2.0;
    let (group_start, group_end) = segment_group_bounds(segments);
    (0..values.len())
        .map(|i| {
            let center = distances[i];
            let lo = distances
                .partition_point(|d| *d < center - half)
                .max(group_start[i]);
            let hi = distances
                .partition_point(|d| *d <= center + half)
                .min(group_end[i]);
            if hi <= lo {
                return values[i];
            }
            let sum: f64 = values[lo..hi].iter().sum();
            sum / (hi - lo) as f64
        })
        .collect()
}

/// Median of `values` over a ±`window_m / 2` distance window, never across a segment break.
///
/// The pre-pass in front of [`smooth`]: a mean is dragged by one bad sample, a median is not. The window is
/// the same one, so a route with no spikes loses nothing but a little jitter.
fn median(distances: &[f64], values: &[f64], segments: &[usize], window_m: f64) -> Vec<f64> {
    let half = (window_m.max(0.0)) / 2.0;
    let (group_start, group_end) = segment_group_bounds(segments);
    let mut window: Vec<f64> = Vec::new();
    (0..values.len())
        .map(|i| {
            let center = distances[i];
            let lo = distances
                .partition_point(|d| *d < center - half)
                .max(group_start[i]);
            let hi = distances
                .partition_point(|d| *d <= center + half)
                .min(group_end[i]);
            if hi <= lo {
                return values[i];
            }
            window.clear();
            window.extend_from_slice(&values[lo..hi]);
            window.sort_by(f64::total_cmp);
            let mid = window.len() / 2;
            if window.len() % 2 == 1 {
                window[mid]
            } else {
                0.5 * (window[mid - 1] + window[mid])
            }
        })
        .collect()
}

/// Gradient in percent over a ±`window_m / 2` distance window, never across a
/// segment break.
///
/// If the window contains no second sample (very coarsely recorded track), the
/// immediate neighbours are used instead of reporting a flat 0 %.
fn gradient(distances: &[f64], elevations: &[f64], segments: &[usize], window_m: f64) -> Vec<f64> {
    let half = (window_m.max(0.0)) / 2.0;
    let (group_start, group_end) = segment_group_bounds(segments);
    (0..elevations.len())
        .map(|i| {
            let center = distances[i];
            let low = distances
                .partition_point(|d| *d < center - half)
                .max(group_start[i]);
            let high = distances
                .partition_point(|d| *d <= center + half)
                .min(group_end[i])
                .saturating_sub(1);
            let (lo, hi) = if high <= low {
                (
                    i.saturating_sub(1).max(group_start[i]),
                    (i + 1).min(group_end[i].saturating_sub(1)),
                )
            } else {
                (low, high)
            };
            if hi <= lo {
                return 0.0;
            }
            let run = distances[hi] - distances[lo];
            if run <= 1e-6 {
                return 0.0;
            }
            (elevations[hi] - elevations[lo]) / run * 100.0
        })
        .collect()
}

/// Map a gradient to 0..1 "steepness": 0 = flat or downhill, 1 = at least
/// `steep_max_pct`. Used for the colour scale, kept pure so it is testable.
pub fn steepness(gradient_pct: f64, steep_max_pct: f64) -> f32 {
    if steep_max_pct <= 0.0 || gradient_pct <= 0.0 {
        return 0.0;
    }
    ((gradient_pct / steep_max_pct) as f32).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::Point;

    fn cfg() -> Profile {
        Profile::default()
    }

    /// A straight uphill ramp: `count` points, `step_m` apart, `slope_pct` climb.
    fn ramp(step_m: f64, slope_pct: f64, count: usize) -> Route {
        let points: Vec<Point> = (0..count)
            .map(|i| {
                let along = i as f64 * step_m;
                // 1 degree of latitude ≈ 111_195 m
                let lat = 48.0 + along / 111_195.0;
                Point {
                    latlon: LatLon::new(lat, 11.0),
                    ele: Some(500.0 + along * slope_pct / 100.0),
                    time: None,
                }
            })
            .collect();
        Route {
            name: Some("ramp".into()),
            segments: vec![points],
        }
    }

    #[test]
    fn flat_route_has_zero_gradient_and_no_climb() {
        let route = ramp(10.0, 0.0, 40);
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert!(!profile.is_empty());
        assert!(
            profile.ascent_m.abs() < 1e-6,
            "ascent = {}",
            profile.ascent_m
        );
        assert!(
            profile.max_gradient_pct.abs() < 1e-6,
            "max gradient = {}",
            profile.max_gradient_pct
        );
        assert_eq!(profile.min_elevation_m, profile.max_elevation_m);
    }

    #[test]
    fn a_ramp_reports_the_slope_it_was_built_with() {
        // 8 % over 800 m. The gradient window is smaller than the ramp, so the
        // measured slope must reproduce the constructed one closely.
        let route = ramp(10.0, 8.0, 80);
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert_eq!(profile.samples.len(), 80);
        assert!(
            (profile.max_gradient_pct - 8.0).abs() < 0.5,
            "max gradient = {}",
            profile.max_gradient_pct
        );
        // Climbed metres ≈ 8 % of ~790 m of track.
        assert!(
            (profile.ascent_m - 63.0).abs() < 5.0,
            "ascent = {}",
            profile.ascent_m
        );
        assert!(profile.descent_m.abs() < 1e-6);
    }

    #[test]
    fn a_downhill_is_not_counted_as_a_climb() {
        let route = ramp(10.0, -6.0, 60);
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert!(profile.max_gradient_pct < 0.0);
        assert_eq!(steepness(profile.max_gradient_pct, 12.0), 0.0);
        assert_eq!(steepness(-10.0, 12.0), 0.0);
    }

    #[test]
    fn smoothing_kills_a_single_spike() {
        // A realistic GPS artefact: one sample 8 m too high (typical barometric
        // noise is ±3–5 m). Without smoothing this is a 80 % ramp.
        let mut route = ramp(10.0, 0.0, 40);
        route.segments[0][20].ele = Some(508.0);
        let profile = ElevationProfile::from_route(&route, &cfg());
        // The spike must not survive as a steep gradient.
        assert!(
            profile.max_gradient_pct < 2.0,
            "max gradient = {} — smoothing did not work",
            profile.max_gradient_pct
        );
        assert!(profile.ascent_m < 10.0, "ascent = {}", profile.ascent_m);
    }

    /// The spike the moving average cannot kill: at the **first** sample there is nothing in front of it to
    /// average against, so a bad first elevation becomes a steep gradient *down* — the Falkenstein export
    /// starts 114 m too high, and the app took it literally: it ramped the sent gradient towards −45 % and the
    /// physics, told a 19 % descent, ran the bike to its 55 km/h cap on flat ground for the first half minute
    /// (measured on the rider's own ride, 2026-11-03).
    #[test]
    fn a_spike_at_the_very_start_does_not_become_a_descent() {
        let mut route = ramp(10.0, 0.0, 40);
        // Exactly the shape of that export: the first point 114 m too high.
        route.segments[0][0].ele = Some(614.0);
        let profile = ElevationProfile::from_route(&route, &cfg());
        let worst = profile
            .samples
            .iter()
            .map(|sample| sample.gradient_pct)
            .fold(0.0_f64, |acc, gradient| acc.max(gradient.abs()));
        assert!(
            worst < 5.0,
            "the first sample must not turn into a cliff: worst gradient {worst:.1} %"
        );
        assert!(
            (profile.samples[0].elevation_m - 500.0).abs() < 5.0,
            "and the elevation is the one its neighbours have: {}",
            profile.samples[0].elevation_m
        );
    }

    #[test]
    fn a_segment_break_is_not_counted_as_a_climb() {
        // Two segments, the second one 300 m higher: that increase is a jump in
        // the data, not something the rider climbed.
        let mut route = ramp(10.0, 0.0, 20);
        route.segments.push(
            route.segments[0]
                .iter()
                .map(|p| Point {
                    latlon: LatLon::new(p.latlon.lat + 0.01, p.latlon.lon),
                    ele: p.ele.map(|e| e + 300.0),
                    time: None,
                })
                .collect(),
        );
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert_eq!(profile.samples.len(), 40);
        assert!(
            profile.ascent_m.abs() < 1e-6,
            "ascent across a break = {} (should be 0)",
            profile.ascent_m
        );
        assert_eq!(profile.samples[19].segment, 0);
        assert_eq!(profile.samples[20].segment, 1);
    }

    #[test]
    fn points_without_elevation_are_skipped_but_still_count_for_distance() {
        let mut route = ramp(10.0, 5.0, 10);
        route.segments[0][5].ele = None;
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert_eq!(profile.samples.len(), 9);
        // Total distance still covers all 10 points (9 steps of 10 m).
        assert!(
            (profile.total_distance_m - 90.0).abs() < 1.0,
            "distance = {}",
            profile.total_distance_m
        );
    }

    #[test]
    fn a_route_without_elevation_yields_an_empty_profile() {
        let mut route = ramp(10.0, 5.0, 10);
        for p in &mut route.segments[0] {
            p.ele = None;
        }
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert!(profile.is_empty());
        assert_eq!(profile.min_elevation_m, None);
        assert_eq!(profile.at_distance(100.0), None);
    }

    #[test]
    fn a_break_does_not_fake_a_steep_ramp() {
        // Regression: the smoothing/gradient window used to reach across the
        // break, which turned the 300 m jump into a ramp out of nowhere.
        let mut route = ramp(10.0, 0.0, 20);
        route.segments.push(
            route.segments[0]
                .iter()
                .map(|p| Point {
                    latlon: LatLon::new(p.latlon.lat + 0.01, p.latlon.lon),
                    ele: p.ele.map(|e| e + 300.0),
                    time: None,
                })
                .collect(),
        );
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert!(
            profile.max_gradient_pct.abs() < 1e-6,
            "the break showed up as {} % gradient",
            profile.max_gradient_pct
        );
        let end_of_seg0 = profile.samples[19];
        let start_of_seg1 = profile.samples[20];
        assert_eq!(end_of_seg0.segment, 0);
        assert_eq!(start_of_seg1.segment, 1);
        assert_eq!(
            end_of_seg0.distance_m, start_of_seg1.distance_m,
            "the break must not contribute distance"
        );

        // Sweep across the boundary: the reading must never land *inside* the
        // gap between the two segments (that would put the map marker ~1.1 km
        // off the track, in the middle of nothing).
        let gap_low = end_of_seg0.latlon.lat;
        let gap_high = start_of_seg1.latlon.lat;
        assert!(gap_high > gap_low);
        for distance in [100.0, 150.0, 189.0, 190.0, 195.0, 200.0, 250.0] {
            let lat = profile.at_distance(distance).expect("sample").latlon.lat;
            assert!(
                lat <= gap_low + 1e-9 || lat >= gap_high - 1e-9,
                "position {lat} sits inside the gap ({gap_low}..{gap_high}) at {distance} m"
            );
        }
    }

    #[test]
    fn a_coarsely_recorded_track_still_reports_its_slope() {
        // 100 m between samples, 10 % climb: the default 100 m gradient window
        // contains no second sample, so the neighbour fallback has to kick in
        // instead of reporting a flat 0 %.
        let route = ramp(100.0, 10.0, 12);
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert!(
            (profile.max_gradient_pct - 10.0).abs() < 0.5,
            "max gradient = {}",
            profile.max_gradient_pct
        );
    }

    #[test]
    fn at_distance_interpolates_between_samples() {
        // 1100 m at a steady 10 %: every sample sits 10 m above the previous one.
        let route = ramp(100.0, 10.0, 12);
        let profile = ElevationProfile::from_route(&route, &cfg());
        // Halfway into the ramp, away from the clipped ends of the window.
        let reading = profile.at_distance(500.0).expect("sample");
        assert_eq!(reading.segment, 0);
        assert!(
            (reading.elevation_m - 550.0).abs() < 1.0,
            "ele = {}",
            reading.elevation_m
        );
        assert!(
            (reading.gradient_pct - 10.0).abs() < 0.5,
            "grad = {}",
            reading.gradient_pct
        );
        // Between two samples (50 m) the value must be interpolated, not stepped.
        let between = profile.at_distance(450.0).expect("sample");
        assert!(
            between.elevation_m > 540.0 && between.elevation_m < 560.0,
            "ele = {}",
            between.elevation_m
        );
        // Outside the range it clamps instead of panicking.
        assert!(profile.at_distance(-5.0).is_some());
        assert!(profile.at_distance(9999.0).is_some());
    }

    /// A track with a 90° corner: `north` samples heading north, then `east`
    /// samples heading east (10 m apart).
    fn corner(north: usize, east: usize) -> Route {
        let mut points: Vec<Point> = (0..north)
            .map(|i| {
                let along = i as f64 * 10.0;
                Point {
                    latlon: LatLon::new(48.0 + along / 111_195.0, 11.0),
                    ele: Some(500.0),
                    time: None,
                }
            })
            .collect();
        let edge = LatLon::new(48.0 + (north as f64 * 10.0) / 111_195.0, 11.0);
        points.extend((0..east).map(|i| {
            let along = i as f64 * 10.0;
            Point {
                latlon: LatLon::new(edge.lat, edge.lon + along / 74_000.0),
                ele: Some(500.0),
                time: None,
            }
        }));
        Route {
            name: Some("corner".into()),
            segments: vec![points],
        }
    }

    #[test]
    fn heading_follows_the_direction_of_travel() {
        // 400 m north, then 400 m east.
        let route = corner(40, 40);
        let profile = ElevationProfile::from_route(&route, &cfg());
        assert!((profile.total_distance_m - 790.0).abs() < 20.0);

        let north_leg = profile.heading_at(150.0, 30.0).expect("heading");
        assert!(
            north_leg < 1.0 || north_leg > 359.0,
            "the northern leg should read ≈0°, got {north_leg}"
        );
        let east_leg = profile.heading_at(650.0, 30.0).expect("heading");
        assert!(
            (east_leg - 90.0).abs() < 1.0,
            "the eastern leg should read ≈90°, got {east_leg}"
        );
        // At the corner itself it is something in between — the point is that it
        // is defined and inside the quadrant, not that it picks a side.
        let at_corner = profile.heading_at(395.0, 30.0).expect("heading");
        assert!(
            (0.0..90.0).contains(&at_corner),
            "at the corner the course should be between north and east, got {at_corner}"
        );
    }

    #[test]
    fn heading_is_none_without_a_usable_direction() {
        let empty = ElevationProfile::default();
        assert_eq!(empty.heading_at(10.0, 30.0), None);

        // A single-point segment has no direction at all.
        let route = Route {
            name: None,
            segments: vec![vec![Point {
                latlon: LatLon::new(48.0, 11.0),
                ele: Some(500.0),
                time: None,
            }]],
        };
        assert!(ElevationProfile::from_route(&route, &cfg()).is_empty());
    }

    #[test]
    fn a_break_does_not_produce_a_heading_across_the_gap() {
        // Regression guard: the fallback window must stay inside one segment.
        let mut route = ramp(10.0, 0.0, 20);
        route.segments.push(
            route.segments[0]
                .iter()
                .map(|p| Point {
                    latlon: LatLon::new(p.latlon.lat + 0.01, p.latlon.lon),
                    ele: p.ele.map(|e| e + 300.0),
                    time: None,
                })
                .collect(),
        );
        let profile = ElevationProfile::from_route(&route, &cfg());
        let at_boundary = profile.samples[19].distance_m;
        let heading = profile
            .heading_at(at_boundary, 30.0)
            .expect("a one-sided window inside a segment must still give a heading");
        assert!(
            heading < 1.0 || heading > 359.0,
            "heading at the break = {heading}"
        );
    }

    #[test]
    fn at_distance_also_interpolates_the_map_position() {
        let route = ramp(100.0, 10.0, 12);
        let profile = ElevationProfile::from_route(&route, &cfg());
        let first = profile.samples[0].latlon;
        let second = profile.samples[1].latlon;

        let middle = profile.at_distance(50.0).expect("sample").latlon;
        assert!(
            middle.lat > first.lat && middle.lat < second.lat,
            "not between the samples: {middle:?}"
        );
        assert!(
            (middle.lat - (first.lat + second.lat) / 2.0).abs() < 1e-9,
            "not halfway: {middle:?}"
        );

        let sample = profile.samples[3];
        let on_sample = profile.at_distance(sample.distance_m).expect("sample");
        assert!(
            (on_sample.latlon.lat - sample.latlon.lat).abs() < 1e-9,
            "{:?} != {:?}",
            on_sample.latlon,
            sample.latlon
        );

        assert_eq!(profile.at_distance(-10.0).expect("sample").latlon, first);
        assert_eq!(
            profile.at_distance(9999.0).expect("sample").latlon,
            profile.samples.last().expect("last").latlon
        );
    }

    #[test]
    fn steepness_is_clamped_and_zero_for_downhill() {
        assert_eq!(steepness(0.0, 12.0), 0.0);
        assert_eq!(steepness(-3.0, 12.0), 0.0);
        assert!((steepness(6.0, 12.0) - 0.5).abs() < 1e-6);
        assert_eq!(steepness(12.0, 12.0), 1.0);
        assert_eq!(steepness(40.0, 12.0), 1.0, "must not exceed 1");
        // A broken config must not divide by zero.
        assert_eq!(steepness(8.0, 0.0), 0.0);
    }
}
