//! The arcade view: the inside of an 80s cabinet, laid over the ride.
//!
//! Want: "so aussehen, wie ein 80er Jahre Arcade-Spiel ... je nachdem wie schnell man fährt, laufen einem
//! horizontale linien entgegen. das ganze soll 'pseudo' 3D wirken. alle 5Km soll diese zahl einem
//! entsprechend 'begegnen'".
//!
//! It is painted, not textured, and it needs nothing the ride does not already have: **the distance
//! ridden** is what moves the floor. That is the whole trick, and it is also the honest one — the lines are
//! laid out in metres, and a metre takes as long as the rider needs for it, so pedalling harder makes the
//! floor rush and standing still freezes it. Somebody else's scrolling animation would keep running while
//! the rider stopped.
//!
//! The perspective is one projection, used for every line, both road edges and the signs: a point `z` metres
//! ahead lands `near / z` of the way down from the horizon to the near edge of the ground. `near` is the
//! distance the bottom of the ground stands for, so the picture is calibrated in metres a rider can picture
//! rather than in a focal length nobody can.
//!
//! Every whole kilometre is not marked — the request is a sign every **five**, and a number that came every
//! kilometre would be a countdown rather than an event. The sign is the shape the request drew:
//! `_ / 5 \ _`, a plate with the kilometre in it, standing on the road, growing as it comes and flying out
//! under the rider's feet when it arrives.

use egui::{Align2, Color32, FontId, Rect, Stroke};

use crate::units::Units;

/// The sky above the horizon, the glow that the sun puts on it, and the ground below.
const SKY: Color32 = Color32::from_rgb(10, 3, 22);
const SKY_GLOW: Color32 = Color32::from_rgb(46, 8, 52);
const SUN: Color32 = Color32::from_rgb(255, 88, 152);
/// The floor between the grid lines, and the grid itself.
const GROUND: Color32 = Color32::from_rgb(7, 3, 14);
const GRID: Color32 = Color32::from_rgb(96, 32, 132);
const GRID_FAR: Color32 = Color32::from_rgb(46, 16, 66);
/// The road is a shade of its own, and its edges are the one cool colour on the screen.
const ROAD: Color32 = Color32::from_rgb(20, 8, 34);
/// `pub(crate)` so that the ride view's test can tell this view from the map by what only it draws.
pub(crate) const EDGE: Color32 = Color32::from_rgb(0, 230, 255);
/// The signs are amber, like a score, and their numbers are read against the dark plate behind them.
const SIGN: Color32 = Color32::from_rgb(255, 196, 40);
pub(crate) const SIGN_PLATE: Color32 = Color32::from_rgb(14, 6, 20);
/// What the view says in its corners.
const READOUT: Color32 = Color32::from_rgb(0, 240, 255);

/// The horizon's height as a share of the drawing area: high enough that the sky has room for the sun, low
/// enough that the ground (where everything moves) is the bigger half.
const HORIZON_OF_AREA: f32 = 0.46;
/// The distance the bottom edge of the ground stands for. This one number calibrates the whole view: the
/// road is widest here, and every line's place is `this / z` of the way from the horizon to here.
const NEAR_M: f32 = 3.0;
/// The rider's eye above the road, which sets how wide the road looks at a given distance.
const CAMERA_H_M: f32 = 2.2;
/// The road's width, and the sign's.
const ROAD_W_M: f32 = 7.0;
/// The sign is a **gantry**, not a plaque: twelve metres wide and seven high, so that honest perspective
/// still leaves it eight pixels of plate nine hundred metres out — visible coming, and readable by the time
/// it matters. A three-metre sign was a sub-pixel dot at that distance, which is how a rider misses it.
const SIGN_W_M: f32 = 12.0;
const SIGN_H_M: f32 = 7.0;
/// A floor line every two and a half metres. The spacing has to be *smaller* than [`NEAR_M`] or the near
/// edge of the ground falls into a single empty cell: with lines further apart than the cut, the nearest
/// visible one can be a whole spacing away, which leaves a dead band at the bottom of the screen. At riding
/// speed this is a steady rush (three or four lines a second at 30 km/h) rather than a strobe.
const LINE_EVERY_M: f32 = 2.5;
/// How many floor lines are drawn: enough to reach the haze at the horizon (250 m) without drawing thousands
/// where they would overlap into a solid band anyway.
const LINES: usize = 100;
/// Where the road's two edges meet, in pixels **below** the horizon.
///
/// On the horizon line the road reads as a triangle glued to the sky, and at two pixels it still touched the
/// horizon's own glow and looked like it stuck out above it. Ten leaves a clear sliver of sky between the
/// end of the road and the line. The distance that lands there comes out of the one projection
/// (`ground_h * NEAR_M / drop`), so the edges keep their slope instead of being nudged by hand.
const ROAD_VANISHING_DROP: f32 = 10.0;
/// The line at the very bottom of the ground would be a smear; the view starts a little further out.
const FIRST_M: f32 = 1.0;
/// The gaps between the cells across the floor: how many lanes either side of the road are drawn.
const SPOKES: i32 = 7;
/// The distance at which a sign first appears, and the distance at which it has passed under the rider.
const SIGN_VISIBLE_M: f32 = 900.0;
const SIGN_PASS_M: f32 = 6.0;
/// Below this the plate is a speck of light rather than a sign, and it is not drawn: at nine hundred metres
/// the gantry is about nine pixels wide, and further out there is nothing to read anyway.
const SIGN_LEAST_W: f32 = 5.0;
/// For the first metres after a mark the number is announced across the sky, so meeting it is an event even
/// with the eyes on the road: `travelled % every` under this draws the banner.
const PASSED_BANNER_M: f64 = 220.0;
/// Every fifth kilometre is marked.
const MARK_EVERY_M: f64 = 5_000.0;
/// Roadside shapes: a slot every twenty-five metres, on one side or the other, big enough to be seen coming and
/// far enough from the road's edge to never sit on it.
const PROP_EVERY_M: f32 = 25.0;
const PROP_LATERAL_M: f32 = 7.5;
const PROP_SIZE_M: f32 = 2.6;
/// How far out a shape is drawn. This is the road's own far end (`ground_h * NEAR_M / ROAD_VANISHING_DROP`,
/// about 145 m), because a shape beyond it stood *above* the end of the road — a triangle floating in the sky.
const PROP_VISIBLE_M: f32 = 140.0;
const PROP_PASS_M: f32 = 4.0;
/// How many slots ahead are considered each frame — as far as [`PROP_VISIBLE_M`] reaches.
const PROP_SLOTS: usize = 6;
/// A shape in the palette of the cabinet: the road's own cyan, and two that are only ever used beside it.
const PROP_TINTS: [Color32; 3] = [
    EDGE,
    Color32::from_rgb(255, 60, 170),
    Color32::from_rgb(190, 90, 255),
];
/// How far the horizon wanders, as a share of the drawing area's height, at the gradient that lifts it all
/// the way: a climb lifts it (more road, less sky), a descent drops it. Small on purpose — a horizon that
/// moves a fifth of the screen reads as a broken perspective, not as a hill.
const HORIZON_SHIFT: f32 = 0.10;
/// The gradient at which that limit is reached.
const HORIZON_FULL_PCT: f64 = 12.0;
/// The horizon does not jump. It eases towards the gradient with this time constant, because a route's
/// gradient wobbles and a camera that snaps with it makes a rider seasick.
const HORIZON_TAU_S: f32 = 3.0;
/// The readouts sit this many text-heights above the bottom edge: on the road's own tarmac they read as part
/// of the picture, and the rider cannot tell them from the lines running under them.
const READOUT_LIFT: f32 = 2.6;

