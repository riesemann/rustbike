//! The shape of a ride's route in its own box: the picture the arcade view keeps in its corner, and the
//! picture the distance view fills its screen with.
//!
//! **One owner for the geometry** — the flattening of the track into a box, where the rider stands on it, and
//! where the line is split between ridden and ahead — and **one painter** with the colours handed in: the
//! arcade paints its corner in its own neon, the distance view in the app's palette, and neither can end up
//! with a different shape from the other.
//!
//! What the picture says, and nothing else: **where the rider is**, and **how much of the route is behind**.

use egui::{Color32, Rect, Stroke};

use crate::geo::LatLon;
use crate::route::profile::ElevationProfile;

/// Metres in a degree of latitude, for flattening a track into its own box. Longitude is scaled by the
/// cosine of the route's own latitude, so the shape is the shape a map shows.
const METRES_PER_DEGREE_LAT: f64 = 111_132.0;

/// A ride's track flattened into its own box, with where the rider is on it.
///
/// Built **once**, when the ride starts, and afterwards only told where the rider is: the shape does not
/// change, and measuring the route again every frame would be a projection a frame for a picture nobody
/// looks at twice.
///
/// The track is north-up — x west to east, y south to north — because what a corner map is read for is the
/// shape of the ride and how much of it is left, not which way the handlebars point.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MiniMap {
    /// The track in its own box: the longer side spans `0…1`.
    track: Vec<egui::Pos2>,
    /// How far along the route each of those points is, in metres — the same coordinate the ride counts in,
    /// so "behind" and "ahead" can be told apart by distance and not by looking for the nearest point (an
    /// out-and-back route passes the same place twice, and the nearest point is then the wrong one).
    distances: Vec<f64>,
    /// How much of that box the track fills, so a corner can keep the route's proportions.
    extents: egui::Vec2,
    /// Where the rider stands, in the same box, and how far that is along the route.
    position: egui::Pos2,
    travelled_m: f64,
    /// The corner the track was flattened from and the span it was divided by, so a later position lands in
    /// the same box: west and south in degrees, and the span in metres.
    west: f64,
    south: f64,
    metres_per_degree_lon: f64,
    span_m: f64,
}

impl MiniMap {
    /// Flatten a ride's track into a map, or `None` when there is no shape to draw.
    ///
    /// Whether a ride *should* have one is the caller's question — a built-in session's generated line is a
    /// straight line across fields that mean nothing, which is why its map chip is disabled too.
    pub fn of(profile: &ElevationProfile) -> Option<Self> {
        if profile.samples.len() < 2 {
            return None;
        }
        let (mut south, mut north) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut west, mut east) = (f64::INFINITY, f64::NEG_INFINITY);
        for sample in &profile.samples {
            south = south.min(sample.latlon.lat);
            north = north.max(sample.latlon.lat);
            west = west.min(sample.latlon.lon);
            east = east.max(sample.latlon.lon);
        }
        let metres_per_degree_lon =
            METRES_PER_DEGREE_LAT * ((south + north) / 2.0).to_radians().cos();
        let width_m = (east - west) * metres_per_degree_lon;
        let height_m = (north - south) * METRES_PER_DEGREE_LAT;
        // One span for both axes, so the proportions are the route's own — and a route that stands still (a
        // single point, or a file with two identical ones) has no box to draw at all.
        let span_m = width_m.max(height_m);
        if span_m <= 1.0 {
            // A route that stands still — a single point, or a file with two identical ones — has no box.
            return None;
        }
        let mut minimap = Self {
            track: Vec::with_capacity(profile.samples.len()),
            distances: Vec::with_capacity(profile.samples.len()),
            extents: egui::Vec2::ZERO,
            position: egui::Pos2::ZERO,
            travelled_m: 0.0,
            west,
            south,
            metres_per_degree_lon,
            span_m,
        };
        for sample in &profile.samples {
            let point = minimap.project(sample.latlon);
            minimap.extents = minimap.extents.max(egui::vec2(point.x, point.y));
            minimap.track.push(point);
            minimap.distances.push(sample.distance_m);
        }
        if let Some(first) = profile.samples.first() {
            minimap.place(first.latlon, 0.0);
        }
        Some(minimap)
    }

    /// Where the rider stands now, in the same box — and how far along the route that is, so the drawn line
    /// can tell what is behind from what is ahead.
    pub fn place(&mut self, latlon: LatLon, travelled_m: f64) {
        self.position = self.project(latlon);
        self.travelled_m = travelled_m;
    }

    /// The route's own box: the width and height of the track in units of its longer side.
    pub fn extents(&self) -> egui::Vec2 {
        self.extents
    }

    /// The track point at `distance_m` along the route — the sample at or before it, so a reference ride can
    /// be marked where it was when this one is here.
    pub fn point_at(&self, distance_m: f64) -> egui::Pos2 {
        if self.track.is_empty() {
            return egui::Pos2::ZERO;
        }
        let index = self
            .distances
            .partition_point(|distance| *distance <= distance_m)
            .saturating_sub(1);
        self.track[index]
    }

    /// How many track points lie behind the rider: the line is split there.
    fn ridden_upto(&self) -> usize {
        self.distances
            .partition_point(|distance| *distance <= self.travelled_m)
    }

    fn project(&self, latlon: LatLon) -> egui::Pos2 {
        egui::pos2(
            (((latlon.lon - self.west) * self.metres_per_degree_lon) / self.span_m) as f32,
            (((latlon.lat - self.south) * METRES_PER_DEGREE_LAT) / self.span_m) as f32,
        )
    }
}

