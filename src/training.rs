//! Training profiles: routes that are not places but shapes.
//!
//! A profile is a list of stretches — this far, at this gradient — laid out along a straight line.
//! It gives a ride everything a route gives it: a distance, a gradient at every point, climbs to
//! announce, and a name for the history and the TCX file. What it does not give it is a place: the
//! coordinates are a placeholder, and the map draws a line across fields that mean nothing.
//!
//! That is the point of them. Behind a video a rider wants a gradient that does not change every
//! hundred metres and a session that is the same on Tuesday as it was on Monday — "3 x 2 km hard"
//! is a training session, "the east loop" is a place. The gear can stay where it is, which is what
//! makes a profile the right thing to ride in the compact HUD.

use crate::geo::LatLon;
use crate::route::{Point, Route};

/// How often the generated route is sampled. Fine enough for the gradient smoothing to have
/// something to smooth, coarse enough to keep a 40 km profile a short vector.
const STEP_M: f64 = 40.0;
/// Where every profile starts and which way it runs: a straight line east of a point in the fields
/// north of Munich, at 500 m. A placeholder, and it is called one — a profile has no location, but
/// a route needs coordinates, and a map that draws a line somewhere beats a map that draws nothing.
const ORIGIN: LatLon = LatLon::new(48.20, 11.40);
const START_ELEVATION_M: f64 = 500.0;

/// A stretch of a profile: ride this far, at this gradient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub distance_m: f64,
    pub grade_pct: f64,
}

impl Stretch {
    const fn new(distance_m: f64, grade_pct: f64) -> Self {
        Self {
            distance_m,
            grade_pct,
        }
    }
}

/// One of the built-in sessions.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainingProfile {
    /// What the history, the TCX file and the log call this ride.
    pub name: &'static str,
    /// One line for the start screen: what the session is.
    pub note: &'static str,
    pub stretches: &'static [Stretch],
}

impl TrainingProfile {
    pub fn distance_m(&self) -> f64 {
        self.stretches.iter().map(|s| s.distance_m).sum()
    }

    /// Metres climbed: the uphill stretches only, which is what the summary means by it.
    pub fn gain_m(&self) -> f64 {
        self.stretches
            .iter()
            .filter(|s| s.grade_pct > 0.0)
            .map(|s| s.distance_m * s.grade_pct / 100.0)
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.distance_m() <= 0.0
    }

    /// How far into the stretches a distance falls: the stretch and the metres into it.
    fn stretch_at(&self, distance_m: f64) -> Option<(usize, f64)> {
        let mut left = distance_m;
        for (index, stretch) in self.stretches.iter().enumerate() {
            if left < stretch.distance_m {
                return Some((index, left));
            }
            left -= stretch.distance_m;
        }
        None
    }

    /// The gradient the profile asks for at a distance along it. Past the end it is the last
    /// stretch's — a route is asked for its gradient at its own end too.
    pub fn grade_at(&self, distance_m: f64) -> f64 {
        match self.stretch_at(distance_m.max(0.0)) {
            Some((index, _)) => self.stretches[index].grade_pct,
            None => self.stretches.last().map(|s| s.grade_pct).unwrap_or(0.0),
        }
    }
}