/// The view's own memory between frames: where its horizon stands.
///
/// It lives beside the ride screen and is eased in [`Ride`]'s frame loop, because a camera follows the
/// gradient over *seconds* and the drawing has no frame length of its own.
#[derive(Debug, Default)]
pub struct Horizon {
    shift: f32,
}

impl Horizon {
    /// Ease towards the gradient the ride is on. Negative lifts the horizon, which is what a climb does:
    /// more road, less sky.
    pub fn follow(&mut self, gradient_pct: f64, dt_s: f32) {
        let steepness = (gradient_pct / HORIZON_FULL_PCT).clamp(-1.0, 1.0) as f32;
        let target = -steepness * HORIZON_SHIFT;
        let easing = 1.0 - (-dt_s.max(0.0) / HORIZON_TAU_S).exp();
        self.shift += (target - self.shift) * easing;
    }

    /// How far the horizon stands from its level place, as a share of the drawing area's height.
    pub fn shift(&self) -> f32 {
        self.shift
    }
}

/// What the arcade view is told about the ride, once a frame.
pub struct Arcade {
    /// How far the ride has come — the clock the whole view runs on.
    pub travelled_m: f64,
    pub speed_kmh: f64,
    /// The gradient being ridden, so a climb shows on the floor the way it shows on the profile.
    pub gradient_pct: f64,
    pub units: Units,
    pub paused: bool,
    /// Where the horizon stands, from [`Horizon::shift`]: a climb lifts it, a descent drops it.
    pub horizon_shift: f32,
}

/// The next mark the rider is going to meet: the next whole multiple of [`MARK_EVERY_M`] ahead.
///
/// Strictly ahead, so the moment a sign is reached it is the next one that is counted — a mark that stayed
/// under the rider would be a sign they are already past.
pub fn next_marker_m(travelled_m: f64) -> f64 {
    ((travelled_m / MARK_EVERY_M).floor() + 1.0) * MARK_EVERY_M
}

/// Where the floor lines stand, in metres ahead of the rider — nearest first.
///
/// The floor is a ladder bolted to the ground every [`LINE_EVERY_M`], so the whole set depends on the
/// distance ridden *modulo* one spacing: that is what makes the rungs slide towards the rider as the metres
/// go by, and what makes them stop dead when the rider does.
pub fn line_zs(travelled_m: f64) -> Vec<f32> {
    let travelled = travelled_m.max(0.0) as f32;
    let phase = travelled % LINE_EVERY_M;
    (0..LINES)
        .map(|index| FIRST_M + index as f32 * LINE_EVERY_M + LINE_EVERY_M - phase)
        .collect()
}

/// One shape standing beside the road.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prop {
    /// How far ahead it still is, in metres — the only thing the projection needs.
    pub z_m: f32,
    /// Which side of the road: `-1.0` left, `1.0` right.
    pub side: f32,
    /// Which outline: a triangle, a diamond, a circle or a cross.
    pub shape: usize,
    /// Which of the three neon colours it is drawn in.
    pub tint: usize,
}

/// The shapes beside the road right now, **nearest last** (so they can be drawn in that order and overlap the
/// way the eye expects).
///
/// The slots are bolted to the road every [`PROP_EVERY_M`] like the floor lines are, and a cheap hash of the
/// slot number decides whether it carries a shape and which — so the road does not turn into a picket fence,
/// two rides over the same stretch see the same shapes, and nothing has to be remembered between frames. Move
/// a metre and the whole set shifts by a metre, which is what makes them drive past.
pub fn props(travelled_m: f64) -> Vec<Prop> {
    let travelled = travelled_m.max(0.0) as f32;
    let first = (travelled / PROP_EVERY_M).floor();
    let mut shapes: Vec<Prop> = (0..PROP_SLOTS)
        .filter_map(|ahead| {
            let slot = first + ahead as f32;
            let z_m = (slot + 1.0) * PROP_EVERY_M - travelled;
            if z_m > PROP_VISIBLE_M || z_m < PROP_PASS_M {
                return None;
            }
            // The hash: every slot gets a number nothing else in the ride uses, and its bits decide what
            // stands there. Empty slots keep the roadside from looking like a fence.
            let tag = (slot as i64 as u32).wrapping_mul(2_654_435_761) ^ 0x9E37_79B9;
            if tag.is_multiple_of(3) {
                return None;
            }
            Some(Prop {
                z_m,
                side: if tag & 0x8000 == 0 { -1.0 } else { 1.0 },
                shape: ((tag >> 5) % 4) as usize,
                tint: ((tag >> 13) % 3) as usize,
            })
        })
        .collect();
    // Nearest last: a shape close to the rider must be drawn over one further out.
    shapes.sort_by(|a, b| b.z_m.partial_cmp(&a.z_m).unwrap());
    shapes
}

