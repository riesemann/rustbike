//! Headless end-to-end: route → engine → recorder → TCX + sidecar.
//!
//! A synthetic constant-speed ride is replayed through the engine (no hardware,
//! no window) and the written files are checked: the TCX is well-formed and
//! carries the trackpoints, the sidecar carries the route id and the bin splits.

use std::path::{Path, PathBuf};

use rustbike::config::{Config, Profile as ProfileConfig};
use rustbike::record;
use rustbike::route::load;
use rustbike::route::profile::ElevationProfile;

fn fixture(name: &str) -> rustbike::route::Route {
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

#[test]
fn a_simulated_ride_writes_a_valid_tcx_and_sidecar() {
    let route = fixture("alps.gpx");
    let profile = ElevationProfile::from_route(&route, &ProfileConfig::default());
    let total = profile.total_distance_m;
    let frames = record::simulate_frames(&profile, 25.0);
    assert!(frames.len() > 10, "frames = {}", frames.len());

    let dir = out_dir("ride-alps");
    let cfg = Config::default();
    let finished = record::replay(
        profile,
        &cfg.ride,
        rustbike::ride::Resistance::of(cfg.difficulty.scale),
        cfg.record.record_gps,
        cfg.profile.bin_size_m,
        route.name.clone(),
        1_700_000_000.0,
        &frames,
        &dir,
    )
    .expect("the replay must write a ride");

    // The TCX exists, is well-formed and carries the ride.
    let tcx = std::fs::read_to_string(&finished.tcx).expect("read the tcx");
    let doc = roxmltree::Document::parse(&tcx).expect("well-formed TCX");
    let trackpoints = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Trackpoint")
        .count();
    assert!(trackpoints > 10, "trackpoints = {trackpoints}");
    assert!(tcx.contains("<ns3:Watts>"), "power must be written");

    // The sidecar carries the route id and the bins.
    let sidecar = std::fs::read_to_string(&finished.sidecar).expect("read the sidecar");
    let meta: record::RideMeta = serde_json::from_str(&sidecar).expect("parse the sidecar");
    assert_eq!(meta.route_id, finished.meta.route_id);
    assert!(!meta.route_id.is_empty());
    assert_eq!(meta.bins.count, (total / 100.0).ceil() as usize);
    assert!(
        (meta.distance_m - total).abs() < 5.0,
        "distance {} vs total {total}",
        meta.distance_m
    );
    // The journal is the crash-safe artefact and stays.
    assert!(finished.journal.exists());
}

#[test]
fn the_route_id_is_stable_and_discriminating() {
    let alps = ElevationProfile::from_route(&fixture("alps.gpx"), &ProfileConfig::default());
    let alps_again = ElevationProfile::from_route(&fixture("alps.gpx"), &ProfileConfig::default());
    let flat = ElevationProfile::from_route(&fixture("flat.gpx"), &ProfileConfig::default());
    assert_eq!(record::route_id(&alps), record::route_id(&alps_again));
    assert_ne!(record::route_id(&alps), record::route_id(&flat));
}

/// The end screen's export: the ride is copied out, and the ride itself stays in
/// the history. A move would empty `rides/` — the export is a convenience, not a
/// relocation, and losing the original to a failed copy is not a trade a rider
/// would accept.
#[test]
fn exporting_a_ride_copies_it_and_leaves_the_history_alone() {
    let route = fixture("flat.gpx");
    let profile = ElevationProfile::from_route(&route, &ProfileConfig::default());
    let frames = record::simulate_frames(&profile, 25.0);
    let cfg = Config::default();
    let dir = out_dir("ride-export");
    let finished = record::replay(
        profile,
        &cfg.ride,
        rustbike::ride::Resistance::of(cfg.difficulty.scale),
        cfg.record.record_gps,
        cfg.profile.bin_size_m,
        route.name.clone(),
        1_700_000_000.0,
        &frames,
        &dir,
    )
    .expect("replay");

    let into = dir.join("target");
    assert!(
        !into.exists(),
        "the export directory is created by the export"
    );
    let written = record::export(&finished, &into).expect("export");
    assert_eq!(written.len(), 2, "TCX + sidecar: {written:?}");
    for (source, target) in [
        (&finished.tcx, &written[0]),
        (&finished.sidecar, &written[1]),
    ] {
        assert_eq!(
            std::fs::read_to_string(source).unwrap(),
            std::fs::read_to_string(target).unwrap(),
            "the copy must be identical to {}",
            source.display()
        );
        assert!(source.exists(), "the history keeps the ride");
    }
    // Exporting twice into the same place is fine (the file name has the start
    // time in it), which is what the button does if it is pressed twice.
    assert_eq!(
        record::export(&finished, &into)
            .expect("export again")
            .len(),
        2
    );
}

#[test]
fn replaying_the_same_frames_twice_is_deterministic() {
    let route = fixture("alps.gpx");
    let profile = ElevationProfile::from_route(&route, &ProfileConfig::default());
    let frames = record::simulate_frames(&profile, 30.0);
    let cfg = Config::default();

    let run = |name: &str| {
        let dir = out_dir(name);
        record::replay(
            ElevationProfile::from_route(&route, &ProfileConfig::default()),
            &cfg.ride,
            rustbike::ride::Resistance::of(cfg.difficulty.scale),
            true,
            cfg.profile.bin_size_m,
            route.name.clone(),
            1_700_000_000.0,
            &frames,
            &dir,
        )
        .expect("replay")
    };

    let a = run("ride-det-a");
    let b = run("ride-det-b");
    // Same inputs, same engine -> identical TCX (deterministic, no clock).
    let tcx_a = std::fs::read_to_string(&a.tcx).unwrap();
    let tcx_b = std::fs::read_to_string(&b.tcx).unwrap();
    assert_eq!(tcx_a, tcx_b);
}
