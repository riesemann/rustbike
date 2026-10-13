//! End-to-end checks of the route pipeline against committed fixtures:
//! file → [`Route`] → [`ElevationProfile`] → [`ClimbList`] → [`DistanceBins`].
//!
//! These fixtures are synthetic (invented coordinates and elevations), so the
//! expectations are exact. Real rides are checked separately and locally via the
//! ignored `local_tracks` test.

use rustbike::config::Profile;
use rustbike::route::bins::DistanceBins;
use rustbike::route::climb::ClimbList;
use rustbike::route::load;
use rustbike::route::profile::ElevationProfile;

fn load_fixture(name: &str) -> rustbike::route::Route {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    load::load(&path).unwrap_or_else(|e| panic!("loading {name}: {e:#}"))
}

#[test]
fn flat_fixture_has_no_climbs() {
    let route = load_fixture("flat.gpx");
    assert!(route.length_m() > 1000.0, "length = {}", route.length_m());
    let profile = ElevationProfile::from_route(&route, &Profile::default());
    assert!(!profile.is_empty());
    assert!(profile.ascent_m < 0.5, "ascent = {}", profile.ascent_m);
    let climbs = ClimbList::from_profile(&profile, &Profile::default());
    assert!(climbs.is_empty(), "climbs = {:?}", climbs.climbs);
}

#[test]
fn alpine_fixture_has_two_climbs() {
    let route = load_fixture("alps.gpx");
    let profile = ElevationProfile::from_route(&route, &Profile::default());
    let climbs = ClimbList::from_profile(&profile, &Profile::default());
    assert_eq!(climbs.climbs.len(), 2, "climbs = {:?}", climbs.climbs);
    // First climb ~10 %, second ~8 %.
    assert!(
        climbs.climbs[0].avg_gradient_pct > climbs.climbs[1].avg_gradient_pct,
        "climbs = {:?}",
        climbs.climbs
    );
    // Total climbed metres is positive and plausible.
    assert!(profile.ascent_m > 100.0, "ascent = {}", profile.ascent_m);
}

#[test]
fn a_route_without_elevation_yields_an_empty_profile() {
    let route = load_fixture("no_ele.gpx");
    let profile = ElevationProfile::from_route(&route, &Profile::default());
    assert!(profile.is_empty());
    assert!(ClimbList::from_profile(&profile, &Profile::default()).is_empty());
}

#[test]
fn tcx_fixture_loads_and_profiles() {
    let route = load_fixture("course.tcx");
    assert_eq!(route.name.as_deref(), Some("Fixture Course"));
    // The synthetic TCX carries elevation, so a profile must come out of it.
    let profile = ElevationProfile::from_route(&route, &Profile::default());
    assert!(!profile.is_empty());
}

#[test]
fn bins_cover_the_route_length() {
    let route = load_fixture("alps.gpx");
    let profile = ElevationProfile::from_route(&route, &Profile::default());
    let bins = DistanceBins::new(profile.total_distance_m, 100.0);
    // Last bin must hold the end of the route.
    assert_eq!(bins.index_of(profile.total_distance_m), bins.count - 1);
}