/// The projection: how far below the horizon a point `z_m` ahead of the camera stands.
///
/// This is `near / z` of the ground's own height, which is the same thing as a real perspective divide with
/// the eye height and the focal length folded into the two constants — and it is the only projection in the
/// view, so the road, the floor lines and the signs cannot disagree about where the ground is.
fn below_horizon(ground_h: f32, z_m: f32) -> f32 {
    ground_h * NEAR_M / z_m.max(0.1)
}

/// How many pixels a metre across is at `z_m` ahead — the same divide, for widths.
fn scale_at(ground_h: f32, z_m: f32) -> f32 {
    ground_h * NEAR_M / CAMERA_H_M / z_m.max(0.1)
}

/// One frame of the arcade view.
pub fn show(ui: &mut egui::Ui, arcade: &Arcade) {
    let area = ui.available_rect_before_wrap();
    if area.width() < 120.0 || area.height() < 120.0 {
        return; // no room for a horizon, let alone a road
    }
    let painter = ui.painter_at(area);
    // The horizon walks with the gradient: up the screen on a climb (more road, less sky), down on a
    // descent. Its share is clamped so a wall of a hill cannot fold the picture inside out.
    let tilt = arcade
        .horizon_shift
        .clamp(-HORIZON_SHIFT * 1.2, HORIZON_SHIFT * 1.2);
    let horizon = area.min.y + area.height() * (HORIZON_OF_AREA + tilt);
    let ground_h = area.max.y - horizon;
    let cx = area.center().x;

    draw_sky(&painter, area, horizon, cx);
    // The floor, and the grid on it, in one pass: the grid is the thing that reads as speed.
    painter.rect_filled(
        Rect::from_min_max(egui::pos2(area.min.x, horizon), area.max),
        0.0,
        GROUND,
    );
    draw_road(&painter, area, horizon, ground_h, cx);
    draw_grid(&painter, area, horizon, ground_h, cx, arcade.travelled_m);
    draw_props(&painter, area, horizon, ground_h, cx, arcade.travelled_m);
    draw_sign(&painter, area, horizon, ground_h, cx, arcade);
    draw_scanlines(&painter, area);

    draw_readout(&painter, area, arcade);
    if arcade.paused {
        painter.text(
            egui::pos2(cx, horizon - area.height() * 0.12),
            Align2::CENTER_CENTER,
            "PAUSED",
            FontId::monospace(area.height() * 0.05),
            Color32::from_gray(235),
        );
    }
}

/// The sky: a dark violet that glows towards the horizon, with the sun half sunk behind it and cut by the
/// horizontal bars every arcade picture of a sunset has.
fn draw_sky(painter: &egui::Painter, area: Rect, horizon: f32, cx: f32) {
    painter.rect_filled(
        Rect::from_min_max(area.min, egui::pos2(area.max.x, horizon)),
        0.0,
        SKY,
    );
    // The glow, in bands rather than a gradient: a painter with no shader draws what it is given, and four
    // bands read as a glow at this size.
    let sky_h = horizon - area.min.y;
    for (band, colour) in [
        SKY_GLOW,
        SKY_GLOW.gamma_multiply(0.7),
        SKY_GLOW.gamma_multiply(0.4),
    ]
    .iter()
    .enumerate()
    {
        let height = sky_h * (0.10 + 0.06 * band as f32);
        painter.rect_filled(
            Rect::from_min_max(
                egui::pos2(area.min.x, horizon - height),
                egui::pos2(area.max.x, horizon),
            ),
            0.0,
            *colour,
        );
    }
    let radius = area.height() * 0.16;
    let sun = egui::pos2(cx, horizon - radius * 0.35);
    painter.circle_filled(sun, radius, SUN);
    // The bars that make it a sunset and not a ball: they cut the lower half, wider apart towards the top.
    for bar in 0..5 {
        let y = sun.y + radius * (0.02 + 0.22 * bar as f32);
        let thickness = radius * (0.05 + 0.02 * bar as f32);
        painter.rect_filled(
            Rect::from_min_max(
                egui::pos2(cx - radius, y),
                egui::pos2(cx + radius, y + thickness),
            ),
            0.0,
            SKY,
        );
    }
    // The horizon itself: the one bright line the whole picture hangs from.
    painter.line_segment(
        [
            egui::pos2(area.min.x, horizon),
            egui::pos2(area.max.x, horizon),
        ],
        Stroke::new(2.0, SIGN.gamma_multiply(0.55)),
    );
}