/// A **reference ride** on the map: a ring where that ride was when this one is here.
///
/// The distance is the map's own coordinate, so the ring lands on the track the way the rider's dot does —
/// the same mark the bar hangs over its line and the map draws on the ground.
pub struct Ghost {
    pub at_m: f64,
    pub colour: Color32,
}

/// How a map is painted: **the colours are the view's own, the shape is not**.
pub struct Skin {
    /// The plate the route is drawn on, and the edge that plate wears — `None` for a view that draws the
    /// route straight onto its own page (the distance view does, the arcade's corner keeps a plate).
    pub plate: Option<Color32>,
    pub edge: Option<Color32>,
    /// The route ahead of the rider, and the part already ridden.
    pub ahead: Color32,
    pub behind: Color32,
    /// How thick those two halves are.
    pub behind_width: f32,
    pub ahead_width: f32,
    /// The rider's dot, and the ring that keeps it readable on the line it stands on.
    pub dot: Color32,
    pub dot_ring: Color32,
    pub dot_radius: f32,
    /// The air between the plate's edge and the track.
    pub pad: f32,
}

/// How opaque the ridden half is drawn — **25 % transparent**, over the whole track. The thing a rider wants
/// to see is that he is riding *over* his own line: he covered the way out, the route is the same street back,
/// and the two are the same pixels. So the ridden half lies on top, and it lets what it covers show through —
/// the route stays readable under it instead of one of the two colours owning the street.
const BEHIND_ALPHA: f32 = 0.75;

impl Skin {
    /// The ink the ridden half is actually painted in: [`Skin::behind`], 25 % transparent.
    ///
    /// Its own method because the painter and the tests have to agree about it — a test that looks for the
    /// solid tone would find nothing, and would pass for the wrong reason.
    pub(crate) fn behind_ink(&self) -> Color32 {
        self.behind.gamma_multiply(BEHIND_ALPHA)
    }
}

