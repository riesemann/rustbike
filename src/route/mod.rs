//! Loading a route from a track file into a neutral in-memory model.
//!
//! The `gpx` crate is used only at the boundary; the rest of the app works with
//! [`Route`], which keeps the multiple `<trkseg>` elements separate (never
//! connecting across a segment gap) and preserves elevation. TCX is handled by
//! [`tcx`], and [`load`] sniffs the format from the content.

pub mod bins;
pub mod climb;
pub mod load;
pub mod profile;
pub mod tcx;

use std::path::Path;

use anyhow::{Context, Result};

use crate::geo::{LatLon, haversine_m};

/// A single track point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub latlon: LatLon,
    pub ele: Option<f64>,
    /// Timestamp in **seconds since the Unix epoch (UTC)**, when the file has
    /// one. The ride simulation takes its pace from this.
    pub time: Option<f64>,
}

/// A track point plus the distance travelled up to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkedPoint {
    /// Distance from the start of the route in metres. A break between two
    /// segments contributes nothing: that part was not ridden.
    pub distance_m: f64,
    pub latlon: LatLon,
    pub ele: Option<f64>,
    pub time: Option<f64>,
    /// Which segment the point belongs to.
    pub segment: usize,
}

/// One parsed route: one or more polyline segments plus an optional name.
#[derive(Clone, Debug, Default)]
pub struct Route {
    pub name: Option<String>,
    pub segments: Vec<Vec<Point>>,
}

/// Axis-aligned geographic bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min_lat: f64,
    pub max_lat: f64,
    pub min_lon: f64,
    pub max_lon: f64,
}

impl Bounds {
    pub fn center(&self) -> LatLon {
        LatLon::new(
            (self.min_lat + self.max_lat) / 2.0,
            (self.min_lon + self.max_lon) / 2.0,
        )
    }
}

impl Route {
    /// Read and convert a GPX file.
    pub fn from_gpx_file(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)
            .with_context(|| format!("cannot read GPX file {}", path.display()))?;
        Self::from_gpx_bytes(&bytes, path.file_stem().and_then(|s| s.to_str()))
            .with_context(|| format!("cannot parse GPX file {}", path.display()))
    }

    /// Convert raw GPX bytes into the neutral model.
    pub fn from_gpx_bytes(bytes: &[u8], fallback_name: Option<&str>) -> Result<Self> {
        let gpx = gpx::read(bytes).context("cannot parse GPX data")?;
        Ok(Self::from_gpx(gpx, fallback_name))
    }

    /// Convert a decoded GPX document into the neutral model.
    ///
    /// Tracks win over routes: if the file has `<trk>` elements they are used,
    /// otherwise the `<rte>` points are taken as a single segment. Waypoints are
    /// ignored (they are not part of the travelled line).
    pub fn from_gpx(gpx: gpx::Gpx, fallback_name: Option<&str>) -> Self {
        let name = gpx
            .metadata
            .as_ref()
            .and_then(|m| m.name.clone())
            .or_else(|| gpx.tracks.iter().find_map(|t| t.name.clone()))
            .or_else(|| gpx.routes.iter().find_map(|r| r.name.clone()))
            .or_else(|| fallback_name.map(str::to_string));

        let mut segments: Vec<Vec<Point>> = Vec::new();
        for track in &gpx.tracks {
            for seg in &track.segments {
                segments.push(seg.points.iter().map(convert).collect());
            }
        }
        if segments.is_empty() {
            for route in &gpx.routes {
                segments.push(route.points.iter().map(convert).collect());
            }
        }
        // Drop empty segments so they never become a "jump" in the overlay.
        segments.retain(|s| !s.is_empty());

        Self { name, segments }
    }

    /// Whether the route holds no drawable points.
    pub fn is_empty(&self) -> bool {
        self.segments.iter().all(|s| s.is_empty())
    }

    /// Total number of points across all segments.
    pub fn point_count(&self) -> usize {
        self.segments.iter().map(Vec::len).sum()
    }

    /// All points, segment by segment (a flat view for bounds/min-max).
    pub fn points(&self) -> impl Iterator<Item = &Point> {
        self.segments.iter().flatten()
    }

    /// Geographic bounding box, or `None` for an empty route.
    pub fn bounds(&self) -> Option<Bounds> {
        let mut it = self.points();
        let first = it.next()?;
        let mut b = Bounds {
            min_lat: first.latlon.lat,
            max_lat: first.latlon.lat,
            min_lon: first.latlon.lon,
            max_lon: first.latlon.lon,
        };
        for p in it {
            b.min_lat = b.min_lat.min(p.latlon.lat);
            b.max_lat = b.max_lat.max(p.latlon.lat);
            b.min_lon = b.min_lon.min(p.latlon.lon);
            b.max_lon = b.max_lon.max(p.latlon.lon);
        }
        Some(b)
    }

    /// Accumulated 2D length in metres (haversine per segment, summed).
    pub fn length_m(&self) -> f64 {
        let mut total = 0.0;
        for seg in &self.segments {
            for w in seg.windows(2) {
                total += haversine_m(w[0].latlon, w[1].latlon);
            }
        }
        total
    }

    /// Minimum and maximum elevation across all points, if any is present.
    pub fn elevation_range(&self) -> Option<(f64, f64)> {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        let mut seen = false;
        for p in self.points().filter_map(|p| p.ele) {
            seen = true;
            min = min.min(p);
            max = max.max(p);
        }
        seen.then_some((min, max))
    }

    /// Walk every track point together with the distance travelled up to it.
    ///
    /// The elevation profile and the ride simulation both walk the route through
    /// this, so the two cannot disagree about where a point sits. Distance only
    /// accumulates **within** a segment; a break was not ridden.
    pub fn walk(&self) -> impl Iterator<Item = WalkedPoint> + '_ {
        let mut out = Vec::with_capacity(self.point_count());
        let mut travelled = 0.0;
        for (segment, points) in self.segments.iter().enumerate() {
            let mut previous: Option<LatLon> = None;
            for point in points {
                if let Some(prev) = previous {
                    travelled += haversine_m(prev, point.latlon);
                }
                previous = Some(point.latlon);
                out.push(WalkedPoint {
                    distance_m: travelled,
                    latlon: point.latlon,
                    ele: point.ele,
                    time: point.time,
                    segment,
                });
            }
        }
        out.into_iter()
    }
}

