//! The distance bar: what a ride on a training profile shows in place of a map.
//!
//! A profile's track is a straight line with no place behind it, so a map would be a picture of
//! nothing. What the rider wants instead is the session in its plainest form: how far along it is,
//! where the kilometres fall, where the finish is — and, once a reference ride exists on the same
//! profile, where *that* ride was when this one was here. The ghost a route ride gets as a ring on
//! the map is the same idea, drawn on a line instead of on the ground. The rider's arrow and the
//! ghost's ring both stand *above* the line with their tips on it, so the line and its kilometres
//! stay the readable part and "where I am" is what pokes out over the top.

use egui::{Align2, Color32, FontId, Rect, Stroke};

use crate::ui::ghost::CASING;
use crate::ui::minimap::{self, Ghost, MiniMap};
use crate::units::Units;

/// The road the ride runs along, and the ticks on it.
const ROAD: Color32 = Color32::from_rgb(58, 62, 70);
const TICK: Color32 = Color32::from_gray(150);
/// The arrow that means "you": the map's own marker blue, so "where I am" is one signal in both
/// views.
const YOU: Color32 = Color32::from_rgb(25, 70, 210);
// What the ring and the rider's arrow are cased in — the pale tone borrowed from the one owner of the
// ghost ([`crate::ui::ghost`], see the import above), so all three views case their marks alike.
const BAR_H: f32 = 22.0;
const SIDE_M: f32 = 46.0;
/// The rider's arrow and the ghost's ring hang **above** the line, with the arrow's tip on it: the
/// line and the kilometres under it stay readable, and "where I am" is the one thing poking out
/// over the top.
const MARK_H: f32 = 14.0;
const MARK_W: f32 = 7.0;
/// The ghost's ring, standing on the line the way the arrow does.
const RING_R: f32 = 7.0;
/// The kilometre captions hang under the line with this much air, at a size meant to be read off the
/// bike rather than from the screen's edge — the bar's job is to be legible while pedalling.
const LABEL_GAP: f32 = 10.0;
const LABEL_SIZE: f32 = 17.0;
/// A caption smaller than this is not worth reading off the bike, and this number has drifted down
/// before — so it is checked where it is written rather than in a test that has to be remembered.
const _: () = assert!(
    LABEL_SIZE >= 15.0,
    "the kilometre captions have to be readable from the bike"
);
/// The two numbers at the sides — what is ridden of what total on the left, what is left on the
/// right. They share the captions' baseline under the line and are the biggest thing on the bar
/// after the arrow, because they are what a rider reads with one glance down.
const SIDE_SIZE: f32 = 20.0;
/// A caption smaller than this is not worth reading off the bike, and this number has drifted down
/// before — so it is checked where it is written rather than in a test that has to be remembered.
const _: () = assert!(
    SIDE_SIZE >= 18.0,
    "the side numbers have to be readable from the bike"
);
/// Two labels closer than this run into each other, so every other one is dropped. Kept in step with
/// the caption size: bigger numbers need more room between them.
const LABEL_GAP_PX: f32 = LABEL_SIZE * 3.2;
/// The two numbers at the sides get a row of their own, one clear step below the kilometre captions:
/// they are the biggest thing on the bar, and on the captions' own line they crowded the ticks near
/// the ends.
const VALUE_GAP: f32 = 14.0;

/// What the bar draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    pub total_m: f64,
    /// How far this ride has come.
    pub position_m: f64,
    /// Where the reference ride was at this moment, when there is one.
    pub ghost_m: Option<f64>,
    pub units: Units,
    /// The route's own colour (`[map] route_color`), so the ghost is the same colour here as it is
    /// on the map.
    pub route_color: Color32,
}

/// The spacing of the labelled ticks: the round distance — 200 m, then 1, 2, 5, 10, 20, 50 km —
/// whose count comes closest to ten labels. So a 5 km session and a 100 km session both read at a
/// glance, and the numbers stay round.
pub fn tick_step_m(total_m: f64) -> f64 {
    const CANDIDATES: [f64; 8] = [
        200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0, 20_000.0, 50_000.0,
    ];
    if !total_m.is_finite() || total_m <= 0.0 {
        return 1_000.0;
    }
    let mut best = CANDIDATES[0];
    let mut best_miss = f64::INFINITY;
    for step in CANDIDATES {
        let labels = total_m / step;
        let miss = (labels - 10.0).abs();
        if miss < best_miss {
            best_miss = miss;
            best = step;
        }
    }
    best
}

