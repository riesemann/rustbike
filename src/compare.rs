//! Comparing a ride against the best archived ride on the same route.
//!
//! The comparison is **distance-based**, not time-based: every recorded ride
//! stores the cumulative *moving* time at each 100 m bin boundary
//! ([`crate::record::splits`]), so a ride with a long pause still lines up with
//! one without. The reference is **one ride** — the fastest complete archived ride
//! on that route — and at the rider's current distance its time is interpolated
//! linearly inside a bin, so the number on screen moves smoothly instead of
//! jumping once per 100 m.
//!
//! What that means, honestly: this is "your best time on this route", not a
//! composite of the best 100 m of every ride. A composite would not be a ride
//! anybody rode.

use std::collections::HashMap;

use crate::history::RideEntry;
use crate::record::splits::BinSplits;

/// The ride a comparison runs against.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteReference {
    pub route_id: String,
    pub bins: BinSplits,
    /// Moving time the reference needed for the whole route.
    pub duration_s: f64,
    /// Distance it actually covered.
    pub distance_m: f64,
    pub started_at_unix: f64,
}

impl RouteReference {
    /// The fastest **complete** archived ride on `route_id`.
    ///
    /// "Complete" is the whole point: a ride abandoned at half distance has a
    /// smaller `duration_s` than any full ride, and letting it become the
    /// reference would make every real ride look slow. One bin of slack is allowed
    /// because the last sample can fall a metre or two short of the route's end.
    pub fn fastest(rides: &[RideEntry], route_id: &str, total_distance_m: f64) -> Option<Self> {
        rides
            .iter()
            .filter(|ride| ride.meta.route_id == route_id)
            .filter(|ride| ride.meta.distance_m + ride.meta.bins.size_m >= total_distance_m)
            .min_by(|a, b| a.meta.duration_s.total_cmp(&b.meta.duration_s))
            .map(|ride| Self {
                route_id: route_id.to_string(),
                bins: ride.meta.bins.clone(),
                duration_s: ride.meta.duration_s,
                distance_m: ride.meta.distance_m,
                started_at_unix: ride.meta.started_at_unix,
            })
    }

    /// The reference's moving time at `distance_m`.
    ///
    /// Linear inside a bin; `None` past what the reference covered (there is
    /// nothing to compare with beyond its own finish).
    pub fn time_at(&self, distance_m: f64) -> Option<f64> {
        if distance_m <= 0.0 {
            // Both rides start at nothing.
            return Some(0.0);
        }
        let size = self.bins.size_m.max(1.0);
        // Walk the raster (one entry per bin, asked once per frame) instead of
        // doing index arithmetic that has to cope with a ride that stopped inside
        // a bin — and with the rider's own last metres past the last boundary.
        let mut before: Option<(f64, f64)> = None;
        for (index, split) in self.bins.split_s.iter().enumerate() {
            let Some(time) = *split else { continue };
            let at = index as f64 * size;
            if at <= distance_m {
                before = Some((at, time));
                continue;
            }
            // The first boundary past the rider: interpolate between the two.
            let (was, was_time) = before?;
            return Some(interpolate(distance_m, was, was_time, at, time));
        }
        // No boundary past the rider: either the reference ended in this bin, or
        // the rider is beyond what it ever covered.
        let (was, was_time) = before?;
        // The rider can sit a little past the reference's own end: each ride's last
        // sample lands wherever the 1 Hz raster happened to fall, and at speed that
        // is tens of metres. Within a bin of its end, both rides are at the route's
        // end, so its total is the answer; past that there is nothing to compare.
        if distance_m > self.distance_m + size {
            return None;
        }
        Some(interpolate(
            distance_m.min(self.distance_m),
            was,
            was_time,
            self.distance_m,
            self.duration_s,
        ))
    }

