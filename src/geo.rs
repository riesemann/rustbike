//! Web-Mercator projection and slippy-map tile math.
//!
//! Everything is in "world pixels": at zoom `z` the whole Mercator plane is
//! `256 * 2^z` pixels wide. A tile with index `(x, y)` covers the pixel square
//! `[x*256, x*256+256) x [y*256, y*256+256)`. This is the exact projection used
//! by the OpenStreetMap tile pyramid, so no separate scaling is needed.

/// Edge length of a single tile in pixels (XYZ scheme).
pub const TILE_SIZE: f64 = 256.0;

/// Latitude limit of the Mercator projection (approx. ±85.0511°).
pub const MAX_LAT: f64 = 85.051_128_779_806_59;

/// A geographic coordinate in degrees (WGS84).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

impl LatLon {
    pub const fn new(lat: f64, lon: f64) -> Self {
        Self { lat, lon }
    }
}

/// Width/height of the whole world in pixels at the given integer zoom level.
pub fn world_size(zoom: u8) -> f64 {
    TILE_SIZE * (1u64 << zoom) as f64
}

/// Project a coordinate to global world pixels at the given zoom level.
pub fn latlon_to_world(p: LatLon, zoom: u8) -> (f64, f64) {
    let size = world_size(zoom);
    let lat = p.lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
    let x = (p.lon + 180.0) / 360.0 * size;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * size;
    (x, y)
}

/// Inverse of [`latlon_to_world`].
pub fn world_to_latlon(x: f64, y: f64, zoom: u8) -> LatLon {
    let size = world_size(zoom);
    let lon = x / size * 360.0 - 180.0;
    let n = std::f64::consts::PI * (1.0 - 2.0 * y / size);
    let lat = n.sinh().atan().to_degrees();
    LatLon::new(lat, lon)
}

/// Tile indices covering a viewport whose top-left corner is at world pixel
/// `(left, top)` and which is `width` x `height` pixels large at `zoom`.
///
/// The returned range is inclusive on both ends and clamped to the valid tile
/// pyramid (never negative, never beyond `2^zoom - 1`).
pub fn tile_range(left: f64, top: f64, width: f64, height: f64, zoom: u8) -> (u32, u32, u32, u32) {
    let count = 1u32 << zoom;
    let max = (count - 1) as f64;
    let x0 = (left / TILE_SIZE).floor().clamp(0.0, max) as u32;
    let y0 = (top / TILE_SIZE).floor().clamp(0.0, max) as u32;
    let x1 = ((left + width) / TILE_SIZE).floor().clamp(0.0, max) as u32;
    let y1 = ((top + height) / TILE_SIZE).floor().clamp(0.0, max) as u32;
    (x0, y0, x1, y1)
}

/// Great-circle distance between two coordinates in metres (haversine).
pub fn haversine_m(a: LatLon, b: LatLon) -> f64 {
    const R: f64 = 6_371_000.0; // mean Earth radius
    let (lat1, lat2) = (a.lat.to_radians(), b.lat.to_radians());
    let dlat = lat2 - lat1;
    let dlon = (b.lon - a.lon).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * R * h.sqrt().asin()
}