/// Where along the bar a distance sits, `0..=1`. A distance past the end stays at the end: a ride
/// that ran over its own route — or a reference that finished before this ride did — has nowhere
/// further to point.
pub fn fraction(at_m: f64, total_m: f64) -> f32 {
    if !total_m.is_finite() || total_m <= 0.0 || !at_m.is_finite() {
        return 0.0;
    }
    (at_m / total_m).clamp(0.0, 1.0) as f32
}

/// The caption for a tick: whole kilometres, or one decimal when the step is finer than the unit —
/// a route a kilometre long gets a dozen ticks, and rounding them all to "0" says nothing.
fn tick_label(at_m: f64, step_m: f64) -> String {
    if step_m < 1_000.0 {
        format!("{:.1}", at_m / 1000.0)
    } else {
        format!("{:.0}", at_m / 1000.0)
    }
}

/// Draw the bar into the space it is given. The rider's arrow is drawn last, so a ghost that has
/// been overtaken never hides where the rider is.
///
/// A ride that has a **place** behind it gets the route's own shape instead of the line: a real route is not
/// straight, and a bar that draws it as one says the wrong thing about it. `map` is the ride's
/// [`crate::ui::minimap::MiniMap`] when there is one — the arcade view's corner picture, filling the view.
pub fn show(ui: &mut egui::Ui, bar: &Bar, map: Option<&MiniMap>) {
    let area = ui.available_rect_before_wrap();
    let painter = ui.painter_at(area);
    if let Some(map) = map {
        show_map(&painter, area, bar, map);
        return;
    }

    let left = area.min.x + SIDE_M;
    let right = area.max.x - SIDE_M;
    // The line sits where it puts what is drawn *around* its middle: the marker's height above it,
    // and the road with the captions below it. Worked out from the pieces rather than nudged by eye,
    // so it stays centred in whatever space the ride view hands over if any of them changes.
    let above = MARK_H;
    let below = BAR_H + LABEL_GAP + LABEL_SIZE + VALUE_GAP + SIDE_SIZE;
    let y = area.center().y - (below - above) / 2.0 + BAR_H / 2.0;
    if right - left < 80.0 {
        return; // no room for a line, let alone the numbers
    }
    let track = Rect::from_min_max(
        egui::pos2(left, y - BAR_H / 2.0),
        egui::pos2(right, y + BAR_H / 2.0),
    );
    painter.rect_filled(track, 6.0, ROAD);

    // The numbers at the sides are the bar's headline, and they get the line's own ends: the left one
    // begins where the line begins, the right one ends where the line ends — anchored to the area's
    // edges they looked like they belonged to the window, not to the ride. They sit on their own row
    // below the kilometre captions, because on that row they crowded the ticks near the ends.
    let baseline = track.max.y + LABEL_GAP;
    let value_top = baseline + LABEL_SIZE + VALUE_GAP;
    let (left_text, right_text) = value_texts(bar);

    // The kilometres. The step comes from the profile's length, the captions are thinned out when the
    // ticks end up too close for their text.
    let step = tick_step_m(bar.total_m);
    let step_px = (right - left) * (step / bar.total_m).min(1.0) as f32;
    let every = ((LABEL_GAP_PX / step_px.max(1.0)).ceil() as usize).max(1);
    let mut at = 0.0;
    let mut index = 0usize;
    while at <= bar.total_m + 1e-6 {
        let x = left + (right - left) * fraction(at, bar.total_m);
        painter.line_segment(
            [egui::pos2(x, track.min.y), egui::pos2(x, track.max.y)],
            Stroke::new(1.0, TICK),
        );
        if index.is_multiple_of(every) && at > 0.0 && at < bar.total_m {
            painter.text(
                egui::pos2(x, baseline),
                Align2::CENTER_TOP,
                tick_label(at, step),
                FontId::proportional(LABEL_SIZE),
                TICK,
            );
        }
        at += step;
        index += 1;
    }

    // The finish: a heavier tick and nothing else. Its word is gone — the number at the line's end
    // already says what the end is, and two things in one place is one thing too many.
    painter.line_segment(
        [
            egui::pos2(right, track.min.y - 6.0),
            egui::pos2(right, track.max.y + 6.0),
        ],
        Stroke::new(2.0, TICK),
    );

    // The reference ride, in the route's own colour, cased so it reads wherever it stands. It hangs
    // over the line the way the rider's arrow does, so the two are read the same way — and when the
    // two coincide, the arrow is drawn on top of it.
    let line = track.min.y;
    if let Some(ghost_m) = bar.ghost_m {
        let x = left + (right - left) * fraction(ghost_m, bar.total_m);
        crate::ui::ghost::ring(
            &painter,
            egui::pos2(x, line - RING_R - 1.0),
            RING_R,
            bar.route_color,
        );
    }

    // The rider: an arrow with its tip on the line, pointing down at where the ride is.
    let x = left + (right - left) * fraction(bar.position_m, bar.total_m);
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(x, line),
            egui::pos2(x - MARK_W, line - MARK_H),
            egui::pos2(x + MARK_W, line - MARK_H),
        ],
        YOU,
        Stroke::new(1.0, CASING),
    ));

    // The row below the captions, each number at its own end of the line: what a rider reads with one
    // glance down.
    painter.text(
        egui::pos2(left, value_top),
        Align2::LEFT_TOP,
        left_text,
        FontId::proportional(SIDE_SIZE),
        Color32::from_gray(225),
    );
    painter.text(
        egui::pos2(right, value_top),
        Align2::RIGHT_TOP,
        right_text,
        FontId::proportional(SIDE_SIZE),
        Color32::from_gray(225),
    );
}