/// Paint the route into `plate`: the whole track with a dot where the rider is, and the line split there —
/// behind in [`Skin::behind`], ahead in [`Skin::ahead`]. The plate keeps the route's own proportions, so the
/// caller sizes it from [`MiniMap::extents`]. **The whole track is drawn first and the ridden part over it**
/// ([`BEHIND_ALPHA`]), which is what a route that comes back down its own street is read for: the rider sees
/// himself on the way home riding over the line he made on the way out.
///
/// North is up and west is left, so a track coordinate lands directly in the plate — the y axis only has to
/// be turned round, because the screen counts downwards.
pub fn draw(
    painter: &egui::Painter,
    plate: Rect,
    map: &MiniMap,
    skin: &Skin,
    ghost: Option<Ghost>,
) {
    if let Some(fill) = skin.plate {
        painter.rect_filled(plate, 3.0, fill);
    }
    if let Some(edge) = skin.edge {
        painter.rect_stroke(plate, 3.0, Stroke::new(1.5, edge), egui::StrokeKind::Inside);
    }
    // A plate with **no** width is still a plate: a route that runs straight north and back is a vertical
    // line, and every point of it lands on the same x. Only a plate smaller than its own padding has nothing
    // to draw in.
    let inner = plate.shrink(skin.pad);
    if inner.width() < 0.0 || inner.height() < 0.0 {
        return;
    }
    let extents = map.extents();
    let box_units = egui::vec2(extents.x.max(0.001), extents.y.max(0.001));
    let at = |point: egui::Pos2| {
        egui::pos2(
            inner.min.x + (point.x / box_units.x) * inner.width(),
            inner.max.y - (point.y / box_units.y) * inner.height(),
        )
    };
    let dot = at(map.position);
    // The line is split at the rider: what is behind is drawn in the "done" tone, what is ahead dim — so the
    // plate says something even where the route leaves most of its own box empty. Both halves carry the dot's
    // own point, so they meet exactly under it rather than a sample apart.
    let upto = map.ridden_upto().min(map.track.len());
    let mapped = |points: &[egui::Pos2]| -> Vec<egui::Pos2> {
        points.iter().map(|point| at(*point)).collect()
    };
    // A half that has no length is not drawn: at the start of a ride nothing is behind, at its end nothing is
    // ahead, and a stroke from the dot to the dot is not a stroke.
    let drawn = |points: &[egui::Pos2]| points.len() > 1 && points.first() != points.last();
    let mut behind = mapped(&map.track[..upto]);
    behind.push(dot);
    let mut ahead = mapped(&map.track[upto..]);
    ahead.insert(0, dot);
    // **The whole track first, the ridden part over it** — and the ridden part is 25 % transparent
    // ([`Skin::behind_ink`]), so what it covers still reads under it: on a route that comes back down its own
    // street the rider sees himself riding *over* his own line, instead of one of the two colours owning the
    // street.
    if drawn(&ahead) {
        painter.add(egui::Shape::line(
            ahead,
            Stroke::new(skin.ahead_width, skin.ahead),
        ));
    }
    if drawn(&behind) {
        painter.add(egui::Shape::line(
            behind,
            Stroke::new(skin.behind_width, skin.behind_ink()),
        ));
    }
    // The reference ride, under the rider: where it was when this ride is here. Drawn first, so a ghost that
    // has been overtaken never hides where the rider is — the same order the bar keeps.
    if let Some(ghost) = ghost {
        crate::ui::ghost::ring(
            painter,
            at(map.point_at(ghost.at_m)),
            skin.dot_radius + 3.0,
            ghost.colour,
        );
    }
    // The rider: a bright dot with a dark ring, so it reads on the line it is standing on.
    painter.circle_filled(dot, skin.dot_radius, skin.dot);
    painter.circle_stroke(dot, skin.dot_radius, Stroke::new(1.0, skin.dot_ring));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ride(points: &[(f64, f64, f64)]) -> ElevationProfile {
        // (lat, lon, distance_m) — the same shape `MiniMap::of` reads: samples with a place and a distance.
        let mut profile = ElevationProfile::default();
        for (lat, lon, distance_m) in points {
            profile.samples.push(crate::route::profile::ProfileSample {
                distance_m: *distance_m,
                elevation_m: 0.0,
                gradient_pct: 0.0,
                segment: 0,
                latlon: LatLon {
                    lat: *lat,
                    lon: *lon,
                },
                elapsed_s: None,
            });
        }
        profile
    }

    /// The box is the route's own: a straight north-south ride is one unit tall and **no** width at all, and
    /// a ride that stands still has no box to draw.
    #[test]
    fn the_box_is_the_routes_own_shape() {
        let north_south = ride(&[(48.0, 11.0, 0.0), (48.01, 11.0, 1_100.0)]);
        let map = MiniMap::of(&north_south).expect("a ride with a place has a box");
        assert!(
            map.extents().y > 0.9,
            "the longer side spans one: {:?}",
            map.extents()
        );
        assert!(
            map.extents().x < 0.01,
            "and the other is as short as the route is: {:?}",
            map.extents()
        );

        let still = ride(&[(48.0, 11.0, 0.0), (48.0, 11.0, 0.0)]);
        assert!(
            MiniMap::of(&still).is_none(),
            "a ride that stands still has no shape"
        );
        let single = ride(&[(48.0, 11.0, 0.0)]);
        assert!(MiniMap::of(&single).is_none(), "nor does a single point");
    }

    /// The box is the ride's own shape: the whole track flattened into it with the longer side spanning the
    /// unit and the proportions kept, and the rider's dot starting where the ride does and ending at its end.
    ///
    /// The route is 300 m north and then 400 m at 30° — 646 m tall and 200 m wide, i.e. a fifth to a third of
    /// the box across — which is a shape a test can be wrong about.
    #[test]
    fn the_box_is_the_shape_of_the_route() {
        let (lat0, lon0) = (48.0f64, 11.0f64);
        let north = |metres: f64| metres / METRES_PER_DEGREE_LAT;
        let east = |metres: f64| metres / (METRES_PER_DEGREE_LAT * lat0.to_radians().cos());
        let profile = ride(&[
            (lat0, lon0, 0.0),
            (lat0 + north(300.0), lon0, 300.0),
            (
                lat0 + north(300.0) + north(400.0 * 30.0f64.to_radians().cos()),
                lon0 + east(400.0 * 30.0f64.to_radians().sin()),
                700.0,
            ),
        ]);
        let mut map = MiniMap::of(&profile).expect("a route gets a box");

        let extents = map.extents();
        assert!(
            (extents.y - 1.0).abs() < 0.01,
            "the longer side fills the box: {extents:?}"
        );
        assert!(
            (0.2..0.4).contains(&extents.x),
            "the shorter side keeps the route's proportions: {extents:?}"
        );
        assert!(
            map.track
                .iter()
                .all(|point| (0.0..=1.0).contains(&point.x) && (0.0..=1.0).contains(&point.y)),
            "every point of the track is inside the box"
        );
        assert!(
            map.track.windows(2).any(|pair| pair[0].x < pair[1].x),
            "and the bend eastwards is in it"
        );

        // The dot starts at the start of the track and ends at its end.
        let start = map.position;
        assert!(
            start.x < 0.01 && start.y < 0.01,
            "the ride starts at the corner the track was measured from: {start:?}"
        );
        let last = profile.samples.last().expect("a track");
        map.place(last.latlon, last.distance_m);
        assert!(
            (map.position.x - extents.x).abs() < 0.01 && (map.position.y - extents.y).abs() < 0.01,
            "and ends at the other one: {:?}",
            map.position
        );
    }

    /// The line is split **at the rider**: the part behind is the track up to his own distance, and both
    /// halves carry his point, so they meet under the dot instead of a sample apart.
    #[test]
    fn the_line_is_split_where_the_rider_stands() {
        let profile = ride(&[
            (48.0, 11.0, 0.0),
            (48.01, 11.0, 1_100.0),
            (48.02, 11.0, 2_200.0),
        ]);
        let mut map = MiniMap::of(&profile).expect("a box");
        assert_eq!(
            map.ridden_upto(),
            1,
            "at the start only the first point is behind"
        );
        map.place(
            LatLon {
                lat: 48.015,
                lon: 11.0,
            },
            1_650.0,
        );
        assert_eq!(map.ridden_upto(), 2, "and halfway along, two of three");
    }
}
