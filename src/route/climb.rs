//! The climb/summit list derived from the smoothed profile.
//!
//! The UI's climb countdown ("still N m and M height metres to the summit") is
//! pure display logic once the climbs are known, so they are computed here in
//! M1 and cached with the route profile. A climb is a run of track whose
//! smoothed gradient stays at or above a threshold (3 % by default); its summit
//! is the highest point of the run, and a brief dip below the threshold does not
//! end it (see [`crate::config::Profile::climb_end_gap_m`]).

use crate::config::Profile;
use crate::route::profile::ElevationProfile;

/// A detected climb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climb {
    /// Distance where the gradient first reaches the threshold.
    pub start_m: f64,
    /// Distance of the highest point of the climb.
    pub summit_m: f64,
    /// Distance where the climb effectively ends.
    pub end_m: f64,
    /// Length of the climb in metres.
    pub length_m: f64,
    /// Elevation gained from start to summit.
    pub gain_m: f64,
    /// Elevation at the summit.
    pub peak_elevation_m: f64,
    /// Average gradient over the climb, in percent.
    pub avg_gradient_pct: f64,
}

/// Progress towards a summit at a given position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClimbProgress {
    pub climb: Climb,
    /// Distance still to ride until the summit.
    pub remaining_m: f64,
    /// Height metres still to climb until the summit.
    pub remaining_gain_m: f64,
}

/// All climbs of a route, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClimbList {
    pub climbs: Vec<Climb>,
    pub threshold_pct: f64,
}