/// The built-in sessions, easiest first: what a rider wants behind a video is a gradient that holds
/// still, so the first one is flat and the intervals are somewhere to go when that is too easy — and
/// the last one is the steepest thing on the list.
pub const PROFILES: &[TrainingProfile] = &[
    TrainingProfile {
        name: "Flat 20 km",
        note: "20 km at 1 % - one gradient, no shifting",
        stretches: &[Stretch::new(20_000.0, 1.0)],
    },
    TrainingProfile {
        name: "Rolling 40 km",
        note: "10 x (3 km at 0.5 % + 1 km at 2.5 %)",
        stretches: &[
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
            Stretch::new(3_000.0, 0.5),
            Stretch::new(1_000.0, 2.5),
        ],
    },
    TrainingProfile {
        name: "Climb 10 km",
        note: "1 km at 1 %, 8 km at 5 %, 1 km at 1 %",
        stretches: &[
            Stretch::new(1_000.0, 1.0),
            Stretch::new(8_000.0, 5.0),
            Stretch::new(1_000.0, 1.0),
        ],
    },
    TrainingProfile {
        name: "Intervals 3 x 2 km",
        note: "5 km at 1 %, then 3 x (2 km at 5 % / 2 km at 1 %), 4 km at 1 % out",
        stretches: &[
            Stretch::new(5_000.0, 1.0),
            Stretch::new(2_000.0, 5.0),
            Stretch::new(2_000.0, 1.0),
            Stretch::new(2_000.0, 5.0),
            Stretch::new(2_000.0, 1.0),
            Stretch::new(2_000.0, 5.0),
            Stretch::new(2_000.0, 1.0),
            Stretch::new(4_000.0, 1.0),
        ],
    },
    TrainingProfile {
        name: "Two Climbs 10 km",
        note: "3 km at 1 %, 1 km at 5 %, 2 km at 1 %, 2 km at 6 %, 2 km at 1 %",
        stretches: &[
            Stretch::new(3_000.0, 1.0),
            Stretch::new(1_000.0, 5.0),
            Stretch::new(2_000.0, 1.0),
            Stretch::new(2_000.0, 6.0),
            Stretch::new(2_000.0, 1.0),
        ],
    },
    TrainingProfile {
        name: "Ramp 10 km",
        note: "3 km level, 3 km at 10 %, 4 km level",
        stretches: &[
            Stretch::new(3_000.0, 0.0),
            Stretch::new(3_000.0, 10.0),
            Stretch::new(4_000.0, 0.0),
        ],
    },
];

/// The route id every built-in session has, paired with the session itself.
///
/// A ride's sidecar carries the route's id and nothing else about the route, so this is how a ride in the
/// history list is recognised as having been on one of these — and drawn from the same definition the
/// start screen's list draws from, rather than from a shape read back out of a file.
pub fn profiles_by_route_id(
    profile: &crate::config::Profile,
) -> Vec<(String, &'static TrainingProfile)> {
    PROFILES
        .iter()
        .map(|built_in| {
            let elevation =
                crate::route::profile::ElevationProfile::from_route(&route(built_in), profile);
            (crate::record::route_id(&elevation), built_in)
        })
        .collect()
}

/// Build the route a profile describes: a straight line east of [`ORIGIN`], its elevation the sum
/// of the stretches it has ridden so far.
pub fn route(profile: &TrainingProfile) -> Route {
    let total = profile.distance_m();
    let mut points = Vec::with_capacity((total / STEP_M) as usize + 2);
    let metres_per_degree_lon = {
        let r = 6_371_000.0;
        r * ORIGIN.lat.to_radians().cos() * std::f64::consts::PI / 180.0
    };
    let mut distance = 0.0;
    while distance < total {
        points.push(point(profile, distance, metres_per_degree_lon));
        distance += STEP_M;
    }
    points.push(point(profile, total, metres_per_degree_lon));

    Route {
        name: Some(profile.name.to_string()),
        segments: vec![points],
    }
}

/// One sample of the generated route: the point east of the origin and the elevation the profile's
/// stretches have climbed to by then.
fn point(profile: &TrainingProfile, distance_m: f64, metres_per_degree_lon: f64) -> Point {
    let mut elevation = START_ELEVATION_M;
    let mut left = distance_m;
    for stretch in profile.stretches {
        let part = left.min(stretch.distance_m);
        elevation += part * stretch.grade_pct / 100.0;
        left -= part;
        if left <= 0.0 {
            break;
        }
    }
    Point {
        latlon: LatLon::new(ORIGIN.lat, ORIGIN.lon + distance_m / metres_per_degree_lon),
        ele: Some(elevation),
        // No timestamps: a profile has no pace of its own, and the ride's own clock is the point.
        time: None,
    }
}

