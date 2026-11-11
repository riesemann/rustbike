//! Training profiles: routes that are not places but shapes.
//!
//! What a session *is* — a name and a list of stretches — is defined here; **where** the sessions come from
//! is not. They are files in `<data_dir>/virtual-routes/` (see [`crate::profiles`]), eight of them shipped
//! with the app; this module only knows how to turn such a definition into a route.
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

/// One of the built-in sessions, or one the rider designed.
#[derive(Debug, Clone, PartialEq)]
pub struct TrainingProfile {
    /// What the history, the TCX file and the log call this ride.
    pub name: String,
    /// One line for the start screen: what the session is.
    pub note: String,
    pub stretches: Vec<Stretch>,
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
    for stretch in &profile.stretches {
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
        assert!(!crate::profiles::shipped().is_empty());
        for profile in crate::profiles::shipped() {
            assert!(!profile.name.is_empty(), "a profile needs a name");
            assert!(!profile.note.is_empty(), "{} has no note", profile.name);
            assert!(!profile.stretches.is_empty(), "{} is empty", profile.name);
            assert!(
                profile.distance_m() >= 5_000.0,
                "{} is shorter than a session",
                profile.name
            );
            for stretch in &profile.stretches {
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
        let all = crate::profiles::shipped();
        let intervals = all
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
        let all = crate::profiles::shipped();
        let climb = all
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
        for profile in &crate::profiles::shipped() {
            let first = id(profile);
            let again = id(profile);
            assert_eq!(first, again, "{} changed its id", profile.name);
            assert!(!first.is_empty());
        }
        // And two profiles are two routes.
        for pair in crate::profiles::shipped().windows(2) {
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
        let all = crate::profiles::shipped();
        let ramp = all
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
        let all = crate::profiles::shipped();
        let two = all
            .iter()
            .find(|profile| profile.name == "Two Climbs 10 km")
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

    /// The gentler sibling he asked for: 20 km, two climbs no steeper than 4 %, and the harder one
    /// **first** — a session that asks its most of a fresh pair of legs instead of saving it for the
    /// last kilometres. (The 10 km one runs 5 % and then 6 %, which is the way round he did not want.)
    #[test]
    fn the_gentler_two_climbs_are_twenty_kilometres_and_harder_first() {
        let all = crate::profiles::shipped();
        let two = all
            .iter()
            .find(|profile| profile.name == "Two Climbs 20 km")
            .expect("the gentler two-climb session is built in");

        assert_eq!(two.distance_m(), 20_000.0, "a 20 km session");
        assert_eq!(two.grade_at(4_999.0), 1.0, "km 0-5 at 1 %");
        assert_eq!(two.grade_at(5_000.0), 4.0, "km 5-8 at 4 %");
        assert_eq!(two.grade_at(7_999.0), 4.0);
        assert_eq!(two.grade_at(8_000.0), 1.0, "km 8-12 at 1 %");
        assert_eq!(two.grade_at(12_000.0), 3.0, "km 12-16 at 3 %");
        assert_eq!(two.grade_at(15_999.0), 3.0);
        assert_eq!(two.grade_at(19_999.0), 1.0, "km 16-20 at 1 %");
        // 13 km at 1 % = 130 m, 3 km at 4 % = 120 m, 4 km at 3 % = 120 m.
        assert!(
            (two.gain_m() - 370.0).abs() < 1e-6,
            "the two gentle climbs add up to 370 m, not {}",
            two.gain_m()
        );

        // What makes it the easier of the pair, read off the stretches rather than trusted: the
        // climbs come in descending order, and the steeper of them is gentler than either climb of
        // the 10 km session.
        let climbs: Vec<f64> = two
            .stretches
            .iter()
            .filter(|stretch| stretch.grade_pct > 1.0)
            .map(|stretch| stretch.grade_pct)
            .collect();
        assert_eq!(climbs, vec![4.0, 3.0], "the harder climb comes first");
        let all = crate::profiles::shipped();
        let sibling = all
            .iter()
            .find(|profile| profile.name == "Two Climbs 10 km")
            .expect("the 10 km session is still there");
        let steepest = sibling
            .stretches
            .iter()
            .map(|stretch| stretch.grade_pct)
            .fold(0.0, f64::max);
        assert!(
            climbs[0] < steepest,
            "4 % is not gentler than the 10 km session's {steepest} %"
        );
    }

    /// The short session he asked for: 15 km at 1 % with **one** rise — short, small, and in the last
    /// third, where a rider has to get up it once and can then roll out.
    #[test]
    fn the_fifteen_kilometre_session_has_one_small_rise_in_its_last_third() {
        let all = crate::profiles::shipped();
        let one = all
            .iter()
            .find(|profile| profile.name == "One Climb 15 km")
            .expect("the 15 km session is built in");

        assert_eq!(one.distance_m(), 15_000.0, "a 15 km session");
        assert_eq!(one.grade_at(0.0), 1.0, "km 0-10 at 1 %");
        assert_eq!(one.grade_at(9_999.0), 1.0);
        assert_eq!(one.grade_at(10_000.0), 3.0, "km 10-11.5 at 3 %");
        assert_eq!(one.grade_at(11_499.0), 3.0);
        assert_eq!(one.grade_at(11_500.0), 1.0, "km 11.5-15 at 1 %");
        assert_eq!(one.grade_at(14_999.0), 1.0);
        // 15 km at 1 % (150 m) with 1.5 km of it at 3 % instead (45 m rather than 15 m).
        assert!(
            (one.gain_m() - 180.0).abs() < 1e-6,
            "the session climbs 180 m, not {}",
            one.gain_m()
        );

        // One rise, not two, and it sits in the last third: short (a tenth of the ride) and small.
        let rises: Vec<&Stretch> = one
            .stretches
            .iter()
            .filter(|stretch| stretch.grade_pct > 1.0)
            .collect();
        assert_eq!(rises.len(), 1, "exactly one rise");
        assert_eq!(rises[0].grade_pct, 3.0, "a small one");
        assert!(
            rises[0].distance_m <= one.distance_m() / 8.0,
            "{} m is not a short rise",
            rises[0].distance_m
        );
        let start_m = one.stretches[0].distance_m;
        assert!(
            start_m >= one.distance_m() * 2.0 / 3.0,
            "the rise starts at {start_m:.0} m, which is not the last third"
        );
    }

    /// The generated route is as long as the profile, and the gradient the ride reads off it — the
    /// same smoothing the app rides — is the gradient the profile asked for.
    #[test]
    fn a_profile_becomes_a_route_with_the_gradient_it_promised() {
        for profile in crate::profiles::shipped() {
            let route = route(&profile);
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
            for stretch in &profile.stretches {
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
