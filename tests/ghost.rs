//! End-to-end: the **ghost** — the best ride's position on the map.
//!
//! The window puts a ring where the fastest complete ride on this route was at the
//! rider's own moving time, so "am I ahead of it?" is answered by the picture. The
//! arithmetic behind that is in [`rustbike::compare`]; what is checked here is that
//! it really follows a recorded ride: two synthetic rides are written through the
//! real recorder (route → engine → TCX + sidecar, no hardware, no window), the
//! faster one becomes the reference the way the window finds it, and the ghost's
//! position is compared against **the ride's own trackpoints** rather than against
//! the bin raster the reference was built from.

use std::path::{Path, PathBuf};

use rustbike::compare::RouteReference;
use rustbike::config::{Config, Profile as ProfileConfig};
use rustbike::history;
use rustbike::record;
use rustbike::route::Route;
use rustbike::route::load;
use rustbike::route::profile::ElevationProfile;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

fn fixture(name: &str) -> Route {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    load::load(&path).unwrap_or_else(|e| panic!("loading {name}: {e:#}"))
}

fn out_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Ride the whole route at `kmh` and write it the way the app does.
fn write_ride(dir: &Path, route: &Route, kmh: f64) -> (ElevationProfile, record::Finalized) {
    let profile = ElevationProfile::from_route(route, &ProfileConfig::default());
    let frames = record::simulate_frames(&profile, kmh);
    let cfg = Config::default();
    let finished = record::replay(
        profile.clone(),
        &cfg.ride,
        rustbike::ride::Resistance::of(cfg.difficulty.scale),
        rustbike::ride::Physics::default(),
        cfg.record.record_gps,
        cfg.profile.bin_size_m,
        route.name.clone(),
        1_700_000_000.0,
        &frames,
        dir,
        // From `simulate_frames`: the app's own numbers, so the ride is locked out of Strava.
        true,
    )
    .expect("the replay must write a ride");
    (profile, finished)
}

/// The ride as its own TCX remembers it: seconds since the start, and the distance
/// the recorder wrote there.
fn track(tcx: &str) -> Vec<(f64, f64)> {
    let doc = roxmltree::Document::parse(tcx).expect("well-formed TCX");
    let start = doc
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "Lap")
        .and_then(|lap| lap.attribute("StartTime"))
        .expect("the lap carries its start time");
    let start = OffsetDateTime::parse(start, &Rfc3339)
        .expect("rfc3339")
        .unix_timestamp() as f64;

    let text_of = |node: &roxmltree::Node, name: &str| -> Option<String> {
        node.descendants()
            .find(|child| child.is_element() && child.tag_name().name() == name)
            .and_then(|child| child.text())
            .map(|text| text.to_string())
    };

    doc.descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "Trackpoint")
        .map(|point| {
            let time = text_of(&point, "Time").expect("a trackpoint time");
            let unix = OffsetDateTime::parse(&time, &Rfc3339)
                .expect("rfc3339")
                .unix_timestamp() as f64;
            let distance = text_of(&point, "DistanceMeters").expect("a trackpoint distance");
            (
                unix - start,
                distance.parse::<f64>().expect("a distance in metres"),
            )
        })
        .collect()
}

/// Where that ride was, `elapsed_s` into it — linear between its 1 Hz samples.
fn ridden_distance_at(track: &[(f64, f64)], elapsed_s: f64) -> f64 {
    for pair in track.windows(2) {
        let (was_t, was_d) = pair[0];
        let (now_t, now_d) = pair[1];
        if elapsed_s <= now_t {
            let span = now_t - was_t;
            if span <= 0.0 {
                return was_d;
            }
            let t = ((elapsed_s - was_t) / span).clamp(0.0, 1.0);
            return was_d + t * (now_d - was_d);
        }
    }
    track.last().map(|(_, d)| *d).unwrap_or(0.0)
}

/// The ghost stands where the best ride was, and a slower rider sees it ahead of
/// them — which is the whole point of putting it on the map.
#[test]
fn the_ghost_follows_the_best_ride_and_stands_ahead_of_a_slower_one() {
    let route = fixture("alps.gpx");

    // The reference, archived the way the window's history reads it.
    let fast_dir = out_dir("ghost-fast");
    let (profile, fast) = write_ride(&fast_dir, &route, 25.0);
    let archive = history::list_rides(&fast_dir).expect("the ride directory is readable");
    let reference = RouteReference::fastest(
        &archive.rides,
        &fast.meta.route_id,
        profile.total_distance_m,
    )
    .expect("the ride that covered the route is its reference");

    // Its own track, not the bins the reference was built from: at a quarter of its
    // time in, the ring must be where a quarter of its time put it.
    let fast_track = track(&std::fs::read_to_string(&fast.tcx).expect("the tcx"));
    for fraction in [0.1, 0.25, 0.5, 0.9] {
        let elapsed = fraction * reference.duration_s;
        let ghost = reference.distance_at(elapsed).expect("a ghost position");
        let ridden = ridden_distance_at(&fast_track, elapsed);
        assert!(
            (ghost - ridden).abs() < 2.0,
            "at {elapsed:.0} s the ghost is at {ghost:.1} m, the ride was at {ridden:.1} m"
        );
    }

    // A slower rider on the same route: at the same clock the best ride is ahead of
    // them, and stays ahead — the ring is not decoration, it is the gap.
    let slow_dir = out_dir("ghost-slow");
    let (_, slow) = write_ride(&slow_dir, &route, 20.0);
    let slow_track = track(&std::fs::read_to_string(&slow.tcx).expect("the tcx"));
    for fraction in [0.1, 0.25, 0.5] {
        let elapsed = fraction * reference.duration_s;
        let ghost = reference.distance_at(elapsed).expect("a ghost position");
        let me = ridden_distance_at(&slow_track, elapsed);
        assert!(
            ghost > me + 10.0,
            "at {elapsed:.0} s the best ride is at {ghost:.0} m and the slower ride at {me:.0} m"
        );
    }

    // And past the reference's own finish it waits at the finish rather than
    // vanishing — the ring is the answer to "where is it?", and "it is done" is one.
    let waiting = reference
        .distance_at(reference.duration_s + 600.0)
        .expect("the ghost stays put");
    assert!(
        (waiting - reference.distance_m).abs() < 1.0,
        "the ghost waits at {waiting:.1} m, the ride ended at {:.1} m",
        reference.distance_m
    );
}