fn convert(w: &gpx::Waypoint) -> Point {
    // The `gpx` crate hands back the parsed (offset-aware) timestamp; `time`
    // does the RFC3339 work for us, so the GPX and the TCX path agree on what a
    // timestamp is.
    let time = w
        .time
        .map(time::OffsetDateTime::from)
        .map(|t| t.unix_timestamp() as f64);
    Point {
        latlon: LatLon::new(w.point().y(), w.point().x()),
        ele: w.elevation,
        time,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/route.gpx");

    #[test]
    fn gpx_timestamps_are_read_as_unix_seconds() {
        // The ride simulation's pace comes from these; the committed fixture
        // deliberately has no times, so this uses a document of its own.
        const TIMED: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
        <gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1">
          <trk><trkseg>
            <trkpt lat="48.1" lon="11.5"><ele>500.0</ele>
              <time>2026-08-12T17:01:03Z</time></trkpt>
            <trkpt lat="48.2" lon="11.6"><ele>505.0</ele>
              <time>2026-08-12T17:01:13+00:00</time></trkpt>
            <trkpt lat="48.3" lon="11.7"><ele>510.0</ele></trkpt>
          </trkseg></trk>
        </gpx>"#;
        let gpx = gpx::read(TIMED).expect("parses");
        let route = Route::from_gpx(gpx, Some("timed"));
        let times: Vec<Option<f64>> = route.points().map(|p| p.time).collect();
        assert_eq!(
            times,
            vec![Some(1_786_554_063.0), Some(1_786_554_073.0), None],
            "the Z form and a numeric offset must both land on epoch seconds"
        );
    }

    #[test]
    fn parses_the_fixture() {
        let gpx = gpx::read(FIXTURE).expect("fixture must parse");
        let route = Route::from_gpx(gpx, Some("fixture"));
        assert!(!route.is_empty());
        assert!(
            route.point_count() >= 10,
            "points = {}",
            route.point_count()
        );
    }

    #[test]
    fn keeps_track_segments_apart() {
        let gpx = gpx::read(FIXTURE).expect("fixture must parse");
        let route = Route::from_gpx(gpx, None);
        // The fixture deliberately contains two segments with a large gap; the
        // parser must not glue them into one polyline.
        assert_eq!(
            route.segments.len(),
            2,
            "segments = {}",
            route.segments.len()
        );
    }

    #[test]
    fn computes_bounds_and_length() {
        let gpx = gpx::read(FIXTURE).expect("fixture must parse");
        let route = Route::from_gpx(gpx, None);
        let b = route.bounds().expect("bounds");
        assert!(b.min_lat < b.max_lat);
        assert!(b.min_lon < b.max_lon);
        let len = route.length_m();
        assert!(len > 1000.0, "length = {len}");
    }

    #[test]
    fn empty_gpx_is_empty_route() {
        let gpx = gpx::Gpx::default();
        let route = Route::from_gpx(gpx, None);
        assert!(route.is_empty());
        assert!(route.bounds().is_none());
        assert_eq!(route.length_m(), 0.0);
    }
}