/// Initial bearing (course) from `a` to `b`, in degrees clockwise from north
/// (`0` = north, `90` = east), normalised to `0..360`.
///
/// This is the direction of travel of the track, not the direction the map is
/// drawn in — a navigation view rotates the map so that this value points up.
pub fn bearing_deg(a: LatLon, b: LatLon) -> f64 {
    let (lat1, lat2) = (a.lat.to_radians(), b.lat.to_radians());
    let dlon = (b.lon - a.lon).to_radians();
    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// The eight-point compass name of a heading, for display next to the degrees.
pub fn compass_point(deg: f64) -> &'static str {
    const NAMES: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let sector = ((deg.rem_euclid(360.0) + 22.5) / 45.0).floor() as usize % 8;
    NAMES[sector]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearing_points_the_compass_directions() {
        let base = LatLon::new(48.0, 11.0);
        let north = bearing_deg(base, LatLon::new(48.01, 11.0));
        let east = bearing_deg(base, LatLon::new(48.0, 11.01));
        let south = bearing_deg(base, LatLon::new(47.99, 11.0));
        let west = bearing_deg(base, LatLon::new(48.0, 10.99));

        assert!(north < 0.01 || north > 359.99, "north = {north}");
        assert!((east - 90.0).abs() < 0.1, "east = {east}");
        assert!((south - 180.0).abs() < 0.1, "south = {south}");
        assert!((west - 270.0).abs() < 0.1, "west = {west}");
    }

    #[test]
    fn bearing_matches_a_known_diagonal_and_is_not_symmetric() {
        // Two points 0.01° apart in both axes near 48° N: the course is not 45°
        // because a degree of longitude is shorter than a degree of latitude
        // (cos(48°) ≈ 0.669). Independently checkable: atan2 of the local
        // metre offsets.
        let a = LatLon::new(48.0, 11.0);
        let b = LatLon::new(48.01, 11.01);
        let bearing = bearing_deg(a, b);
        let expected = (0.01_f64 * 0.669_13).atan2(0.01_f64).to_degrees();
        assert!(
            (bearing - expected).abs() < 0.5,
            "bearing = {bearing}, expected ≈ {expected}"
        );
        // Reversed course is the opposite direction.
        let back = bearing_deg(b, a);
        assert!((back - (bearing + 180.0).rem_euclid(360.0)).abs() < 0.5);
    }

    #[test]
    fn zoom_zero_maps_the_origin_to_the_centre() {
        // At zoom 0 the world is one 256 px tile; (0, 0) is the centre.
        let (x, y) = latlon_to_world(LatLon::new(0.0, 0.0), 0);
        assert!((x - 128.0).abs() < 1e-6, "x = {x}");
        assert!((y - 128.0).abs() < 1e-6, "y = {y}");
    }

    #[test]
    fn projection_round_trips() {
        for &(lat, lon) in &[
            (0.0, 0.0),
            (47.5, 11.1),
            (-33.87, 151.21),
            (60.17, 24.94),
            (-MAX_LAT + 0.5, -179.0),
        ] {
            for zoom in [1u8, 5, 10, 16] {
                let (x, y) = latlon_to_world(LatLon::new(lat, lon), zoom);
                let back = world_to_latlon(x, y, zoom);
                assert!((back.lat - lat).abs() < 1e-9, "lat {lat} -> {}", back.lat);
                assert!((back.lon - lon).abs() < 1e-9, "lon {lon} -> {}", back.lon);
            }
        }
    }

    #[test]
    fn known_tile_for_munich() {
        // Munich (48.1374, 11.5755) at zoom 12 sits in tile (2179, 1421).
        // Verified independently against the standard OSM slippy-map formula.
        let (x, y) = latlon_to_world(LatLon::new(48.137_4, 11.575_5), 12);
        let (tx, ty) = (
            (x / TILE_SIZE).floor() as i64,
            (y / TILE_SIZE).floor() as i64,
        );
        assert_eq!((tx, ty), (2179, 1421));
    }

    #[test]
    fn compass_points_name_the_heading() {
        assert_eq!(compass_point(0.0), "N");
        assert_eq!(compass_point(359.0), "N");
        assert_eq!(compass_point(45.0), "NE");
        assert_eq!(compass_point(90.0), "E");
        assert_eq!(compass_point(180.0), "S");
        assert_eq!(compass_point(270.0), "W");
        assert_eq!(compass_point(-90.0), "W");
    }

    #[test]
    fn tile_range_clamps_to_the_pyramid() {
        // Requesting a viewport beyond the top-left clamps to tile 0/0.
        let (x0, y0, _, _) = tile_range(-500.0, -500.0, 100.0, 100.0, 0);
        assert_eq!((x0, y0), (0, 0));
        // At zoom 0 there is exactly one tile: the range collapses to (0,0).
        let (x0, y0, x1, y1) = tile_range(0.0, 0.0, 1000.0, 1000.0, 0);
        assert_eq!((x0, y0, x1, y1), (0, 0, 0, 0));
    }

    #[test]
    fn tile_range_covers_the_viewport() {
        // A 512x256 viewport starting at pixel 100 at zoom 3 touches tiles 0..=2.
        let (x0, y0, x1, y1) = tile_range(100.0, 0.0, 512.0, 256.0, 3);
        assert_eq!((x0, y0), (0, 0));
        assert_eq!((x1, y1), (2, 1));
    }

    #[test]
    fn haversine_is_reasonable() {
        // One degree of longitude at the equator is ~111.3 km.
        let d = haversine_m(LatLon::new(0.0, 0.0), LatLon::new(0.0, 1.0));
        assert!((d - 111_195.0).abs() < 500.0, "d = {d}");
    }
}