/// The two numbers the view is read for: what is ridden of what total on the left, what is left on the right.
///
/// One owner for the words, because both pictures write them — the bar at its line's ends, the map under
/// itself.
fn value_texts(bar: &Bar) -> (String, String) {
    let ridden = bar.units.format_distance(bar.position_m);
    let total = bar.units.format_distance(bar.total_m);
    // What is left, without the words: the numbers are the view's own language, and "to go" was one more
    // thing to read while pedalling.
    let left = format!("{ridden} / {total}");
    let right = bar
        .units
        .format_distance((bar.total_m - bar.position_m).max(0.0));
    (left, right)
}

/// The route's own shape, **filling the view**: the same picture the arcade keeps in its corner, drawn at the
/// size of the screen because that is what a rider asked for when he chose a real route — a bar says how far,
/// the shape says where.
///
/// The plate keeps the route's proportions and grows until the room is used: a ride that is longer than it is
/// wide is a wide plate, not a squashed one. The numbers keep their row underneath, so the view still answers
/// "how much is left" with one glance.
fn show_map(painter: &egui::Painter, area: Rect, bar: &Bar, map: &MiniMap) {
    let values_h = VALUE_GAP + SIDE_SIZE;
    let room = Rect::from_min_max(
        egui::pos2(area.min.x + SIDE_M, area.min.y),
        egui::pos2(area.max.x - SIDE_M, area.max.y - values_h),
    );
    if room.width() < 40.0 || room.height() < 40.0 {
        return; // no room for a shape, let alone the numbers
    }
    let extents = map.extents();
    let (wide, tall) = (extents.x.max(0.001), extents.y.max(0.001));
    let scale = (room.width() / wide).min(room.height() / tall);
    let plate = Rect::from_center_size(room.center(), egui::vec2(wide * scale, tall * scale));
    minimap::draw(
        painter,
        plate,
        map,
        &MAP_SKIN,
        bar.ghost_m.map(|at_m| Ghost {
            at_m,
            colour: bar.route_color,
        }),
    );

    let (left_text, right_text) = value_texts(bar);
    let top = area.max.y - values_h + VALUE_GAP;
    painter.text(
        egui::pos2(area.min.x + SIDE_M, top),
        Align2::LEFT_TOP,
        left_text,
        FontId::proportional(SIDE_SIZE),
        Color32::from_gray(225),
    );
    painter.text(
        egui::pos2(area.max.x - SIDE_M, top),
        Align2::RIGHT_TOP,
        right_text,
        FontId::proportional(SIDE_SIZE),
        Color32::from_gray(225),
    );
}