    /// How the rider stands against the reference at this distance: **positive =
    /// slower** (seconds behind), negative = ahead. `None` when there is nothing
    /// to compare.
    pub fn delta(&self, distance_m: f64, elapsed_s: f64) -> Option<f64> {
        Some(elapsed_s - self.time_at(distance_m)?)
    }

    /// Where the reference was after `elapsed_s` of its own moving time — the
    /// inverse of [`Self::time_at`], and what a "ghost" marker on the map needs:
    /// the rider's own clock is the one number both rides share.
    ///
    /// `None` when the splits say nothing at all. Before its start it is at
    /// distance 0; **past its own finish it stays at its finish**, because that is
    /// where it is — it got there first, and a marker that vanished the moment the
    /// reference rode away would read as a bug.
    ///
    /// Linear inside a bin, like `time_at`, so the ghost slides instead of stepping
    /// once per 100 m.
    pub fn distance_at(&self, elapsed_s: f64) -> Option<f64> {
        let size = self.bins.size_m.max(1.0);
        // One entry per bin, walked rather than indexed: a ride that stopped inside
        // a bin has holes in its raster, and `before` is the last known time.
        let mut before: Option<(f64, f64)> = None; // (time, distance)
        for (index, split) in self.bins.split_s.iter().enumerate() {
            let Some(time) = *split else { continue };
            let at = index as f64 * size;
            if time <= elapsed_s {
                before = Some((time, at));
                continue;
            }
            // The first boundary past the rider's clock: interpolate between the two.
            let (was_time, was_at) = before?;
            return Some(interpolate(elapsed_s, was_time, was_at, time, at));
        }
        let (was_time, was_at) = before?;
        // Past the last boundary: on the way to its own finish, or already there.
        Some(interpolate(
            elapsed_s.min(self.duration_s),
            was_time,
            was_at,
            self.duration_s,
            self.distance_m,
        ))
    }
}

/// The fastest complete ride of every route in `rides`, keyed by route id.
///
/// "Complete" is measured against the **longest ride of that route**, so the
/// history can judge which rides count without being told the route's length —
/// the profile lives in the route file, not in the archive.
pub fn fastest_per_route(rides: &[RideEntry]) -> HashMap<String, RouteReference> {
    let mut longest: HashMap<&str, f64> = HashMap::new();
    for ride in rides {
        let entry = longest.entry(ride.meta.route_id.as_str()).or_insert(0.0);
        *entry = entry.max(ride.meta.distance_m);
    }
    let mut bests = HashMap::new();
    for (route_id, total_distance_m) in longest {
        if let Some(reference) = RouteReference::fastest(rides, route_id, total_distance_m) {
            bests.insert(route_id.to_string(), reference);
        }
    }
    bests
}

/// How a ride stands against the best of its route.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Standing {
    /// This ride **is** the reference.
    Best,
    /// Seconds behind (positive) or ahead of it — only ever for a complete ride.
    Gap(f64),
}

/// Where `ride` stands against `reference`.
///
/// `None` for a ride that stopped early: a shorter ride is not a faster one, and
/// showing it a gap against a full ride would be a lie in the flattering
/// direction.
pub fn standing(ride: &RideEntry, reference: &RouteReference) -> Option<Standing> {
    if (reference.started_at_unix - ride.meta.started_at_unix).abs() < 0.5 {
        return Some(Standing::Best);
    }
    if ride.meta.distance_m + ride.meta.bins.size_m < reference.distance_m {
        return None;
    }
    Some(Standing::Gap(ride.meta.duration_s - reference.duration_s))
}