/// The metres between the origin and the far end of a profile — for the tests, which check that
/// the generated line is as long as the profile says.
#[cfg(test)]
fn line_length_m(route: &Route) -> f64 {
    route
        .walk()
        .fold((None::<LatLon>, 0.0), |(previous, total), walked| {
            let total = match previous {
                Some(previous) => total + crate::geo::haversine_m(previous, walked.latlon),
                None => total,
            };
            (Some(walked.latlon), total)
        })
        .1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Profile as ProfileConfig;
    use crate::route::profile::ElevationProfile;

    /// Every built-in profile is a session a rider can read off the start screen and ride: a name,
    /// a line about it, a distance, and gradients that are gradients.
    #[test]
    fn every_profile_says_what_it_is() {
        assert!(!PROFILES.is_empty());
        for profile in PROFILES {
            assert!(!profile.name.is_empty(), "a profile needs a name");
            assert!(!profile.note.is_empty(), "{} has no note", profile.name);
            assert!(!profile.stretches.is_empty(), "{} is empty", profile.name);
            assert!(
                profile.distance_m() >= 5_000.0,
                "{} is shorter than a session",
                profile.name
            );
            for stretch in profile.stretches {
                assert!(
                    stretch.distance_m > 0.0,
                    "{} has a stretch of nothing",
                    profile.name
                );
                assert!(
                    (-10.0..=15.0).contains(&stretch.grade_pct),
                    "{} asks for {} %",
                    profile.name,
                    stretch.grade_pct
                );
            }
        }
    }

    /// The stretches add up to what the profile claims: distance, and the metres climbed that the
    /// summary will report.
    #[test]
    fn the_stretches_add_up_to_the_distance_and_the_climb() {
        let intervals = PROFILES
            .iter()
            .find(|profile| profile.name.starts_with("Intervals"))
            .expect("the interval session is built in");
        assert_eq!(intervals.distance_m(), 5_000.0 + 3.0 * 4_000.0 + 4_000.0);
        // Three hard stretches of 2 km at 5 % (300 m), plus every metre of the 1 % stretches:
        // 5 km warm-up, 3 x 2 km between the efforts and the 4 km out.
        assert!(
            (intervals.gain_m() - 450.0).abs() < 1e-6,
            "{}",
            intervals.gain_m()
        );
    }

    /// The gradient is read from the stretches, wherever the distance lands — including past the
    /// end, where a route is still asked what it is doing.
    #[test]
    fn the_gradient_comes_from_the_stretch_the_distance_falls_in() {
        let climb = PROFILES
            .iter()
            .find(|profile| profile.name.starts_with("Climb"))
            .expect("the climb is built in");
        assert_eq!(climb.grade_at(0.0), 1.0);
        assert_eq!(climb.grade_at(999.0), 1.0);
        assert_eq!(climb.grade_at(1_000.0), 5.0);
        assert_eq!(climb.grade_at(8_999.0), 5.0);
        assert_eq!(climb.grade_at(9_000.0), 1.0);
        assert_eq!(climb.grade_at(50_000.0), 1.0, "past the end: the last one");
    }

    /// A profile is the same route every time: the id a best-time comparison keys on comes from the
    /// elevation profile, and the generated one is the same shape on Tuesday as it was on Monday.
    /// So a built-in session carries a leaderboard and a ghost like a file does.
    #[test]
    fn a_profile_is_the_same_route_every_time() {
        let config = ProfileConfig::default();
        let id = |profile: &TrainingProfile| {
            crate::record::route_id(&ElevationProfile::from_route(&route(profile), &config))
        };
        for profile in PROFILES {
            let first = id(profile);
            let again = id(profile);
            assert_eq!(first, again, "{} changed its id", profile.name);
            assert!(!first.is_empty());
        }
        // And two profiles are two routes.
        for pair in PROFILES.windows(2) {
            assert_ne!(
                id(&pair[0]),
                id(&pair[1]),
                "{} and {} share an id",
                pair[0].name,
                pair[1].name
            );
        }
    }

    /// The steep session is the one that was asked for, in his wording: "ab Km 3 einen 10 % Anstieg für
    /// 3 Km und anschließend ohne Anstieg bis zum Schluss". Distance, where the climb starts, how long
    /// it lasts, where it ends and what it climbs to, one assertion each.
    #[test]
    fn the_ramp_is_level_to_km_three_then_ten_percent_for_three_kilometres() {
        let ramp = PROFILES
            .iter()
            .find(|profile| profile.name.starts_with("Ramp"))
            .expect("the ramp is built in");

        assert_eq!(ramp.distance_m(), 10_000.0, "a 10 km session");
        assert_eq!(ramp.grade_at(0.0), 0.0, "level at the start");
        assert_eq!(ramp.grade_at(2_999.0), 0.0, "level up to km 3");
        assert_eq!(ramp.grade_at(3_000.0), 10.0, "the climb starts at km 3");
        assert_eq!(ramp.grade_at(5_999.0), 10.0, "and holds for 3 km");
        assert_eq!(ramp.grade_at(6_000.0), 0.0, "then it is over");
        assert_eq!(ramp.grade_at(9_999.0), 0.0, "and level to the end");
        assert!(
            (ramp.gain_m() - 300.0).abs() < 1e-6,
            "3 km at 10 % is 300 m, not {}",
            ramp.gain_m()
        );
    }

    /// The second built-in session of his wording: "3 Km mit 1 %, 1 Km mit 5 %, 2 Km mit 1 %,
    /// 2 Km mit 6 %, 2 Km mit 1 %". Every one of his five pieces one assertion, plus the distance
    /// and the climb they add up to.
    #[test]
    fn the_two_climbs_are_his_five_stretches_in_order() {
        let two = PROFILES
            .iter()
            .find(|profile| profile.name.starts_with("Two Climbs"))
            .expect("the two-climb session is built in");

        assert_eq!(two.distance_m(), 10_000.0, "a 10 km session");
        assert_eq!(two.grade_at(0.0), 1.0);
        assert_eq!(two.grade_at(2_999.0), 1.0, "km 0-3 at 1 %");
        assert_eq!(two.grade_at(3_000.0), 5.0, "km 3-4 at 5 %");
        assert_eq!(two.grade_at(3_999.0), 5.0);
        assert_eq!(two.grade_at(4_000.0), 1.0, "km 4-6 at 1 %");
        assert_eq!(two.grade_at(5_999.0), 1.0);
        assert_eq!(two.grade_at(6_000.0), 6.0, "km 6-8 at 6 %");
        assert_eq!(two.grade_at(7_999.0), 6.0);
        assert_eq!(two.grade_at(8_000.0), 1.0, "km 8-10 at 1 %");
        assert_eq!(two.grade_at(9_999.0), 1.0);
        // 3 km at 1 % + 1 km at 5 % + 2 km at 1 % + 2 km at 6 % + 2 km at 1 % = 240 m.
        assert!(
            (two.gain_m() - 240.0).abs() < 1e-6,
            "the two climbs add up to 240 m, not {}",
            two.gain_m()
        );
    }

    /// The generated route is as long as the profile, and the gradient the ride reads off it — the
    /// same smoothing the app rides — is the gradient the profile asked for.
    #[test]
    fn a_profile_becomes_a_route_with_the_gradient_it_promised() {
        for profile in PROFILES {
            let route = route(profile);
            let config = ProfileConfig::default();
            let elevation = ElevationProfile::from_route(&route, &config);
            assert!(
                !elevation.is_empty(),
                "{} came out as an empty route",
                profile.name
            );

            let line = line_length_m(&route);
            let total = elevation.total_distance_m;
            assert!(
                (total - profile.distance_m()).abs() < profile.distance_m() * 0.005,
                "{}: profile says {:.0} m, the route is {:.0} m (line {line:.0} m)",
                profile.name,
                profile.distance_m(),
                total
            );

            // The gradient, measured the way the ride measures it: the middle of every stretch.
            let mut at = 0.0;
            for stretch in profile.stretches {
                let middle = at + stretch.distance_m / 2.0;
                let reading = elevation
                    .at_distance(middle)
                    .unwrap_or_else(|| panic!("{} has nothing at {middle:.0} m", profile.name));
                assert!(
                    (reading.gradient_pct - stretch.grade_pct).abs() < 0.5,
                    "{}: asked for {} % at {middle:.0} m, the route reads {:.2} %",
                    profile.name,
                    stretch.grade_pct,
                    reading.gradient_pct
                );
                at += stretch.distance_m;
            }

            // And what the summary will call the climb.
            assert!(
                (elevation.ascent_m - profile.gain_m()).abs() < profile.gain_m().max(30.0) * 0.1,
                "{}: profile climbs {:.0} m, the route says {:.0} m",
                profile.name,
                profile.gain_m(),
                elevation.ascent_m
            );
        }
    }
}