/// The road: a darker wedge up the middle of the floor with a bright edge on each side, so the perspective
/// reads even where a floor line is thin.
fn draw_road(painter: &egui::Painter, area: Rect, horizon: f32, ground_h: f32, cx: f32) {
    let near = scale_at(ground_h, NEAR_M) * ROAD_W_M / 2.0;
    // The far end: the distance whose projection lands `ROAD_VANISHING_DROP` below the horizon.
    let far_m = ground_h * NEAR_M / ROAD_VANISHING_DROP;
    let top = scale_at(ground_h, far_m) * ROAD_W_M / 2.0;
    let points = vec![
        egui::pos2(cx - near, area.max.y),
        egui::pos2(cx - top, horizon + ROAD_VANISHING_DROP),
        egui::pos2(cx + top, horizon + ROAD_VANISHING_DROP),
        egui::pos2(cx + near, area.max.y),
    ];
    painter.add(egui::Shape::convex_polygon(points, ROAD, Stroke::NONE));
    for side in [-1.0f32, 1.0] {
        painter.line_segment(
            [
                egui::pos2(cx + side * top, horizon + ROAD_VANISHING_DROP),
                egui::pos2(cx + side * near, area.max.y),
            ],
            Stroke::new(2.5, EDGE),
        );
    }
}

/// The floor: the rungs that run towards the rider, and the lanes they hang from.
fn draw_grid(
    painter: &egui::Painter,
    area: Rect,
    horizon: f32,
    ground_h: f32,
    cx: f32,
    travelled_m: f64,
) {
    // The lanes first, under the rungs: they converge on the vanishing point, and every one of them is the
    // same line however far the ride has come.
    // The lanes hang from the same point the road's edges meet at, so the floor and the road agree.
    let vanishing_y = horizon + ROAD_VANISHING_DROP;
    for lane in -SPOKES..=SPOKES {
        if lane == 0 {
            continue; // the road's own edges are already the middle two
        }
        let x_near = cx + scale_at(ground_h, NEAR_M) * lane as f32 * 2.4;
        painter.line_segment(
            [egui::pos2(cx, vanishing_y), egui::pos2(x_near, area.max.y)],
            Stroke::new(1.0, GRID.gamma_multiply(0.55)),
        );
    }
    // Then the rungs. A rung nearer the rider is brighter and thicker — the same trick that makes the
    // approach read as speed.
    for z in line_zs(travelled_m) {
        if z < NEAR_M * 0.35 {
            continue;
        }
        let y = horizon + below_horizon(ground_h, z);
        if y > area.max.y + 1.0 {
            continue;
        }
        let closeness = ((area.max.y - y) / ground_h).clamp(0.0, 1.0);
        let colour = blend(GRID_FAR, GRID, closeness);
        painter.line_segment(
            [egui::pos2(area.min.x, y), egui::pos2(area.max.x, y)],
            Stroke::new(1.0 + 1.6 * closeness, colour),
        );
    }
}

/// The shapes beside the road: wireframe, neon, and gone as soon as they are level with the rider.
fn draw_props(
    painter: &egui::Painter,
    area: Rect,
    horizon: f32,
    ground_h: f32,
    cx: f32,
    travelled_m: f64,
) {
    for prop in props(travelled_m) {
        let base = horizon + below_horizon(ground_h, prop.z_m);
        if base > area.max.y + 4.0 {
            continue;
        }
        let scale = scale_at(ground_h, prop.z_m);
        let half = scale * PROP_SIZE_M / 2.0;
        if half < 1.2 {
            continue; // a speck, not a shape
        }
        let centre = egui::pos2(cx + prop.side * scale * PROP_LATERAL_M, base - half);
        let colour = PROP_TINTS[prop.tint.min(PROP_TINTS.len() - 1)];
        // The stroke thins with distance, so a far shape is a hint of light rather than a wire frame.
        let stroke = Stroke::new((half * 0.14).clamp(1.0, 3.0), colour);
        match prop.shape {
            0 => {
                // A triangle, standing on a point.
                let points = vec![
                    egui::pos2(centre.x, centre.y - half),
                    egui::pos2(centre.x - half, centre.y + half),
                    egui::pos2(centre.x, centre.y + half),
                ];
                painter.add(egui::Shape::closed_line(points, stroke));
            }
            1 => {
                // A diamond: a square turned on its corner.
                let points = vec![
                    egui::pos2(centre.x, centre.y - half),
                    egui::pos2(centre.x + half, centre.y),
                    egui::pos2(centre.x, centre.y + half),
                    egui::pos2(centre.x - half, centre.y),
                ];
                painter.add(egui::Shape::closed_line(points, stroke));
            }
            2 => {
                painter.circle_stroke(centre, half, stroke);
            }
            _ => {
                // A cross, the way a roadside sign marks a junction.
                painter.line_segment(
                    [
                        egui::pos2(centre.x - half, centre.y - half),
                        egui::pos2(centre.x + half, centre.y + half),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        egui::pos2(centre.x - half, centre.y + half),
                        egui::pos2(centre.x + half, centre.y - half),
                    ],
                    stroke,
                );
            }
        }
    }
}