/// Linear between two known points, in either direction: `time_at` asks it for a
/// time at a distance, `distance_at` for a distance at a time. A zero-length span
/// cannot be interpolated, so the earlier value stands.
fn interpolate(distance_m: f64, was: f64, was_time: f64, at: f64, time: f64) -> f64 {
    let span = at - was;
    if span <= 0.0 {
        return was_time;
    }
    let step = ((distance_m - was) / span).clamp(0.0, 1.0);
    was_time + step * (time - was_time)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::RideMeta;

    /// A ride of `duration_s` over `distance_m` with one split per 100 m, all
    /// evenly paced — enough to test the arithmetic without a file.
    fn ride(route_id: &str, duration_s: f64, distance_m: f64) -> RideEntry {
        let count = (distance_m / 100.0).ceil().max(1.0) as usize;
        let split_s = (0..count)
            .map(|i| {
                let at = i as f64 * 100.0;
                (at <= distance_m).then(|| duration_s * at / distance_m)
            })
            .collect();
        let mut meta = RideMeta::new(
            route_id.into(),
            Some("Route".into()),
            1_700_000_000.0 + duration_s,
            1.0,
            true,
            distance_m,
            100.0,
        );
        meta.distance_m = distance_m;
        meta.duration_s = duration_s;
        meta.bins = BinSplits {
            size_m: 100.0,
            count,
            split_s,
        };
        RideEntry {
            meta,
            tcx: "ride.tcx".into(),
            sidecar: "ride.meta.json".into(),
            journal: "ride.jsonl".into(),
        }
    }

    /// The reference is the fastest ride that actually covered the route — a
    /// half-ride with a smaller time must not take that place, or every real ride
    /// would look slow.
    #[test]
    fn the_reference_is_the_fastest_complete_ride_on_that_route() {
        let rides = vec![
            ride("route-a", 20.0, 500.0), // abandoned halfway, "fastest" of all
            ride("route-a", 100.0, 1000.0),
            ride("route-a", 90.0, 1000.0), // the real best
            ride("route-b", 50.0, 1000.0), // another route entirely
        ];
        let reference = RouteReference::fastest(&rides, "route-a", 1000.0).expect("a reference");
        assert!((reference.duration_s - 90.0).abs() < 1e-9);
        assert_eq!(reference.route_id, "route-a");

        // No complete ride on this route: no reference.
        assert!(RouteReference::fastest(&rides, "route-c", 1000.0).is_none());
        // Nothing archived at all.
        assert!(RouteReference::fastest(&[], "route-a", 1000.0).is_none());
    }

    /// Inside a bin the reference is interpolated, so the delta is continuous
    /// rather than stepping once per 100 m. Past the reference's own end there is
    /// nothing to compare with.
    #[test]
    fn the_reference_time_is_interpolated_inside_a_bin() {
        // 1000 m in 100 s -> 10 s per 100 m bin.
        let rides = vec![ride("route-a", 100.0, 1000.0)];
        let reference = RouteReference::fastest(&rides, "route-a", 1000.0).unwrap();
        assert_eq!(reference.time_at(0.0), Some(0.0));
        assert_eq!(reference.time_at(100.0), Some(10.0));
        assert_eq!(reference.time_at(150.0), Some(15.0), "half a bin");
        assert_eq!(reference.time_at(1000.0), Some(100.0));
        assert_eq!(
            reference.time_at(1040.0),
            Some(100.0),
            "a few metres past the reference's end is still the route's end"
        );
        assert_eq!(
            reference.time_at(1200.0),
            None,
            "well past its own finish there is nothing to compare"
        );

        // 30 s in: at 150 m the best ride needed 15 s -> 15 s behind.
        assert_eq!(reference.delta(150.0, 30.0), Some(15.0));
        // 5 s in: 10 s ahead.
        assert_eq!(reference.delta(150.0, 5.0), Some(-10.0));
        assert_eq!(reference.delta(1200.0, 5.0), None);
    }

    /// The ghost's position is the inverse of the reference's time: at the rider's
    /// own clock, where was the best ride? Both directions have to agree, or the
    /// marker and the delta would tell different stories about the same moment.
    #[test]
    fn the_reference_knows_where_it_was_at_a_given_time() {
        // 1000 m in 100 s -> 10 s per 100 m bin.
        let rides = vec![ride("route-a", 100.0, 1000.0)];
        let reference = RouteReference::fastest(&rides, "route-a", 1000.0).unwrap();
        assert_eq!(reference.distance_at(0.0), Some(0.0));
        assert_eq!(reference.distance_at(10.0), Some(100.0));
        assert_eq!(reference.distance_at(15.0), Some(150.0), "half a bin");
        assert_eq!(reference.distance_at(100.0), Some(1000.0));
        assert_eq!(
            reference.distance_at(150.0),
            Some(1000.0),
            "past its own finish it is at its finish, not gone"
        );

        for elapsed in [1.0, 33.0, 57.5, 99.0] {
            let at = reference.distance_at(elapsed).expect("a distance");
            assert!(
                (reference.time_at(at).expect("a time") - elapsed).abs() < 1e-9,
                "round trip at {elapsed} s landed at {at} m"
            );
        }

        // No splits at all: nothing to place, so no ghost.
        let empty = RouteReference {
            route_id: "route-a".into(),
            bins: BinSplits {
                size_m: 100.0,
                count: 0,
                split_s: Vec::new(),
            },
            duration_s: 0.0,
            distance_m: 0.0,
            started_at_unix: 0.0,
        };
        assert_eq!(empty.distance_at(5.0), None);
    }

    /// The history needs one reference per route, and it has to decide which rides
    /// count without knowing the route lengths: the longest ride of a route is the
    /// measure.
    #[test]
    fn every_route_gets_its_own_best() {
        let rides = vec![
            ride("route-a", 100.0, 1000.0),
            ride("route-a", 90.0, 1000.0),
            ride("route-a", 10.0, 200.0), // abandoned, and fast for it
            ride("route-b", 300.0, 5000.0),
        ];
        let bests = fastest_per_route(&rides);
        assert_eq!(bests.len(), 2);
        assert!((bests["route-a"].duration_s - 90.0).abs() < 1e-9);
        assert!((bests["route-b"].duration_s - 300.0).abs() < 1e-9);
        // With nothing but partial rides, the longest one is that route's
        // yardstick - "your best as far as anybody got" - and the shorter one gets
        // no delta, because a shorter ride is not a faster one. (The ride view
        // does not have this problem: it knows the route's real length from the
        // profile and refuses a partial ride as its reference.)
        let partial = vec![ride("route-c", 5.0, 100.0), ride("route-c", 20.0, 300.0)];
        let partial_bests = fastest_per_route(&partial);
        assert!(
            (partial_bests["route-c"].duration_s - 20.0).abs() < 1e-9,
            "the longest ride of the route"
        );
        assert!((partial_bests["route-c"].distance_m - 300.0).abs() < 1e-9);
    }

    /// How a ride stands: the reference itself, a complete ride's gap (signed), and
    /// nothing at all for a ride that stopped early — the last one is the trap,
    /// because an abandoned ride is short *and* fast.
    #[test]
    fn a_ride_knows_where_it_stands() {
        let rides = vec![
            ride("route-a", 90.0, 1000.0),  // the best
            ride("route-a", 110.0, 1000.0), // 20 s behind it
            ride("route-a", 80.0, 1000.0),  // 10 s ahead - the new best, in fact
            ride("route-a", 12.0, 150.0),   // abandoned
        ];
        let reference = RouteReference::fastest(&rides, "route-a", 1000.0).unwrap();
        assert_eq!(
            standing(&rides[2], &reference),
            Some(Standing::Best),
            "the reference is the fastest complete ride, so the 80 s one"
        );
        assert_eq!(
            standing(&rides[0], &reference),
            Some(Standing::Gap(10.0)),
            "10 s behind it"
        );
        assert_eq!(
            standing(&rides[1], &reference),
            Some(Standing::Gap(30.0)),
            "behind"
        );
        assert_eq!(
            standing(&rides[3], &reference),
            None,
            "shorter is not faster"
        );
    }
}