impl ClimbList {
    /// Detect the climbs from a finished profile.
    pub fn from_profile(profile: &ElevationProfile, cfg: &Profile) -> Self {
        Self {
            climbs: detect(profile, cfg),
            threshold_pct: cfg.climb_threshold_pct,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.climbs.is_empty()
    }

    /// The climb a position is currently on, or the next one ahead. A position
    /// past a climb's summit but still inside it is reported as *that* climb
    /// with a zero countdown, so the panel does not flicker to the next one.
    pub fn next_ahead(&self, distance_m: f64) -> Option<&Climb> {
        self.climbs.iter().find(|c| distance_m <= c.end_m)
    }

    /// Countdown to the next summit from a position, if any is ahead.
    ///
    /// Reads the current elevation from the profile so the remaining height is
    /// measured, not guessed.
    pub fn progress(&self, profile: &ElevationProfile, distance_m: f64) -> Option<ClimbProgress> {
        let climb = self.next_ahead(distance_m)?;
        let current_ele = profile.at_distance(distance_m)?.elevation_m;
        Some(ClimbProgress {
            climb: *climb,
            remaining_m: (climb.summit_m - distance_m).max(0.0),
            remaining_gain_m: (climb.peak_elevation_m - current_ele).max(0.0),
        })
    }
}

/// Walk the samples and cut out the climbs.
fn detect(profile: &ElevationProfile, cfg: &Profile) -> Vec<Climb> {
    let threshold = cfg.climb_threshold_pct;
    let min_gain = cfg.climb_min_gain_m;
    let end_gap = cfg.climb_end_gap_m;
    // A "climb" shorter than this is a ripple, not a climb.
    const MIN_CLIMB_LEN_M: f64 = 100.0;

    let samples = &profile.samples;
    let mut climbs = Vec::new();
    let mut i = 0;
    while i < samples.len() {
        if samples[i].gradient_pct < threshold {
            i += 1;
            continue;
        }
        // Start of a climb.
        let start_i = i;
        let segment = samples[start_i].segment;
        let mut peak_i = start_i;
        let mut last_above = start_i;
        let mut j = start_i + 1;
        while j < samples.len() && samples[j].segment == segment {
            if samples[j].elevation_m > samples[peak_i].elevation_m {
                peak_i = j;
            }
            if samples[j].gradient_pct >= threshold {
                last_above = j;
            } else if samples[j].distance_m - samples[last_above].distance_m > end_gap {
                break;
            }
            j += 1;
        }
        // The climb runs from the first above-threshold sample to the summit,
        // but never ends before the last sample still above the threshold.
        let summit_i = peak_i.max(last_above);
        let end_i = summit_i.min(samples.len() - 1);
        let start = samples[start_i];
        let summit = samples[summit_i];
        let length_m = summit.distance_m - start.distance_m;
        let gain_m = summit.elevation_m - start.elevation_m;
        if gain_m >= min_gain && length_m >= MIN_CLIMB_LEN_M {
            climbs.push(Climb {
                start_m: start.distance_m,
                summit_m: summit.distance_m,
                end_m: samples[end_i].distance_m,
                length_m,
                gain_m,
                peak_elevation_m: summit.elevation_m,
                avg_gradient_pct: if length_m > 0.0 {
                    gain_m / length_m * 100.0
                } else {
                    0.0
                },
            });
        }
        i = end_i + 1;
    }
    climbs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::LatLon;
    use crate::route::{Point, Route};

    fn cfg() -> Profile {
        Profile::default()
    }

    /// A route with a straight ramp: `flat` flat points, then `up` climbing at
    /// `slope_pct`, then `down` flat points, all `step_m` apart.
    fn hill(flat: usize, up: usize, down: usize, slope_pct: f64, step_m: f64) -> Route {
        let mut points: Vec<Point> = Vec::new();
        let mut ele = 500.0;
        let mut along = 0.0;
        for _ in 0..flat {
            points.push(point(along, ele));
            along += step_m;
        }
        for _ in 0..up {
            points.push(point(along, ele));
            ele += step_m * slope_pct / 100.0;
            along += step_m;
        }
        for _ in 0..down {
            points.push(point(along, ele));
            along += step_m;
        }
        Route {
            name: Some("hill".into()),
            segments: vec![points],
        }
    }

    fn point(along: f64, ele: f64) -> Point {
        Point {
            latlon: LatLon::new(48.0 + along / 111_195.0, 11.0),
            ele: Some(ele),
            time: None,
        }
    }

    fn profile_of(route: &Route) -> ElevationProfile {
        ElevationProfile::from_route(route, &cfg())
    }

    #[test]
    fn a_flat_route_has_no_climbs() {
        let route = hill(40, 0, 0, 0.0, 10.0);
        let list = ClimbList::from_profile(&profile_of(&route), &cfg());
        assert!(list.is_empty());
    }

    #[test]
    fn a_single_ramp_is_one_climb() {
        // 400 m flat, then 800 m at 8 %, then 400 m flat.
        let route = hill(40, 80, 40, 8.0, 10.0);
        let profile = profile_of(&route);
        let list = ClimbList::from_profile(&profile, &cfg());
        assert_eq!(list.climbs.len(), 1, "climbs = {:?}", list.climbs);
        let climb = list.climbs[0];
        // Start around 400 m (the ramp begins there).
        assert!(
            (climb.start_m - 400.0).abs() < 60.0,
            "start = {}",
            climb.start_m
        );
        // Summit near the top of the ramp (~1200 m).
        assert!(
            (climb.summit_m - 1200.0).abs() < 80.0,
            "summit = {}",
            climb.summit_m
        );
        // ~800 m at 8 % -> ~64 m gained.
        assert!((climb.gain_m - 64.0).abs() < 8.0, "gain = {}", climb.gain_m);
        assert!(
            (climb.avg_gradient_pct - 8.0).abs() < 1.0,
            "avg = {}",
            climb.avg_gradient_pct
        );
    }

    #[test]
    fn two_ramps_are_two_climbs() {
        let mut points: Vec<Point> = Vec::new();
        let mut ele = 500.0;
        let mut along = 0.0;
        // flat, ramp1, flat, ramp2, flat
        let legs: &[(usize, f64)] = &[(20, 0.0), (60, 8.0), (40, 0.0), (60, 7.0), (20, 0.0)];
        for &(n, slope) in legs {
            for _ in 0..n {
                points.push(point(along, ele));
                ele += 10.0 * slope / 100.0;
                along += 10.0;
            }
        }
        let route = Route {
            name: Some("two".into()),
            segments: vec![points],
        };
        let list = ClimbList::from_profile(&profile_of(&route), &cfg());
        assert_eq!(list.climbs.len(), 2, "climbs = {:?}", list.climbs);
        assert!(list.climbs[0].summit_m < list.climbs[1].summit_m);
    }

    #[test]
    fn a_brief_dip_does_not_split_a_climb() {
        // One sample dips below the threshold in the middle of the ramp; the
        // climb must survive as one.
        let route = hill(20, 80, 20, 8.0, 10.0);
        let mut profile = profile_of(&route);
        // Knock one middle sample's gradient below the threshold.
        let mid = profile.samples.len() / 2;
        profile.samples[mid].gradient_pct = 0.5;
        let list = ClimbList::from_profile(&profile, &cfg());
        assert_eq!(list.climbs.len(), 1, "climbs = {:?}", list.climbs);
    }

    #[test]
    fn progress_counts_down_to_the_summit() {
        let route = hill(40, 80, 40, 8.0, 10.0);
        let profile = profile_of(&route);
        let list = ClimbList::from_profile(&profile, &cfg());
        let climb = list.climbs[0];
        // Halfway up the ramp.
        let at = climb.start_m + (climb.summit_m - climb.start_m) / 2.0;
        let progress = list.progress(&profile, at).expect("in a climb");
        assert!(progress.remaining_m > 0.0);
        assert!(
            progress.remaining_m < climb.summit_m - climb.start_m,
            "remaining = {}",
            progress.remaining_m
        );
        // ~half the height left.
        assert!(
            (progress.remaining_gain_m - climb.gain_m / 2.0).abs() < 6.0,
            "remaining gain = {} of {}",
            progress.remaining_gain_m,
            climb.gain_m
        );
    }

    #[test]
    fn progress_is_none_past_the_last_climb() {
        let route = hill(40, 80, 200, 8.0, 10.0);
        let profile = profile_of(&route);
        let list = ClimbList::from_profile(&profile, &cfg());
        let end = profile.total_distance_m;
        assert!(list.progress(&profile, end).is_none());
    }

    #[test]
    fn a_gentle_grade_below_the_threshold_is_not_a_climb() {
        // 2 % is below the 3 % threshold.
        let route = hill(20, 100, 20, 2.0, 10.0);
        let list = ClimbList::from_profile(&profile_of(&route), &cfg());
        assert!(list.is_empty(), "climbs = {:?}", list.climbs);
    }
}