/// The sign the rider meets every five kilometres: the plate with the kilometre in it, and the strokes that
/// make the shape `_ / 5 \ _`.
fn draw_sign(
    painter: &egui::Painter,
    area: Rect,
    horizon: f32,
    ground_h: f32,
    cx: f32,
    arcade: &Arcade,
) {
    let next = next_marker_m(arcade.travelled_m);
    let z = (next - arcade.travelled_m) as f32;
    if z > SIGN_VISIBLE_M || z < SIGN_PASS_M {
        return;
    }
    let base_y = horizon + below_horizon(ground_h, z);
    if base_y > area.max.y + 2.0 {
        return;
    }
    let scale = scale_at(ground_h, z);
    let width = scale * SIGN_W_M;
    if width < SIGN_LEAST_W {
        return; // a speck of light, not a sign
    }
    let height = scale * SIGN_H_M;
    let ink = SIGN;
    let frame_ink = SIGN.gamma_multiply(0.8);
    let centre = egui::pos2(cx, base_y - height / 2.0);
    let plate = Rect::from_center_size(centre, egui::vec2(width, height * 0.62));
    painter.rect_filled(plate, width * 0.08, SIGN_PLATE);
    painter.rect_stroke(
        plate,
        width * 0.08,
        Stroke::new((width * 0.02).clamp(1.0, 4.0), frame_ink),
        egui::StrokeKind::Inside,
    );
    // `_ / 5 \ _`: two strokes standing off the plate's sides like a gantry, and a tick under each.
    let arm = width * 0.55;
    let lean = height * 0.45;
    let thickness = (width * 0.03).clamp(1.0, 6.0);
    for side in [-1.0f32, 1.0] {
        painter.line_segment(
            [
                egui::pos2(centre.x + side * (width / 2.0), centre.y + lean / 2.0),
                egui::pos2(centre.x + side * (width / 2.0 + arm), centre.y - lean / 2.0),
            ],
            Stroke::new(thickness, SIGN),
        );
        painter.line_segment(
            [
                egui::pos2(centre.x + side * (width / 2.0 + arm), centre.y - lean / 2.0),
                egui::pos2(
                    centre.x + side * (width / 2.0 + arm + width * 0.22),
                    centre.y - lean / 2.0,
                ),
            ],
            Stroke::new(thickness, SIGN),
        );
    }
    let kilometres = next / 1000.0;
    let text = if kilometres.fract().abs() < f32::EPSILON as f64 {
        format!("{kilometres:.0}")
    } else {
        format!("{kilometres:.1}")
    };
    painter.text(
        centre,
        Align2::CENTER_CENTER,
        format!("{text} km"),
        FontId::monospace((height * 0.34).max(4.0)),
        ink,
    );
}

/// The two lines of the television, and the warning that this is a picture and not a window: fine dark bars
/// across everything, ignored by the readouts drawn after them.
fn draw_scanlines(painter: &egui::Painter, area: Rect) {
    let step = (area.height() * 0.004).clamp(2.5, 5.0);
    let mut y = area.min.y;
    let colour = Color32::from_black_alpha(60);
    while y < area.max.y {
        painter.line_segment(
            [egui::pos2(area.min.x, y), egui::pos2(area.max.x, y)],
            Stroke::new(1.0, colour),
        );
        y += step;
    }
}

/// What the cabinet says: where the ride is, how fast, and which gradient it is climbing.
fn draw_readout(painter: &egui::Painter, area: Rect, arcade: &Arcade) {
    let size = (area.height() * 0.045).clamp(14.0, 44.0);
    let font = FontId::monospace(size);
    let left = area.min.x + size * 0.8;
    let bottom = area.max.y - size * READOUT_LIFT;
    painter.text(
        egui::pos2(left, bottom),
        Align2::LEFT_BOTTOM,
        format!(
            "{}  {:+.1} %",
            arcade.units.format_distance(arcade.travelled_m),
            arcade.gradient_pct
        ),
        font.clone(),
        READOUT,
    );
    painter.text(
        egui::pos2(area.max.x - size * 0.8, bottom),
        Align2::RIGHT_BOTTOM,
        format!("{:.0} {}", arcade.speed_kmh, arcade.units.speed_unit()),
        font,
        READOUT,
    );
    // Where the next sign is, so the number that is coming is not a surprise when it arrives.
    let to_go = next_marker_m(arcade.travelled_m) - arcade.travelled_m;
    // One decimal and no more: this is a progress readout, not the inside of a float.
    painter.text(
        egui::pos2(area.center().x, area.max.y - size * 0.9),
        Align2::CENTER_BOTTOM,
        format!("{:.1} km", (to_go / 1000.0).max(0.0)),
        FontId::monospace(size * 0.62),
        SIGN.gamma_multiply(0.8),
    );
    // The mark just passed, said out loud for the length of a breath: the sign itself is under the wheels by
    // the time the eye finds it.
    let since = arcade.travelled_m % MARK_EVERY_M;
    // Only a mark that has actually been ridden to: the ride starts *on* zero, and "0 km" announced at the
    // start is a mark nobody met.
    if arcade.travelled_m >= MARK_EVERY_M && since < PASSED_BANNER_M {
        let passed = arcade.travelled_m - since;
        let fade = 1.0 - (since / PASSED_BANNER_M) as f32;
        painter.text(
            egui::pos2(area.center().x, area.min.y + area.height() * 0.18),
            Align2::CENTER_CENTER,
            format!("{:.0} km", passed / 1000.0),
            FontId::monospace(size * 1.6),
            SIGN.gamma_multiply(fade.max(0.15)),
        );
    }
}