/// How the route's shape is painted here: the app's own palette, not the arcade's neon — the part behind the
/// rider in the rider's blue (the same signal as the bar's arrow), the part ahead in the grey the bar's line
/// wears.
///
/// **No plate and no edge**: the shape stands on the page itself. A plate is what a corner map needs (it sits
/// over a picture), and here it only drew a lighter box around a route that fills the view anyway. The lines
/// are heavier than the corner's and the rider's dot is bigger, because this is the whole screen and not a
/// thumbnail.
const MAP_SKIN: minimap::Skin = minimap::Skin {
    plate: None,
    edge: None,
    ahead: TICK,
    behind: YOU,
    behind_width: 5.0,
    ahead_width: 3.5,
    dot: YOU,
    dot_ring: CASING,
    dot_radius: 10.0,
    pad: 14.0,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::profile::ElevationProfile;

    /// A frame of the bar, drawn through a bare `egui::Context` — no window, no GPU.
    fn draw(bar: &Bar) -> egui::FullOutput {
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(900.0, 400.0),
                )),
                ..Default::default()
            },
            |ui| show(ui, bar, None),
        );
        output.textures_delta.clear();
        output
    }

    /// The same frame, but with a route that has a place behind it.
    fn draw_with(bar: &Bar, map: &MiniMap) -> egui::FullOutput {
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(900.0, 400.0),
                )),
                ..Default::default()
            },
            |ui| show(ui, bar, Some(map)),
        );
        output.textures_delta.clear();
        output
    }

    /// A route with a place: 300 m north and then 300 m east, a sample every ten metres — a square shape, so
    /// "keeps the route's proportions" is something a test can be wrong about.
    fn square_route() -> ElevationProfile {
        let metres_per_degree_lat = 111_132.0f64;
        let metres_per_degree_lon = metres_per_degree_lat * 48.0f64.to_radians().cos();
        let mut profile = ElevationProfile::default();
        for step in 0..=60 {
            let metres = f64::from(step) * 10.0;
            let (north, east) = if metres <= 300.0 {
                (metres, 0.0)
            } else {
                (300.0, metres - 300.0)
            };
            profile.samples.push(crate::route::profile::ProfileSample {
                distance_m: metres,
                elevation_m: 0.0,
                gradient_pct: 0.0,
                segment: 0,
                latlon: crate::geo::LatLon {
                    lat: 48.0 + north / metres_per_degree_lat,
                    lon: 11.0 + east / metres_per_degree_lon,
                },
                elapsed_s: None,
            });
        }
        profile
    }

    /// The same street twice: 300 m north, a 25 m turn at the far end, and then back down the very same
    /// street. Every sample of the way back sits exactly on the way out — the case the ridden half's
    /// transparency is for, because without it one direction covers the other and the rider cannot see that he
    /// is riding over his own line.
    ///
    /// The turn is there because a route that is *exactly* straight has no width at all, and a plate of no
    /// width has nothing to draw in.
    fn out_and_back_route() -> ElevationProfile {
        let metres_per_degree_lat = 111_132.0f64;
        let metres_per_degree_lon = metres_per_degree_lat * 48.0f64.to_radians().cos();
        let mut legs: Vec<(f64, f64)> =
            (0..=30).map(|step| (f64::from(step) * 10.0, 0.0)).collect();
        legs.extend([(300.0, 12.5), (300.0, 25.0), (300.0, 12.5)]);
        legs.extend((0..=30).map(|step| (300.0 - f64::from(step) * 10.0, 0.0)));

        let mut profile = ElevationProfile::default();
        let mut travelled = 0.0;
        let mut previous: Option<(f64, f64)> = None;
        for (north, east) in legs {
            if let Some((last_north, last_east)) = previous {
                travelled += ((north - last_north).powi(2) + (east - last_east).powi(2)).sqrt();
            }
            previous = Some((north, east));
            profile.samples.push(crate::route::profile::ProfileSample {
                distance_m: travelled,
                elevation_m: 0.0,
                gradient_pct: 0.0,
                segment: 0,
                latlon: crate::geo::LatLon {
                    lat: 48.0 + north / metres_per_degree_lat,
                    lon: 11.0 + east / metres_per_degree_lon,
                },
                elapsed_s: None,
            });
        }
        profile
    }

    /// The road, found by its colour — the one filled band the bar paints.
    fn road_rect(output: &egui::FullOutput) -> Rect {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == ROAD => Some(rect.rect),
                _ => None,
            })
            .expect("the road is painted")
    }

    /// Every word the bar painted, as `(font size, drawn rectangle)` — so the tests can argue about
    /// where the numbers ended up instead of about the constants that put them there.
    fn texts(output: &egui::FullOutput) -> Vec<(f32, Rect)> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.job.sections[0].format.font_id.size,
                    text.visual_bounding_rect(),
                )),
                _ => None,
            })
            .collect()
    }

    fn bar(ghost_m: Option<f64>) -> Bar {
        Bar {
            total_m: 20_000.0,
            position_m: 5_000.0,
            ghost_m,
            units: Units::Metric,
            route_color: Color32::from_rgb(230, 60, 60),
        }
    }

    /// The route's track as it was drawn: every point of both halves, so a test can measure the shape
    /// instead of the constants that placed it.
    fn track(output: &egui::FullOutput) -> Vec<egui::Pos2> {
        let ink = MAP_SKIN.behind_ink();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path)
                    if matches!(path.stroke.color, egui::epaint::ColorMode::Solid(colour)
                        if colour == ink || colour == MAP_SKIN.ahead) =>
                {
                    Some(path.points.clone())
                }
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// The shape's box on screen: what the track covers.
    fn shape_box(output: &egui::FullOutput) -> Rect {
        let points = track(output);
        assert!(points.len() > 2, "the route is drawn: {points:?}");
        Rect::from_points(&points)
    }

    /// The points of **one half** of the line, found by the ink it is painted in.
    fn half(output: &egui::FullOutput, colour: Color32) -> Vec<egui::Pos2> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path)
                    if matches!(path.stroke.color, egui::epaint::ColorMode::Solid(c) if c == colour) =>
                {
                    Some(path.points.clone())
                }
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// The ink the ridden half is painted in, as the painter works it out.
    fn behind_ink() -> Color32 {
        MAP_SKIN.behind_ink()
    }

    /// Where in the frame a half was painted, in paint order — what is laid down last is what the rider sees.
    fn painted_at(output: &egui::FullOutput, colour: Color32) -> Option<usize> {
        output.shapes.iter().position(|clipped| {
            matches!(&clipped.shape, egui::Shape::Path(path)
                if matches!(path.stroke.color, egui::epaint::ColorMode::Solid(c) if c == colour))
        })
    }

    /// The ridden part of the picture lies **over** the whole track and lets it show through — that is what a
    /// route that comes back down its own street is read for: the way out was ridden, the way home is the same
    /// street, and both are the same pixels. So the ridden colour has to be the *last* thing laid over the
    /// line, and it has to be transparent: painted first, or painted solid, one of the two would hide the
    /// other and the picture would say something untrue about the ride.
    #[test]
    fn the_ridden_half_lies_over_the_track_and_lets_it_show_through() {
        let profile = out_and_back_route();
        let mut map = MiniMap::of(&profile).expect("a route with a place has a shape");
        // 150 m down the way back: the way out is ridden, the rest of the way back is still ahead, and the two
        // lie on exactly the same points of the map.
        let at = profile
            .at_distance(500.0)
            .expect("a reading on the way back");
        map.place(at.latlon, at.distance_m);

        let output = draw_with(&bar(None), &map);
        let ahead_at = painted_at(&output, MAP_SKIN.ahead).expect("the whole track is painted");
        let behind_at = painted_at(&output, behind_ink()).expect("the ridden part is painted");
        assert!(
            behind_at > ahead_at,
            "the ridden part is painted over the track: index {behind_at} against {ahead_at}"
        );

        // 25 % transparent — so what it covers shows through, and by the same token nothing is hidden.
        let alpha = match output.shapes[behind_at].shape {
            egui::Shape::Path(ref path) => match path.stroke.color {
                egui::epaint::ColorMode::Solid(colour) => f32::from(colour.a()) / 255.0,
                ref other => panic!("the ridden half has a plain colour: {other:?}"),
            },
            ref other => panic!("the ridden half is a line: {other:?}"),
        };
        assert!(
            (alpha - 0.75).abs() < 0.01,
            "the ridden line is 25 % transparent: alpha {alpha:.3}"
        );

        // And the two passes really are one street: the way back runs through points the way out is drawn in,
        // which is the case all of this is for.
        let ridden = half(&output, behind_ink());
        let ahead = half(&output, MAP_SKIN.ahead);
        let shared = ahead
            .iter()
            .filter(|point| {
                ridden
                    .iter()
                    .any(|other| (*other - **point).length() < 0.01)
            })
            .count();
        assert!(
            shared > 2,
            "the way back lies on the way out ({shared} points shared)"
        );
    }

    /// A ride with a **place** behind it is drawn as the route's own shape, filling the view — the bar's line
    /// would be a straight line through a route that is not straight. It stands **on the page**, with no plate
    /// and no edge of its own, and the numbers keep their row underneath.
    #[test]
    fn a_route_with_a_place_is_drawn_as_its_own_shape() {
        let profile = square_route();
        let mut map = MiniMap::of(&profile).expect("a route with a place has a shape");
        map.place(profile.samples[30].latlon, 300.0);

        let output = draw_with(&bar(None), &map);
        let shape = shape_box(&output);

        // It uses the room: the numbers' row is the only thing left under it, and it is centred. The track
        // keeps the plate's own padding off the edges, so what is *drawn* is the inner box.
        let room_h = 400.0 - (VALUE_GAP + SIDE_SIZE) - 2.0 * MAP_SKIN.pad;
        assert!(
            (shape.height() - room_h).abs() < 4.0,
            "the shape fills the room's height: {} against {room_h}",
            shape.height()
        );
        assert!(
            (shape.center().x - 450.0).abs() < 2.0,
            "and stands in the middle of the view: {:?}",
            shape.center()
        );
        // 300 m north and 300 m east is a square: the shape keeps the route's proportions.
        assert!(
            (shape.width() - shape.height()).abs() < 4.0,
            "the shape keeps the route's own proportions: {:?}",
            shape.size()
        );

        // No plate and no edge: the route stands on the page itself.
        assert!(
            !output.shapes.iter().any(|clipped| matches!(
                &clipped.shape,
                egui::Shape::Rect(rect)
                    if rect.rect.intersects(shape) && rect.rect.area() > shape.area() * 0.8
            )),
            "no plate behind the shape"
        );

        // The numbers are still there, in their own row under the shape.
        let numbers: Vec<Rect> = texts(&output)
            .into_iter()
            .filter(|(size, _)| (size - SIDE_SIZE).abs() < 0.5)
            .map(|(_, rect)| rect)
            .collect();
        assert_eq!(numbers.len(), 2, "the two numbers: {numbers:?}");
        for rect in &numbers {
            assert!(
                rect.min.y >= shape.max.y,
                "the numbers stand under the shape: {rect:?} against {shape:?}"
            );
        }

        // And the bar is gone: this view is the shape now, not a line through it.
        assert!(
            !output.shapes.iter().any(|clipped| matches!(
                &clipped.shape,
                egui::Shape::Rect(rect) if rect.fill == ROAD && rect.rect.width() > 200.0
            )),
            "no bar under a route that has a shape of its own"
        );
    }

    /// The reference ride is drawn on the shape too — a ring in the route's own colour where that ride was
    /// when this one is here, the same mark the bar hangs over its line. Without a reference there is no ring,
    /// and the ring is never where the rider is.
    #[test]
    fn the_reference_ride_is_a_ring_on_the_shape() {
        let profile = square_route();
        let mut map = MiniMap::of(&profile).expect("a shape");
        map.place(profile.samples[45].latlon, 450.0);

        let rings = |output: &egui::FullOutput| -> Vec<egui::Pos2> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Circle(circle) if circle.stroke.color == bar(None).route_color => {
                        Some(circle.center)
                    }
                    _ => None,
                })
                .collect()
        };

        let without = draw_with(&bar(None), &map);
        assert!(
            rings(&without).is_empty(),
            "no reference ride, no ring: {:?}",
            rings(&without)
        );

        let with = draw_with(&bar(Some(300.0)), &map);
        let ring = rings(&with);
        assert_eq!(ring.len(), 1, "one ring, where the reference was: {ring:?}");

        // The rider is at 450 m and the reference at 300 m — the corner of the route, not the dot.
        let dot = with
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) if circle.fill == MAP_SKIN.dot => Some(circle.center),
                _ => None,
            })
            .expect("the rider's dot");
        assert!(
            (ring[0] - dot).length() > 5.0,
            "the ring is not the rider: {:?} against {dot:?}",
            ring[0]
        );
        assert!(
            shape_box(&with).expand(2.0).contains(ring[0]),
            "and it stands on the route: {:?}",
            ring[0]
        );
    }

    /// The ticks are round distances, about ten of them, whatever the session's length.
    #[test]
    fn the_ticks_are_round_and_about_ten_of_them() {
        assert_eq!(tick_step_m(5_000.0), 500.0);
        assert_eq!(tick_step_m(20_000.0), 2_000.0);
        assert_eq!(tick_step_m(40_000.0), 5_000.0);
        assert_eq!(tick_step_m(100_000.0), 10_000.0);
        assert_eq!(tick_step_m(1_000.0), 200.0);
        for total in [5_000.0, 10_000.0, 20_000.0, 40_000.0, 100_000.0] {
            let labels = total / tick_step_m(total);
            assert!(
                (5.0..=20.0).contains(&labels),
                "{total} km gives {labels} labels"
            );
        }
        // A nonsense length does not make a nonsense step.
        assert_eq!(tick_step_m(0.0), 1_000.0);
        assert_eq!(tick_step_m(f64::NAN), 1_000.0);
    }

    /// A distance sits where it should, and anything past the end stays at the end.
    #[test]
    fn a_position_maps_onto_the_bar_and_clamps_at_its_ends() {
        assert_eq!(fraction(0.0, 20_000.0), 0.0);
        assert_eq!(fraction(5_000.0, 20_000.0), 0.25);
        assert_eq!(fraction(20_000.0, 20_000.0), 1.0);
        assert_eq!(fraction(30_000.0, 20_000.0), 1.0, "past the end is the end");
        assert_eq!(fraction(-5.0, 20_000.0), 0.0);
        assert_eq!(
            fraction(5_000.0, 0.0),
            0.0,
            "a route of nothing has no position"
        );
    }

    /// The rider's arrow stands above the line with its single tip touching it: the line itself
    /// stays clear, and the direction of travel is read at a glance.
    #[test]
    fn the_marker_stands_above_the_line_and_points_down_at_it() {
        let output = draw(&bar(None));
        let road = road_rect(&output);
        let arrow = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path) if path.points.len() == 3 && path.fill == YOU => {
                    Some(path.points.clone())
                }
                _ => None,
            })
            .expect("the rider's arrow is painted");

        let lowest =
            arrow.iter().copied().fold(
                arrow[0],
                |low, point| if point.y > low.y { point } else { low },
            );
        assert!(
            (lowest.y - road.min.y).abs() < 0.5,
            "the tip sits on the line: {lowest:?} vs the line at {}",
            road.min.y
        );
        assert_eq!(
            arrow.iter().filter(|point| point.y < lowest.y).count(),
            2,
            "one tip, two corners above it: {arrow:?}"
        );
        assert!(
            arrow.iter().all(|point| point.y <= road.min.y + 0.5),
            "the whole arrow is above the line: {arrow:?}"
        );
    }

    /// The ghost's ring hangs over the line too, standing on it rather than lying on the road.
    #[test]
    fn the_ghost_ring_stands_above_the_line() {
        let output = draw(&bar(Some(3_000.0)));
        let road = road_rect(&output);
        let ring = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) if circle.radius >= 6.0 => Some(circle),
                _ => None,
            })
            .expect("the ring is painted");

        assert!(
            ring.center.y < road.min.y,
            "the ring is above the line: {:?} vs {}",
            ring.center,
            road.min.y
        );
        let bottom = ring.center.y + ring.radius;
        assert!(
            (bottom - road.min.y).abs() < 2.0,
            "and it stands on it, not floating: bottom at {bottom}, line at {}",
            road.min.y
        );
    }

    /// **Every** word on the bar sits under the line — the kilometre captions and the two numbers at
    /// the sides alike. The space over the line belongs to the marker, and this is an invariant, not a
    /// check of the captions that happened to exist when it was written: it walks all the text the
    /// bar paints, against the *drawn* road rather than the constant, so anything added above the
    /// line fails here.
    #[test]
    fn nothing_textual_sits_on_or_above_the_line() {
        let output = draw(&bar(Some(3_000.0)));
        let road = road_rect(&output);
        let lines = texts(&output);

        assert!(lines.len() >= 4, "the bar writes its numbers: {lines:?}");
        for (size, drawn) in &lines {
            assert!(
                drawn.min.y >= road.max.y + 8.0,
                "text at {drawn:?} ({size} px) crowds the line (its bottom is {})",
                road.max.y
            );
        }
        // The two families are the ones the code says, and both are readable from the bike.
        assert!(
            lines.iter().any(|(size, _)| *size == LABEL_SIZE),
            "the kilometre captions: {lines:?}"
        );
        assert!(
            lines.iter().any(|(size, _)| *size == SIDE_SIZE),
            "the side numbers: {lines:?}"
        );
    }

    /// What the bar draws hangs around the middle of the space it was given — the marker above the
    /// line, the road and the captions below it — so it does not read as having slid off the centre.
    /// The check is on everything the bar painted, so it follows the drawing rather than the sum I
    /// did in my head when I placed the line.
    #[test]
    fn the_whole_bar_sits_in_the_middle_of_its_space() {
        let output = draw(&bar(None));
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 400.0));
        let drawn = output
            .shapes
            .iter()
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .filter(|rect| rect.is_positive())
            .fold(Rect::NOTHING, |all, rect| all.union(rect));

        let centre = drawn.center().y;
        assert!(
            (centre - area.center().y).abs() < 3.0,
            "the bar's middle is at {centre}, the space's at {}",
            area.center().y
        );
    }

    /// The two headline numbers sit at the line's own ends — the left one where the line begins, the
    /// right one where it ends — and on their own row under the kilometre captions.
    #[test]
    fn the_side_numbers_sit_at_the_lines_ends() {
        let output = draw(&bar(None));
        let road = road_rect(&output);
        let all = texts(&output);
        let sides: Vec<Rect> = all
            .iter()
            .filter(|(size, _)| *size == SIDE_SIZE)
            .map(|(_, rect)| *rect)
            .collect();
        assert_eq!(
            sides.len(),
            2,
            "the ridden/total pair and what is left: {all:?}"
        );

        let left_side = sides
            .iter()
            .min_by(|a, b| a.min.x.total_cmp(&b.min.x))
            .unwrap();
        let right_side = sides
            .iter()
            .max_by(|a, b| a.min.x.total_cmp(&b.min.x))
            .unwrap();
        // A glyph's ink starts a hair inside its layout box, so "at the end" means within a couple of
        // pixels: the ink is what the eye compares, which is why it is what gets measured here.
        const AT_THE_END: f32 = 2.0;
        assert!(
            (left_side.min.x - road.min.x).abs() <= AT_THE_END,
            "the left number begins where the line begins: {left_side:?} vs {}",
            road.min.x
        );
        assert!(
            (right_side.max.x - road.max.x).abs() <= AT_THE_END,
            "the right number ends where the line ends: {right_side:?} vs {}",
            road.max.x
        );

        let captions_top = all
            .iter()
            .filter(|(size, _)| *size == LABEL_SIZE)
            .map(|(_, rect)| rect.min.y)
            .fold(f32::INFINITY, f32::min);
        assert!(
            captions_top.is_finite(),
            "the kilometre captions are painted"
        );
        for side in &sides {
            assert!(
                side.min.y >= captions_top + 4.0,
                "the headline row sits below the captions: {side:?} vs {captions_top}"
            );
        }
    }

    /// Nothing the bar writes runs into anything else, and nothing is glued to the edge of the space it
    /// was handed — the two things that made the first version look wrong on screen.
    #[test]
    fn the_numbers_neither_overlap_nor_touch_the_edge() {
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 400.0));
        for total_m in [5_000.0, 20_000.0, 40_000.0, 100_000.0] {
            for position in [0.0, 0.37, 1.0] {
                let mut shaped = bar(None);
                shaped.total_m = total_m;
                shaped.position_m = total_m * position;
                let rects: Vec<Rect> = texts(&draw(&shaped))
                    .into_iter()
                    .map(|(_, rect)| rect)
                    .collect();

                for (index, rect) in rects.iter().enumerate() {
                    assert!(
                        area.contains_rect(*rect),
                        "a number at {rect:?} is outside the bar's space ({total_m} m, {position})"
                    );
                    for other in &rects[index + 1..] {
                        assert!(
                            !rect.intersects(*other),
                            "two numbers overlap at {total_m} m / {position}: {rect:?} and {other:?}"
                        );
                    }
                }
            }
        }
    }

    /// A tick finer than a kilometre carries a decimal: rounding a dozen of them to "0" says nothing.
    #[test]
    fn a_tick_under_a_kilometre_carries_a_decimal() {
        assert_eq!(tick_label(2_000.0, 2_000.0), "2");
        assert_eq!(tick_label(20_000.0, 10_000.0), "20");
        assert_eq!(tick_label(200.0, 200.0), "0.2");
        assert_eq!(tick_label(800.0, 200.0), "0.8");
    }

    /// The bar paints its road and its ticks, and the ghost appears exactly when there is one — the
    /// ring is the one circle shape in the picture, and where the map draws it for a route ride, the
    /// bar draws it for a profile.
    #[test]
    fn the_ghost_is_drawn_only_when_there_is_one() {
        let without = draw(&bar(None));
        let with = draw(&bar(Some(5_000.0)));
        let circles = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter(|clipped| matches!(clipped.shape, egui::Shape::Circle(_)))
                .count()
        };
        assert_eq!(circles(&without), 0, "no reference, no ring");
        assert!(circles(&with) >= 2, "the ring is drawn cased and coloured");
        assert!(
            !without.shapes.is_empty(),
            "the road and the ticks are painted"
        );
    }
}