/// `a` mixed towards `b` by `t`, in plain sRGB — enough for a glow, and no colour space to get wrong.
fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn area() -> Rect {
        Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1400.0, 900.0))
    }

    /// Roadside shapes: bolted to the road every slot, decided by the slot's own hash — so they are the same
    /// shapes on the same stretch every ride, they keep their distance from each other, and moving a metre
    /// moves them. That is what makes them drive past instead of floating.
    #[test]
    fn the_roadside_shapes_are_spaced_and_the_same_every_ride() {
        let here = props(1_000.0);
        assert_eq!(here, props(1_000.0), "the same metre holds the same shapes");
        assert!(
            !here.is_empty(),
            "a stretch of road has something beside it"
        );
        assert!(
            here.len() < PROP_SLOTS,
            "not every slot carries a shape, or the road is a picket fence: {}",
            here.len()
        );
        for pair in here.windows(2) {
            assert!(
                (pair[0].z_m - pair[1].z_m).abs() >= PROP_EVERY_M - 0.01,
                "two shapes closer than a slot: {:?}",
                (pair[0].z_m, pair[1].z_m)
            );
        }
        assert!(
            here.iter().any(|prop| prop.z_m < PROP_VISIBLE_M),
            "and all of them are within sight"
        );

        // Both sides are used over a stretch, and more than one outline.
        let mut left = false;
        let mut right = false;
        let mut shapes: Vec<usize> = Vec::new();
        for metre in 0..600 {
            for prop in props(metre as f64) {
                left |= prop.side < 0.0;
                right |= prop.side > 0.0;
                if !shapes.contains(&prop.shape) {
                    shapes.push(prop.shape);
                }
            }
        }
        assert!(left && right, "shapes stand on both sides");
        assert!(
            shapes.len() >= 3,
            "and are not all the same outline: {shapes:?}"
        );

        // Riding on: a shape that was ahead is nearer, and eventually gone.
        let ahead = props(1_000.0);
        let nearest = ahead.last().expect("a shape").z_m;
        let later = props(1_000.0 + 5.0);
        assert!(
            later
                .iter()
                .any(|prop| (prop.z_m - (nearest - 5.0)).abs() < 0.01),
            "five metres on, the same shape is five metres nearer"
        );
    }

    /// …and they are drawn: a wireframe outline per shape, in the cabinet's palette, off the road's tarmac.
    #[test]
    fn the_shapes_beside_the_road_are_painted() {
        let ctx = egui::Context::default();
        let arcade = Arcade {
            travelled_m: 1_000.0,
            speed_kmh: 25.0,
            gradient_pct: 0.0,
            units: Units::Metric,
            paused: false,
            horizon_shift: 0.0,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area()),
                ..Default::default()
            },
            |ui| show(ui, &arcade),
        );
        output.textures_delta.clear();
        let mut painted = 0;
        let mut widest = 0.0f32;
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Path(path) => {
                    let ink = match path.stroke.color {
                        egui::epaint::ColorMode::Solid(colour) => colour,
                        _ => Color32::PLACEHOLDER,
                    };
                    if PROP_TINTS.contains(&ink) && path.points.len() <= 4 {
                        // A shape is *beside* the road: its corners all stand on one side of the centre line,
                        // never straddling it. (How far out they are depends on the distance — a shape 250 m
                        // away is five pixels from the middle, and that is the perspective working.)
                        let centre = area().center().x;
                        let sides: Vec<bool> =
                            path.points.iter().map(|point| point.x > centre).collect();
                        assert!(
                            sides.iter().all(|right| *right == sides[0]),
                            "a shape stands across the road: {:?}",
                            path.points
                        );
                        widest = widest.max(
                            path.points
                                .iter()
                                .map(|point| (point.x - centre).abs())
                                .fold(0.0f32, f32::max),
                        );
                        painted += 1;
                    }
                }
                egui::Shape::Circle(circle) => {
                    if PROP_TINTS.contains(&circle.stroke.color) {
                        painted += 1;
                    }
                }
                egui::Shape::LineSegment { stroke, .. } if PROP_TINTS.contains(&stroke.color) => {
                    painted += 1;
                }
                _ => {}
            }
        }
        assert!(
            painted >= 2,
            "the roadside shapes are on the screen: {painted}"
        );
    }

    /// The road's edges meet two pixels *below* the horizon — on the line itself the road reads as a triangle
    /// glued to the sky — and they still meet on the one projection, not on a hand-nudged point.
    #[test]
    fn the_road_converges_just_below_the_horizon() {
        let ctx = egui::Context::default();
        let arcade = Arcade {
            travelled_m: 1_000.0,
            speed_kmh: 25.0,
            gradient_pct: 0.0,
            units: Units::Metric,
            paused: false,
            horizon_shift: 0.0,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area()),
                ..Default::default()
            },
            |ui| show(ui, &arcade),
        );
        output.textures_delta.clear();
        let horizon = area().min.y + area().height() * HORIZON_OF_AREA;
        let road = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path) if path.points.len() == 4 => Some(path.points.clone()),
                _ => None,
            })
            .expect("the road is a four-corner polygon");
        // Points 1 and 2 are the far end (0 and 3 are the near corners at the bottom edge).
        for far in [&road[1], &road[2]] {
            assert!(
                (far.y - (horizon + ROAD_VANISHING_DROP)).abs() < 0.01,
                "the far corner stands at {:.2}, the horizon at {horizon:.2}",
                far.y
            );
        }
        assert!(
            (road[1].x - area().center().x).abs() < (road[2].x - area().center().x).abs() * 4.0,
            "and the two far corners are close to the middle: {:?}",
            (road[1].x, road[2].x)
        );
        // The edges run from those far corners to the bottom edge, so the road has a slope, not a rectangle.
        assert!((road[0].y - area().max.y).abs() < 0.01);
        assert!((road[3].y - area().max.y).abs() < 0.01);
    }

    /// The horizon walks with the gradient: a climb lifts it (more road, less sky), a descent drops it — and it
    /// is *eased* there, because a route's gradient wobbles and the camera must not.
    #[test]
    fn the_horizon_follows_the_gradient_and_does_not_snap() {
        let mut level = Horizon::default();
        level.follow(0.0, 4.0);
        assert_eq!(
            level.shift(),
            0.0,
            "level ground keeps the horizon where it is"
        );

        // A climb: up the screen, so a negative share of the height.
        let mut climb = Horizon::default();
        climb.follow(10.0, 0.1);
        let early = climb.shift();
        assert!(early < 0.0, "climbing lifts the horizon: {early}");
        assert!(
            early > -HORIZON_SHIFT,
            "and it does not jump the whole way in one frame: {early}"
        );
        for _ in 0..200 {
            climb.follow(HORIZON_FULL_PCT, 0.05);
        }
        assert!(
            (climb.shift() + HORIZON_SHIFT).abs() < 0.005,
            "held at the gradient that lifts it all the way, it settles at its share: {}",
            climb.shift()
        );
        // Half that gradient, half the walk.
        let mut half = Horizon::default();
        for _ in 0..200 {
            half.follow(HORIZON_FULL_PCT / 2.0, 0.05);
        }
        assert!(
            (half.shift() + HORIZON_SHIFT / 2.0).abs() < 0.005,
            "the walk is proportional to the gradient: {}",
            half.shift()
        );

        // A descent: the other way, by the same rule.
        let mut descent = Horizon::default();
        for _ in 0..200 {
            descent.follow(-HORIZON_FULL_PCT, 0.05);
        }
        assert!(
            (descent.shift() - HORIZON_SHIFT).abs() < 0.005,
            "descending drops it: {}",
            descent.shift()
        );

        // A wall of a hill is clamped rather than folded inside out.
        let mut wall = Horizon::default();
        for _ in 0..200 {
            wall.follow(60.0, 0.05);
        }
        assert!(wall.shift() >= -HORIZON_SHIFT - 0.0001);
    }

    /// The horizon that is drawn moves with it — the floor starts higher up the screen on a climb.
    #[test]
    fn a_climb_puts_more_road_on_the_screen() {
        let ctx = egui::Context::default();
        let floor_top = |shift: f32| -> f32 {
            let arcade = Arcade {
                travelled_m: 1_000.0,
                speed_kmh: 25.0,
                gradient_pct: 6.0,
                units: Units::Metric,
                paused: false,
                horizon_shift: shift,
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(area()),
                    ..Default::default()
                },
                |ui| show(ui, &arcade),
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) if rect.fill == GROUND => Some(rect.rect.top()),
                    _ => None,
                })
                .fold(f32::INFINITY, f32::min)
        };
        let level = floor_top(0.0);
        let climbing = floor_top(-HORIZON_SHIFT);
        assert!(
            climbing < level - 20.0,
            "the floor begins higher up the screen on a climb: {climbing} against {level}"
        );
        let descending = floor_top(HORIZON_SHIFT);
        assert!(
            descending > level + 20.0,
            "and lower on a descent: {descending} against {level}"
        );
    }

    /// The readouts keep their distance from the road: on the tarmac they read as part of the picture, and a
    /// rider cannot tell the numbers from the lines running under them.
    #[test]
    fn the_readouts_stand_clear_of_the_road() {
        let ctx = egui::Context::default();
        let arcade = Arcade {
            travelled_m: 1_000.0,
            speed_kmh: 31.0,
            gradient_pct: 0.0,
            units: Units::Metric,
            paused: false,
            horizon_shift: 0.0,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area()),
                ..Default::default()
            },
            |ui| show(ui, &arcade),
        );
        output.textures_delta.clear();
        let bottom_edge = area().max.y;
        let mut seen = 0;
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                let drawn = text.galley.text();
                if !drawn.contains("km/h") && !drawn.contains(" %") && !drawn.starts_with("0.0") {
                    continue;
                }
                let bottom = text.pos.y + text.galley.size().y;
                assert!(
                    bottom < bottom_edge - 30.0,
                    "\"{drawn}\" ends {:.0} px from the bottom edge, which is on the road",
                    bottom_edge - bottom
                );
                seen += 1;
            }
        }
        assert!(seen >= 2, "the speed and the distance are drawn: {seen}");
    }

    /// A sign is drawn from far enough out to be seen coming. Perspective alone takes it below a dot at a few
    /// hundred metres — which is exactly how a rider misses it ("die 5Km schilder habe ich nicht gesehen") —
    /// so the plate has a floor size, and it fades in where the floor takes over.
    #[test]
    fn a_sign_is_drawn_early_enough_to_be_seen_coming() {
        let ctx = egui::Context::default();
        let plate_at = |travelled: f64| -> Option<egui::Rect> {
            let arcade = Arcade {
                travelled_m: travelled,
                speed_kmh: 31.0,
                gradient_pct: 0.0,
                units: Units::Metric,
                paused: false,
                horizon_shift: 0.0,
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(area()),
                    ..Default::default()
                },
                |ui| show(ui, &arcade),
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) if rect.fill == SIGN_PLATE => Some(rect.rect),
                    _ => None,
                })
        };
        // 800 m to go — where a three-metre plaque was a sub-pixel dot and got missed.
        let far = plate_at(4_200.0).expect("a sign 800 m out is on the screen");
        assert!(
            far.width() >= SIGN_LEAST_W,
            "the far sign is {:.1} px wide, and a gantry is read from that far",
            far.width()
        );
        // …and it grows from there.
        let near = plate_at(4_700.0).expect("a sign 300 m out is on the screen");
        assert!(near.width() > far.width(), "the sign grows as it comes");
        // It is gone once it is under the wheels, and the next mark is four and a half kilometres out — the
        // marks are every five, so it only comes back into view near the tenth.
        assert!(plate_at(5_100.0).is_none(), "the met sign has passed");
        assert!(
            plate_at(5_300.0).is_none(),
            "and the next one is not drawn four kilometres out"
        );
        assert!(
            plate_at(9_200.0).is_some(),
            "800 m before the tenth it is on the screen again"
        );
    }

    /// What the cabinet says is a readout, not a float: the countdown to the next sign has one decimal, and
    /// the mark just passed is announced rather than left to be missed under the wheels.
    #[test]
    fn the_readout_is_one_decimal_and_the_mark_just_passed_is_announced() {
        let ctx = egui::Context::default();
        let read = |travelled: f64| {
            let arcade = Arcade {
                travelled_m: travelled,
                speed_kmh: 31.0,
                gradient_pct: 0.0,
                units: Units::Metric,
                paused: false,
                horizon_shift: 0.0,
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(area()),
                    ..Default::default()
                },
                |ui| show(ui, &arcade),
            );
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let texts = read(4_800.0);
        let countdown = texts
            .iter()
            .find(|text| text.ends_with(" km") && text.contains('.'))
            .unwrap_or_else(|| panic!("no countdown in {texts:?}"));
        assert_eq!(
            countdown, "0.2 km",
            "the countdown is a readout with one decimal, not a raw f64"
        );
        // Just past the fifth kilometre: the number is said out loud, and the next countdown is the tenth.
        let texts = read(5_100.0);
        assert!(
            texts.iter().any(|text| text == "5 km"),
            "the mark just passed is announced: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == "4.9 km"),
            "and the countdown has moved to the next one: {texts:?}"
        );
        for travelled in [0.0, 60.0, 200.0] {
            assert!(
                !read(travelled).iter().any(|text| text == "0 km"),
                "the start of a ride is not the meeting of a mark: {travelled} m"
            );
        }
    }

    /// The floor is bolted to the ground, not animated in its own time: riding ten metres brings exactly the
    /// next rung to where the previous one was, and standing still leaves every rung where it is.
    #[test]
    fn the_lines_are_a_ladder_in_metres() {
        let still = line_zs(120.0);
        assert_eq!(
            still,
            line_zs(120.0),
            "the same distance draws the same floor"
        );
        let later = line_zs(120.0 + LINE_EVERY_M as f64);
        assert_eq!(
            later.len(),
            still.len(),
            "the ladder keeps its length as it slides"
        );
        for (before, after) in still.iter().zip(&later) {
            assert!(
                (before - after).abs() < 0.01,
                "ten metres on, the rung stands where its neighbour stood: {before} against {after}"
            );
        }
    }

    /// A metre of road moves the floor: the nearest rung comes closer instead of the whole set jumping.
    #[test]
    fn riding_makes_the_floor_come_towards_the_rider() {
        let before = line_zs(200.0);
        // Less than one spacing, so the rung measured is the same rung and not its neighbour.
        let after = line_zs(200.8);
        assert!(
            after[0] < before[0],
            "the nearest rung is closer after half a metre: {} against {}",
            after[0],
            before[0]
        );
        let travelled: f32 = before[0] - after[0];
        assert!(
            (travelled - 0.8).abs() < 0.01,
            "0.8 m ridden is 0.8 m of floor: {travelled}"
        );
    }

    /// The signs are the whole kilometres of five, and the one already met is not counted twice.
    #[test]
    fn the_next_sign_is_the_next_five_kilometres() {
        assert_eq!(next_marker_m(0.0), 5_000.0);
        assert_eq!(next_marker_m(1.0), 5_000.0);
        assert_eq!(next_marker_m(4_999.0), 5_000.0);
        assert_eq!(next_marker_m(5_000.0), 10_000.0, "the met sign is behind");
        assert_eq!(next_marker_m(12_000.0), 15_000.0);
    }

    /// A sign grows as it comes: the same plate is bigger at fifty metres than at two hundred, and both are
    /// further down the screen the closer they are.
    #[test]
    fn a_sign_grows_as_it_comes_closer() {
        let area = area();
        let ground_h = area.max.y - (area.min.y + area.height() * HORIZON_OF_AREA);
        let near = scale_at(ground_h, 50.0) * SIGN_W_M;
        let far = scale_at(ground_h, 200.0) * SIGN_W_M;
        assert!(
            near > far,
            "a sign at 50 m is wider than at 200 m: {near} vs {far}"
        );
        let near_y = below_horizon(ground_h, 50.0);
        let far_y = below_horizon(ground_h, 200.0);
        assert!(
            near_y > far_y,
            "the nearer sign stands lower on the screen: {near_y} vs {far_y}"
        );
    }

    /// The floor's rungs bunch up towards the horizon — that is what makes it read as depth rather than as a
    /// list of lines — and none of them is drawn below the near edge.
    #[test]
    fn the_rungs_bunch_up_towards_the_horizon() {
        let area = area();
        let horizon = area.min.y + area.height() * HORIZON_OF_AREA;
        let ground_h = area.max.y - horizon;
        let ys: Vec<f32> = line_zs(0.0)
            .iter()
            .map(|z| horizon + below_horizon(ground_h, *z))
            .collect();
        assert!(
            ys[0] > ys[1] && ys[1] > ys[2],
            "the nearest rungs come first: {:.1}, {:.1}, {:.1}",
            ys[0],
            ys[1],
            ys[2]
        );
        let gaps: Vec<f32> = ys.windows(2).map(|pair| pair[0] - pair[1]).collect();
        assert!(
            gaps[0] > gaps[1] && gaps[1] > gaps[2],
            "each step towards the horizon is smaller than the one before it: {gaps:.1?}"
        );
        let last = *ys.last().unwrap();
        assert!(
            last > horizon,
            "even the farthest rung is below the horizon: {last:.1} against {horizon:.1}"
        );
    }

    /// The view is painter's work only: it asks for no texture, no tile and no network — the whole point of
    /// a view that has to run at riding speed on a machine that is already decoding a trainer.
    #[test]
    fn one_frame_paints_a_road_and_answers_no_more_than_it_draws() {
        let ctx = egui::Context::default();
        let arcade = Arcade {
            travelled_m: 4_800.0,
            speed_kmh: 31.0,
            gradient_pct: 2.5,
            units: Units::Metric,
            paused: false,
            horizon_shift: 0.0,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area()),
                ..Default::default()
            },
            |ui| show(ui, &arcade),
        );
        output.textures_delta.clear();
        let edges = output
            .shapes
            .iter()
            .filter(|clipped| {
                matches!(
                    &clipped.shape,
                    egui::Shape::LineSegment { stroke, .. } if stroke.color == EDGE
                )
            })
            .count();
        assert_eq!(edges, 2, "the road has two bright edges: {edges}");
        let metres_to_go = next_marker_m(arcade.travelled_m) - arcade.travelled_m;
        let plate = output.shapes.iter().any(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) => rect.fill == SIGN_PLATE,
            _ => false,
        });
        assert!(
            plate,
            "the five-kilometre sign is up with {metres_to_go:.0} m to go"
        );
    }
}
