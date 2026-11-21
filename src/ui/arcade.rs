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
//!
//! **The road follows the route.** Its course ahead is measured off the track the rider picked
//! ([`road_ahead`]: how far the road lies to the side, in metres, every four metres ahead), and it is cut
//! into cross-sections that the road, its edges, its lanes, the signs and the roadside
//! shapes are all drawn through — so the whole picture bends together, and a route that runs straight ahead
//! produces exactly the wedge it always did. The camera is the rider: "straight ahead" is the direction of
//! travel, so the picture *is* the turn rather than a picture of a compass.
//!
//! **And the sun is a place in the sky.** It stands at the azimuth the ride began on and travels across the
//! picture as the route turns — the *other* way from the road, because a camera that turns right swings the
//! world left ([`sun_offset_deg`] is where that sign lives) — off one edge, and back in on the other side
//! once the rider has come round ([`shortest_turn_deg`] makes it re-enter rather than slide back across the
//! middle). The arc it crosses is wide ([`SUN_SPAN_DEG`]): the sun drifts with a bend, it does not sweep.
//!
//! **And top left there is a corner map** ([`MiniMap`]): the whole route, north-up, with a dot where the rider
//! is and the ridden part of the line in the sign's amber — the shape of the ride, where the rider is on it,
//! and how much of it is behind. It is drawn only where there is a shape to draw, which is the same rule that
//! disables the map chip for a built-in session.

use egui::{Align2, Color32, FontId, Rect, Stroke};

use crate::geo::{bearing_deg, haversine_m};
use crate::route::profile::ElevationProfile;
use crate::ui::minimap::{self, MiniMap};
use crate::units::Units;

/// The sky above the horizon, the glow that the sun puts on it, and the ground below.
const SKY: Color32 = Color32::from_rgb(10, 3, 22);
const SKY_GLOW: Color32 = Color32::from_rgb(46, 8, 52);
const SUN: Color32 = Color32::from_rgb(255, 88, 152);
/// The bars that cut the sun: **its own colour in shadow**, not the sky's near-black. A slat drawn in the sky
/// colour reads as a hole punched through the disc — visible as black stripes the moment a descent lifts the
/// whole sun clear of the horizon (his screenshot). At a third of the light it is a band on the sun and not a
/// gap in it.
const SUN_SLAT: Color32 = Color32::from_rgb(82, 28, 49);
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
/// The ladder the road is drawn on: a cross-section every this many metres ahead, and [`road_ahead`]
/// samples the same distances, so the picture is the route at the depths it asks about. Fine enough that
/// a bend reads as a bend rather than as a kink, coarse enough to stay a few dozen points.
const ROAD_STEP_M: f32 = 4.0;
/// How many cross-sections the ladder holds — about 255 m ahead of the rider, which reaches past the
/// road's own far end (the distance [`ROAD_VANISHING_DROP`] below the horizon stands for) in any window
/// a desktop draws the app in.
pub const ROAD_SAMPLES: usize = 64;
/// How far apart the lanes on the floor run.
const LANE_W_M: f32 = 2.4;
/// The arc of sky the sun crosses from one edge of the picture to the other — a deliberately *wide* arc, so
/// the sun drifts instead of sweeping: at 300° a bend of 30° moves it a tenth of the picture, where the first
/// version's 120° threw it a quarter of the way across on every corner and read as a fault rather than a sky.
///
/// It is also the widest arc that keeps the fold invisible: the sun's centre reaches the edge at half of it
/// (150°), and it changes sides at 180°, so it is always off the picture when it does.
const SUN_SPAN_DEG: f32 = 300.0;
/// How high the sun's centre stands **above the horizon** on level ground, as a share of its own radius: its
/// lower half is behind the horizon and cut by the bars, which is the sunset the picture is made of.
const SUN_OF_RADIUS: f32 = 0.35;
/// How far the **gradient** moves it, in the same share — the one thing about the sun that is not a place in
/// the sky but a mood of the road. A climb sinks it: at the steepest gradient the view draws, its centre is as
/// far below the horizon as it used to be above it, so one thin sliver of it is left over the line. A descent
/// lifts it clear of the horizon altogether. His finding: "bei Steigungen soll die Sonne etwas unter den
/// Horizont rutschen ... bei Abfahrten wieder mehr über den Horizont steigen".
const SUN_SHIFT_OF_GRADIENT: f32 = 0.9;
/// How many radii the rider's dot of sky is drawn at, as a share of the picture's height.
const SUN_RADIUS_OF_AREA: f32 = 0.16;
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
/// The corner map, top left: how much of the picture's shorter side it may take, and the air around and
/// inside its plate.
const MINIMAP_OF_AREA: f32 = 0.20;
const MINIMAP_LEAST_PX: f32 = 64.0;
const MINIMAP_MOST_PX: f32 = 220.0;
const MINIMAP_MARGIN_PX: f32 = 14.0;
const MINIMAP_PAD_PX: f32 = 9.0;
/// The corner map's plate is darker than the sign's: it is an instrument laid over the picture rather than
/// something standing in it. `pub(crate)` with its track colour, so a test can find both by what they are.
pub(crate) const MINIMAP_PLATE: Color32 = Color32::from_rgb(6, 3, 12);
/// The road still to come, and the road already behind: the one dim, the other in the sign's own amber —
/// the colour of a score, which is what "ridden" is.
pub(crate) const MINIMAP_TRACK: Color32 = Color32::from_rgb(120, 44, 164);
pub(crate) const MINIMAP_DONE: Color32 = SIGN;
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
pub struct Arcade<'a> {
    /// How far the ride has come — the clock the whole view runs on.
    pub travelled_m: f64,
    pub speed_kmh: f64,
    /// The gradient being ridden, so a climb shows on the floor the way it shows on the profile.
    pub gradient_pct: f64,
    pub units: Units,
    pub paused: bool,
    /// Where the horizon stands, from [`Horizon::shift`]: a climb lifts it, a descent drops it.
    pub horizon_shift: f32,
    /// The road's own course ahead, from [`road_ahead`]: how far its centre line lies to the side at each
    /// step of the ladder. All zeros is a road that runs straight ahead — a built-in session, or a route
    /// that happens to be straight.
    pub course: [f32; ROAD_SAMPLES],
    /// Which way the rider is pointing, in degrees clockwise from north.
    pub heading_deg: f64,
    /// The azimuth the ride's sun stands at, in degrees clockwise from north: the heading the ride began on.
    /// Where that leaves the sun on the screen is [`sun_offset_deg`]'s business, not the app's.
    pub sun_azimuth_deg: f64,
    /// The ride's own shape for the corner map, or `None` for a ride with no place behind it (a built-in
    /// session's generated line) — which draws no corner map at all.
    pub minimap: Option<&'a MiniMap>,
}

/// Where the sun stands relative to straight ahead, in degrees — positive to the **right** of the view.
///
/// The sign is the whole point, and it is the opposite of the road's: the road is drawn at
/// `bearing − heading` (a right-hand bend is on the right, which is how a rider reads it), while a sun fixed
/// in the sky is at `azimuth − heading` — turning right swings the *world* to the left, so the sun travels
/// across the picture the other way.
pub fn sun_offset_deg(heading_deg: f64, sun_azimuth_deg: f64) -> f64 {
    shortest_turn_deg(heading_deg, sun_azimuth_deg)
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
///
/// A **[`GATE_SHAPE`] slot carries two props**, one on each side of the road at the same distance: the pair is
/// a gate the rider rides through. The other shapes keep their one side, and empty slots keep the roadside from
/// looking like a fence.
/// The shape that is drawn as a **gate**: both sides of the road at the same slot, one mirrored, so the rider
/// rides through the two halves together instead of past two triangles that lean the same way.
const GATE_SHAPE: usize = 0;

pub fn props(travelled_m: f64) -> Vec<Prop> {
    let travelled = travelled_m.max(0.0) as f32;
    let first = (travelled / PROP_EVERY_M).floor();
    let mut shapes: Vec<Prop> = (0..PROP_SLOTS)
        .flat_map(|ahead| {
            let slot = first + ahead as f32;
            let z_m = (slot + 1.0) * PROP_EVERY_M - travelled;
            if z_m > PROP_VISIBLE_M || z_m < PROP_PASS_M {
                return Vec::new();
            }
            // The hash: every slot gets a number nothing else in the ride uses, and its bits decide what
            // stands there. Empty slots keep the roadside from looking like a fence.
            let tag = (slot as i64 as u32).wrapping_mul(2_654_435_761) ^ 0x9E37_79B9;
            if tag.is_multiple_of(3) {
                return Vec::new();
            }
            let shape = ((tag >> 5) % 4) as usize;
            let tint = ((tag >> 13) % 3) as usize;
            let side = if tag & 0x8000 == 0 { -1.0 } else { 1.0 };
            if shape == GATE_SHAPE {
                // A gate: the same outline on both sides at the same distance, so they pass the rider
                // together and read as one thing the road runs through.
                return vec![
                    Prop {
                        z_m,
                        side: -1.0,
                        shape,
                        tint,
                    },
                    Prop {
                        z_m,
                        side: 1.0,
                        shape,
                        tint,
                    },
                ];
            }
            vec![Prop {
                z_m,
                side,
                shape,
                tint,
            }]
        })
        .collect();
    // Nearest last: a shape close to the rider must be drawn over one further out.
    shapes.sort_by(|a, b| b.z_m.partial_cmp(&a.z_m).unwrap());
    shapes
}

/// The road's own course: how far its centre line lies **to the right** of straight ahead, in metres, at
/// `NEAR_M + k * ROAD_STEP_M` ahead of the rider.
///
/// Measured off the route itself rather than accumulated from its headings — the datum at a distance is
/// the perpendicular component of where the road actually is (`distance · sin(bearing − heading)`), so the
/// road in the cabinet is the road the rider chose, and "straight ahead" is the way the rider is pointing,
/// which is what makes the picture the turn.
///
/// Past the end of the route the last datum is held: there is nothing left to measure, and a ride is over
/// at exactly that end. No heading (an empty profile, a rider standing still) leaves the road straight.
pub fn road_ahead(
    profile: &ElevationProfile,
    travelled_m: f64,
    heading_deg: f64,
) -> [f32; ROAD_SAMPLES] {
    let mut course = [0.0f32; ROAD_SAMPLES];
    let Some(here) = profile.at_distance(travelled_m) else {
        return course;
    };
    for index in 0..ROAD_SAMPLES {
        let z = NEAR_M as f64 + index as f64 * ROAD_STEP_M as f64;
        course[index] = match profile.at_distance(travelled_m + z) {
            Some(ahead) if ahead.segment == here.segment => {
                let distance = haversine_m(here.latlon, ahead.latlon);
                let turn = shortest_turn_deg(heading_deg, bearing_deg(here.latlon, ahead.latlon));
                (distance * turn.to_radians().sin()) as f32
            }
            // Past the end of the route, or across a break in the track: there is nothing left to measure —
            // that part was not ridden, and its bearing is meaningless (the profile's own smoothing refuses
            // to reach across a break for the same reason). The road keeps the direction it had.
            _ if index > 0 => course[index - 1],
            _ => 0.0,
        };
    }
    course
}

/// The turn from one heading to another, the short way round: in `[−180°, 180°)` — exactly opposite is
/// the one ambiguous case and lands on the negative side.
///
/// The long way round is never the way a rider turned — and folding the angle is what makes the sun come
/// back on the other side: a heading that has come round past the far side of the sky flips the sign, and
/// the sun is suddenly off the opposite edge rather than sliding back across the middle.
pub fn shortest_turn_deg(from_deg: f64, to_deg: f64) -> f64 {
    (to_deg - from_deg + 180.0).rem_euclid(360.0) - 180.0
}

/// One cross-section of the picture: where the road's centre line is on the screen at a distance ahead,
/// and how many pixels a metre is there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Section {
    y: f32,
    centre_x: f32,
    scale: f32,
}

/// The cross-sections the road is drawn through, nearest first: [`road_ahead`]'s ladder, cut off at the
/// distance that stands [`ROAD_VANISHING_DROP`] below the horizon, so a straight road still meets where it
/// always did and a bend is carried by the same points the road, its edges and its lanes are drawn from.
fn sections(horizon: f32, ground_h: f32, cx: f32, course: &[f32; ROAD_SAMPLES]) -> Vec<Section> {
    let far_m = ground_h * NEAR_M / ROAD_VANISHING_DROP;
    let mut out: Vec<Section> = Vec::with_capacity(ROAD_SAMPLES);
    for index in 0..ROAD_SAMPLES {
        let step = NEAR_M + index as f32 * ROAD_STEP_M;
        let (z, lateral) = if step <= far_m || index == 0 {
            (step.min(far_m), course[index])
        } else {
            // The far end is a distance, not a sample: take it exactly, interpolating the last step, so the
            // road ends at the drop rather than one ladder step short of it.
            let t = ((far_m - step + ROAD_STEP_M) / ROAD_STEP_M).clamp(0.0, 1.0);
            (
                far_m,
                course[index - 1] + t * (course[index] - course[index - 1]),
            )
        };
        let scale = scale_at(ground_h, z);
        out.push(Section {
            y: horizon + below_horizon(ground_h, z),
            centre_x: cx + lateral * scale,
            scale,
        });
        if z >= far_m {
            break;
        }
    }
    out
}

/// The course at a distance ahead that is not on the ladder: linear between two samples, the last one held
/// past the end — the same hold [`road_ahead`] leaves there.
fn course_at(course: &[f32; ROAD_SAMPLES], z_m: f32) -> f32 {
    let offset = (z_m - NEAR_M) / ROAD_STEP_M;
    if offset <= 0.0 {
        return course[0];
    }
    let index = offset.floor() as usize;
    if index + 1 >= ROAD_SAMPLES {
        return course[ROAD_SAMPLES - 1];
    }
    let t = offset - index as f32;
    course[index] + t * (course[index + 1] - course[index])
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
    // The road the rider is really riding, cut into the cross-sections everything is drawn through.
    let road = sections(horizon, ground_h, cx, &arcade.course);
    // The sun stands at the azimuth the ride began on, so a route that turns carries it across the sky:
    // off one edge of the picture, and back in on the other once the rider has turned the long way round.
    // Measured from the rider's heading, so a right-hand bend takes it to the *left* — the world moves the
    // other way from the camera.
    let sun_deg = sun_offset_deg(arcade.heading_deg, arcade.sun_azimuth_deg) as f32;
    let sun_x = cx + (sun_deg / SUN_SPAN_DEG) * area.width();
    // And it sinks with a climb and rises on a descent — the *same* eased shift the horizon walks with, so the
    // two can never disagree: on a climb the picture loses sky, and losing sky means the sun going down in it.
    // Below the horizon it is drawn as it is: the ground is painted over the sky a line later, so a sun that
    // has sunk is cut by the road's own horizon and not by a clip of its own.
    let climb = (-tilt / HORIZON_SHIFT).clamp(-1.0, 1.0);
    let sun_lift = SUN_OF_RADIUS - SUN_SHIFT_OF_GRADIENT * climb;

    draw_sky(&painter, area, horizon, sun_x, sun_lift);
    // The floor, and the grid on it, in one pass: the grid is the thing that reads as speed.
    painter.rect_filled(
        Rect::from_min_max(egui::pos2(area.min.x, horizon), area.max),
        0.0,
        GROUND,
    );
    draw_road(&painter, &road);
    draw_grid(&painter, area, horizon, ground_h, &road, arcade.travelled_m);
    draw_props(
        &painter,
        area,
        horizon,
        ground_h,
        cx,
        &arcade.course,
        arcade.travelled_m,
    );
    draw_sign(
        &painter,
        area,
        horizon,
        ground_h,
        cx,
        &arcade.course,
        arcade,
    );
    // The corner map goes in before the scanlines, like everything else in the picture: the bars are the
    // screen, and an instrument drawn over them would look stuck on the glass.
    if let Some(minimap) = arcade.minimap {
        draw_minimap(&painter, area, minimap);
    }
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
/// horizontal bars every arcade picture of a sunset has — the bars in the sun's own shadow, and cut to the
/// disc's own curve.
/// `sun_lift` is how many of the sun's own radii its centre stands above the horizon — negative when the
/// gradient has pulled it down behind it.
fn draw_sky(painter: &egui::Painter, area: Rect, horizon: f32, sun_x: f32, sun_lift: f32) {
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
    let radius = area.height() * SUN_RADIUS_OF_AREA;
    let sun = egui::pos2(sun_x, horizon - radius * sun_lift);
    painter.circle_filled(sun, radius, SUN);
    // The bars that make it a sunset and not a ball: they cut the disc, wider apart towards the top. Each one
    // is a **slice of the sun**, not a band across the picture: the sun's width at a bar's own height is the
    // chord of its circle, so a bar ends exactly at the edge of the disc. Bands of the full diameter stuck out
    // of the circle's own curve on its lower half — invisible while the sun was half set (the ground covered
    // them), and black blocks hanging in the sky the moment a descent lifted the whole disc clear of the
    // horizon. His screenshot: the first thing the eye found on that sun.
    for bar in 0..5 {
        let top = sun.y + radius * (0.02 + 0.22 * bar as f32);
        let thickness = radius * (0.05 + 0.02 * bar as f32);
        let chord = |y: f32| {
            let down = (y - sun.y).abs();
            (radius * radius - down * down).max(0.0).sqrt()
        };
        let bottom = (top + thickness).min(sun.y + radius);
        let wide = chord(top);
        if wide <= 0.0 {
            continue; // this bar has fallen past the sun's own curve and cuts nothing
        }
        // The band **follows the disc's curve on both sides** — a straight edge there is what stuck out of the
        // circle in the first place, and a straight edge at the narrower width leaves a fringe instead.
        const SIDES: usize = 6;
        let mut points = Vec::with_capacity(2 * SIDES + 2);
        points.push(egui::pos2(sun.x - wide, top));
        points.push(egui::pos2(sun.x + wide, top));
        for step in 1..=SIDES {
            let y = top + (bottom - top) * (step as f32 / SIDES as f32);
            points.push(egui::pos2(sun.x + chord(y), y));
        }
        for step in (0..SIDES).rev() {
            let y = top + (bottom - top) * (step as f32 / SIDES as f32);
            points.push(egui::pos2(sun.x - chord(y), y));
        }
        // A band of a disc is convex (a circle cut by two horizontal lines), so the polygon is safe to fill.
        painter.add(egui::Shape::convex_polygon(points, SUN_SLAT, Stroke::NONE));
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
///
/// It is a trapezoid between every two cross-sections rather than one polygon: a road that bends is not
/// convex, and `Shape::convex_polygon` triangulates as a fan — the same rule the profile strip follows.
/// Straight, the pieces add up to exactly the old wedge.
fn draw_road(painter: &egui::Painter, road: &[Section]) {
    let half = ROAD_W_M / 2.0;
    for pair in road.windows(2) {
        let (near, far) = (pair[0], pair[1]);
        painter.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(near.centre_x - near.scale * half, near.y),
                egui::pos2(far.centre_x - far.scale * half, far.y),
                egui::pos2(far.centre_x + far.scale * half, far.y),
                egui::pos2(near.centre_x + near.scale * half, near.y),
            ],
            ROAD,
            Stroke::NONE,
        ));
    }
    // The edges run through the same cross-sections, so they bend with the road they belong to instead of
    // being a straight line to a vanishing point that is no longer where the road goes.
    for side in [-1.0f32, 1.0] {
        let points: Vec<egui::Pos2> = road
            .iter()
            .map(|section| egui::pos2(section.centre_x + side * section.scale * half, section.y))
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.5, EDGE)));
    }
}

/// The floor: the rungs that run towards the rider, and the lanes they hang from.
fn draw_grid(
    painter: &egui::Painter,
    area: Rect,
    horizon: f32,
    ground_h: f32,
    road: &[Section],
    travelled_m: f64,
) {
    // The lanes first, under the rungs: every one of them is a line parallel to the road, so on a bend the
    // whole cellwork bends with it. Straight, this is the old picture — the ladder then lies exactly on the
    // straight line to the vanishing point.
    for lane in -SPOKES..=SPOKES {
        if lane == 0 {
            continue; // the road's own edges are already the middle two
        }
        let points: Vec<egui::Pos2> = road
            .iter()
            .map(|section| {
                egui::pos2(
                    section.centre_x + lane as f32 * LANE_W_M * section.scale,
                    section.y,
                )
            })
            .collect();
        painter.add(egui::Shape::line(
            points,
            Stroke::new(1.0, GRID.gamma_multiply(0.55)),
        ));
    }
    // Then the rungs. They stay level across the picture however the road bends — they are the floor, and
    // what makes the approach read as speed: nearer is brighter and thicker.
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
    course: &[f32; ROAD_SAMPLES],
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
        // They stand beside *the road*, so on a bend they travel out with it — a shape that stayed at the
        // picture's edge while the road swung away would be standing in a field.
        let lateral = course_at(course, prop.z_m) + prop.side * PROP_LATERAL_M;
        let centre = egui::pos2(cx + lateral * scale, base - half);
        let colour = PROP_TINTS[prop.tint.min(PROP_TINTS.len() - 1)];
        // The stroke thins with distance, so a far shape is a hint of light rather than a wire frame.
        let stroke = Stroke::new((half * 0.14).clamp(1.0, 3.0), colour);
        match prop.shape {
            0 => {
                // A triangle, standing on a point — and **mirrored** on the left, so the two halves of a gate
                // lean towards each other instead of both leaning the same way. The outline is one shape with
                // one vertical edge; the mirror flips that edge to the outside.
                let inner = if prop.side < 0.0 { half } else { -half };
                let points = vec![
                    egui::pos2(centre.x, centre.y - half),
                    egui::pos2(centre.x + inner, centre.y + half),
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
    course: &[f32; ROAD_SAMPLES],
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
    // The gantry stands on the road, wherever the road has got to by then.
    let centre = egui::pos2(cx + course_at(course, z) * scale, base_y - height / 2.0);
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

/// The corner map: the ride's whole shape with a dot where the rider is, the way a cabinet shows the level
/// that is coming.
///
/// The **shape** and its painting are [`crate::ui::minimap`]'s — the distance view draws the same picture
/// filling its screen — and this is the corner's own part of it: how big the plate is, where it stands, and
/// the neon it is painted in.
///
/// It keeps the route's own proportions — a long straight ride is a long thin plate, not a squashed square —
/// and it is north-up, so the same ride looks the same every time it is ridden.
fn draw_minimap(painter: &egui::Painter, area: Rect, minimap: &MiniMap) {
    let extents = minimap.extents();
    let longest = extents.x.max(extents.y).max(0.001);
    let side = (area.width().min(area.height()) * MINIMAP_OF_AREA)
        .clamp(MINIMAP_LEAST_PX, MINIMAP_MOST_PX);
    // The plate *is* the route's own box, so its size carries the proportions — and the track, which is in
    // units of that box too, is divided by them once more to fill it. Scaling it by `extents` a second time
    // (the first version did) leaves a strip of empty plate on whichever axis is the shorter one.
    let size = egui::vec2(side * extents.x / longest, side * extents.y / longest);
    let plate = Rect::from_min_size(
        egui::pos2(
            area.min.x + MINIMAP_MARGIN_PX,
            area.min.y + MINIMAP_MARGIN_PX,
        ),
        size + egui::Vec2::splat(MINIMAP_PAD_PX * 2.0),
    );
    let skin = corner_skin(plate);
    minimap::draw(painter, plate, minimap, &skin, None);
}

/// The corner's own ink — the neon the plate is painted in, and the two widths the track is drawn with.
///
/// Its own function because the painter and the tests have to agree about it: the ridden half is painted
/// [`minimap::Skin::behind_ink`] — 25 % transparent, over the track — and a test that looked for the solid
/// tone would find nothing and pass for the wrong reason.
fn corner_skin(plate: Rect) -> minimap::Skin {
    minimap::Skin {
        plate: Some(MINIMAP_PLATE),
        edge: Some(EDGE.gamma_multiply(0.5)),
        ahead: MINIMAP_TRACK,
        behind: MINIMAP_DONE,
        behind_width: 2.0,
        ahead_width: 1.5,
        dot: EDGE,
        dot_ring: MINIMAP_PLATE,
        dot_radius: (plate.width().min(plate.height()) * 0.035).clamp(2.5, 5.5),
        pad: MINIMAP_PAD_PX,
    }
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

    use crate::config::Profile as ProfileConfig;
    use crate::geo::LatLon;
    use crate::route::{Point, Route};

    fn area() -> Rect {
        Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1400.0, 900.0))
    }

    /// An `Arcade` on a road that runs straight ahead — the case most of these checks are about. The two
    /// that are about a bend, or about the sun, build the frame they need themselves.
    fn straight(
        travelled_m: f64,
        speed_kmh: f64,
        gradient_pct: f64,
        horizon_shift: f32,
    ) -> Arcade<'static> {
        Arcade {
            travelled_m,
            speed_kmh,
            gradient_pct,
            units: Units::Metric,
            paused: false,
            horizon_shift,
            course: [0.0; ROAD_SAMPLES],
            heading_deg: 0.0,
            sun_azimuth_deg: 0.0,
            minimap: None,
        }
    }

    /// One frame of the view. The agent's shell has no display, so the picture is drawn through a bare
    /// `egui::Context` and read back as shapes.
    fn paint(arcade: &Arcade) -> egui::FullOutput {
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area()),
                ..Default::default()
            },
            |ui| show(ui, arcade),
        );
        output.textures_delta.clear();
        output
    }

    /// The road's fill, piece by piece, nearest first.
    fn road_pieces(output: &egui::FullOutput) -> Vec<Vec<egui::Pos2>> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path) if path.fill == ROAD => Some(path.points.clone()),
                _ => None,
            })
            .collect()
    }

    /// How many lines the road's two edges are drawn as: one each, as polylines through the cross-sections.
    ///
    /// The cyan is *shared* — the roadside shapes wear it too — so an edge is a line with more than four
    /// points: every shape beside the road is an outline of three or four corners.
    fn edge_lines(output: &egui::FullOutput) -> usize {
        output
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                egui::Shape::Path(path) => {
                    path.points.len() > 4
                        && matches!(path.stroke.color,
                            egui::epaint::ColorMode::Solid(colour) if colour == EDGE)
                }
                egui::Shape::LineSegment { stroke, .. } => stroke.color == EDGE,
                _ => false,
            })
            .count()
    }

    /// A line of the corner map in the given ink, if it was drawn.
    fn minimap_line(output: &egui::FullOutput, ink: Color32) -> Option<Vec<egui::Pos2>> {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path)
                    if matches!(path.stroke.color,
                        egui::epaint::ColorMode::Solid(colour) if colour == ink) =>
                {
                    Some(path.points.clone())
                }
                _ => None,
            })
    }

    /// The corner map as it was drawn: its plate, the whole track (split into ridden and ahead) and the dot.
    fn corner_map(output: &egui::FullOutput) -> (Rect, Vec<egui::Pos2>, egui::Pos2) {
        let plate = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == MINIMAP_PLATE => Some(rect.rect),
                _ => None,
            })
            .expect("the corner map has a plate");
        // Both halves, without the dot's own point twice: the track as a whole. The ridden half is found by
        // the ink it is painted in (25 % transparent), not by the skin's solid tone.
        let mut track = minimap_line(output, corner_skin(plate).behind_ink()).unwrap_or_default();
        track.extend(minimap_line(output, MINIMAP_TRACK).unwrap_or_default());
        assert!(
            track.len() > 4,
            "the corner map draws the track: {} points",
            track.len()
        );
        let dot = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) if circle.fill == EDGE => Some(circle.center),
                _ => None,
            })
            .expect("the corner map has the rider on it");
        (plate, track, dot)
    }

    /// The route the corner-map tests use: north for 300 m, then 30° to the right for 400 m — taller than
    /// it is wide, and it bends, so "the shape" is something a test can be wrong about.
    fn corner_map_route() -> ElevationProfile {
        ElevationProfile::from_route(
            &bent_route(&[(300.0, 0.0), (400.0, 30.0)]),
            &ProfileConfig::default(),
        )
    }

    fn centre_x(piece: &[egui::Pos2]) -> f32 {
        piece.iter().map(|point| point.x).sum::<f32>() / piece.len() as f32
    }

    /// A route of straight legs, each at its own compass bearing — the bend a rider meets. Points every ten
    /// metres, each with an elevation, because a profile with no elevation is an empty profile.
    fn bent_route(legs: &[(f64, f64)]) -> Route {
        let (lat0, lon0) = (48.0f64, 11.0f64);
        let metres_per_degree_lat = 111_132.0f64;
        let metres_per_degree_lon = metres_per_degree_lat * lat0.to_radians().cos();
        let (mut east, mut north, mut ele) = (0.0f64, 0.0f64, 500.0f64);
        let mut points = vec![Point {
            latlon: LatLon::new(lat0, lon0),
            ele: Some(ele),
            time: None,
        }];
        for (length_m, bearing_deg) in legs {
            let heading = bearing_deg.to_radians();
            let steps = (length_m / 10.0).round().max(1.0) as usize;
            let step = length_m / steps as f64;
            for _ in 0..steps {
                east += step * heading.sin();
                north += step * heading.cos();
                ele += step * 0.01; // 1 %, so the profile has something to smooth
                points.push(Point {
                    latlon: LatLon::new(
                        lat0 + north / metres_per_degree_lat,
                        lon0 + east / metres_per_degree_lon,
                    ),
                    ele: Some(ele),
                    time: None,
                });
            }
        }
        Route {
            name: Some("bent".to_string()),
            segments: vec![points],
        }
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
        let ctx = crate::ui::style::headless_context();
        let arcade = straight(1_000.0, 25.0, 0.0, 0.0);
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
        let arcade = straight(1_000.0, 25.0, 0.0, 0.0);
        let output = paint(&arcade);
        let horizon = area().min.y + area().height() * HORIZON_OF_AREA;
        let road = road_pieces(&output);
        assert!(
            road.len() > 8,
            "the road is a strip of trapezoids, one per pair of cross-sections: {}",
            road.len()
        );
        // Every piece is a four-corner trapezoid, and none of them stands above the drop.
        for piece in &road {
            assert_eq!(piece.len(), 4, "a trapezoid has four corners: {piece:?}");
            for point in piece {
                assert!(
                    point.y >= horizon + ROAD_VANISHING_DROP - 0.01,
                    "the road has run up to the horizon: {point:?}"
                );
            }
        }
        // The far end of the strip is cut off exactly at the drop — section by section, so the last piece has
        // its far pair there (its near pair is one step out) — and on a road that runs straight ahead that
        // far pair is in the middle of the picture.
        let last = road.last().expect("a far piece");
        let far_y = last
            .iter()
            .map(|point| point.y)
            .fold(f32::INFINITY, f32::min);
        assert!(
            (far_y - (horizon + ROAD_VANISHING_DROP)).abs() < 0.01,
            "the far corners stand at {far_y:.2}, the drop is at {:.2}",
            horizon + ROAD_VANISHING_DROP
        );
        let middle = area().center().x;
        let far_x: Vec<f32> = last
            .iter()
            .filter(|point| (point.y - far_y).abs() < 0.01)
            .map(|point| point.x)
            .collect();
        assert_eq!(
            far_x.len(),
            2,
            "the far end is one cross-section: {far_x:?}"
        );
        let road_middle = (far_x[0] + far_x[1]) / 2.0;
        assert!(
            (road_middle - middle).abs() < 0.5,
            "a straight road still runs down the middle of the picture: {road_middle:.2} against {middle:.2}"
        );
        // The near piece runs along the bottom edge, so the road has a slope and is not a rectangle.
        let near = road.first().expect("a near piece");
        let bottom = near
            .iter()
            .map(|point| point.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let top = near
            .iter()
            .map(|point| point.y)
            .fold(f32::INFINITY, f32::min);
        assert!(
            (bottom - area().max.y).abs() < 0.01,
            "the road starts at the bottom edge: {bottom:.2}"
        );
        assert!(
            top < bottom - 20.0,
            "and rises from there: {top:.2} against {bottom:.2}"
        );
    }

    /// The road is measured off the route, not invented: at the start of a route that turns right, the road
    /// ahead lies to the right of straight ahead — and the further out it is looked at, the further to the
    /// side it lies. On a route that runs dead straight it stays in the middle of the picture, which is what
    /// a built-in session is.
    #[test]
    fn the_road_takes_the_course_of_the_route_it_is_on() {
        let config = ProfileConfig::default();
        let bearing = |legs: &[(f64, f64)], travelled: f64| {
            let profile = ElevationProfile::from_route(&bent_route(legs), &config);
            let heading = profile.heading_at(travelled, 60.0).expect("a heading");
            (profile, heading)
        };

        // 200 m north, then the route swings 30° to the right (east of north) for another 500 m. The samples
        // stand 4 m apart from 3 m ahead: sample 45 is 183 m out, still in the straight leg, and sample 55 is
        // 223 m out — 23 m into the bend.
        let legs = [(200.0, 0.0), (500.0, 30.0)];
        let (profile, heading) = bearing(&legs, 0.0);
        let course = road_ahead(&profile, 0.0, heading);
        assert!(
            course[1].abs() < 0.5,
            "a few metres out the road runs straight ahead as the rider does: {}",
            course[1]
        );
        assert!(
            course[45].abs() < 0.5,
            "and so does the whole straight leg ahead: {}",
            course[45]
        );
        // 23 m into a 30° bend: 11.5 m to the side, not 23 — the sine is what keeps it honest.
        assert!(
            (course[55] - 11.5).abs() < 1.0,
            "past the bend the road lies to the right: {} m, 11.5 expected",
            course[55]
        );
        assert!(
            course[63] > course[55],
            "and the further out it is looked at, the further to the side it lies: {} against {}",
            course[63],
            course[55]
        );

        // A route that bends the other way lies to the left of straight ahead.
        let (left, left_heading) = bearing(&[(200.0, 0.0), (500.0, -30.0)], 0.0);
        assert!(
            road_ahead(&left, 0.0, left_heading)[55] < -10.0,
            "a route that bends the other way lies to the left: {}",
            road_ahead(&left, 0.0, left_heading)[55]
        );

        // And in the bend, pointing along it, the road ahead is straight ahead again — the camera turns with
        // the rider, which is what makes the picture the turn rather than a picture of a compass.
        let (in_the_bend, along) = bearing(&legs, 300.0);
        for (index, lateral) in road_ahead(&in_the_bend, 300.0, along).iter().enumerate() {
            assert!(
                lateral.abs() < 0.5,
                "pointing along the bend, the road runs straight ahead: sample {index} is {lateral} m off"
            );
        }

        // A route that runs straight: the rider's heading is the road's own direction, so nothing bends.
        let (straight_route, north) = bearing(&[(400.0, 0.0)], 0.0);
        for (index, lateral) in road_ahead(&straight_route, 0.0, north).iter().enumerate() {
            assert!(
                lateral.abs() < 0.5,
                "a straight route stays straight: sample {index} is {lateral} m to the side"
            );
        }

        // Near the end of a route there is nothing left to measure: the last datum is held rather than the
        // road snapping back to the middle in the last seconds of a ride.
        let (short, ending) = bearing(&[(200.0, 0.0), (100.0, 40.0)], 250.0);
        let tail = &road_ahead(&short, 250.0, ending)[20..];
        assert!(
            tail.windows(2).all(|pair| pair[0] == pair[1]),
            "past the end the road keeps the direction it had: {tail:?}"
        );
    }

    /// A triangle is a **gate**: two props at the same distance, one on each side of the road, so the rider
    /// rides through them together. The other shapes keep their one side.
    #[test]
    fn a_triangle_stands_on_both_sides_as_a_gate() {
        let (mut gates, mut singles) = (0, 0);
        for metre in 0..2_000 {
            let shapes = props(f64::from(metre));
            for prop in &shapes {
                let partners = shapes
                    .iter()
                    .filter(|other| (other.z_m - prop.z_m).abs() < 0.01 && other.side != prop.side)
                    .count();
                if prop.shape == GATE_SHAPE {
                    assert_eq!(
                        partners, 1,
                        "a triangle at {:.0} m has no partner across the road: {shapes:?}",
                        prop.z_m
                    );
                    gates += 1;
                } else {
                    assert_eq!(partners, 0, "only a triangle pairs up: {shapes:?}");
                    singles += 1;
                }
            }
        }
        assert!(gates >= 10, "the road has gates on it: {gates}");
        assert!(singles >= 10, "and single shapes besides: {singles}");
    }

    /// The two halves of a gate are **mirror images** about the road's own centre line: each base reaches
    /// towards the road, not both of them the same way.
    #[test]
    fn the_two_halves_of_a_gate_are_mirrored() {
        // A frame that has a gate on it, found by asking the props instead of guessing a metre.
        let metre = (0..2_000)
            .find(|metre| {
                props(f64::from(*metre))
                    .iter()
                    .any(|prop| prop.shape == GATE_SHAPE)
            })
            .expect("a gate stands somewhere on the road");
        let output = paint(&straight(f64::from(metre), 25.0, 0.0, 0.0));
        let triangles: Vec<Vec<egui::Pos2>> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path) if path.closed && path.points.len() == 3 => {
                    Some(path.points.clone())
                }
                _ => None,
            })
            .collect();
        assert!(!triangles.is_empty(), "the gate is drawn");

        // The halves of one gate stand at the same distance, so they share their own height.
        let cx = area().center().x;
        let mut pairs = 0;
        for (index, first) in triangles.iter().enumerate() {
            let partner = triangles.iter().skip(index + 1).find(|other| {
                (first[0].y - other[0].y).abs() < 0.5 && (first[2].y - other[2].y).abs() < 0.5
            });
            let Some(second) = partner else {
                continue; // a shape on its own, or the other half of a pair already counted
            };
            pairs += 1;
            assert!(
                ((first[0].x - cx) + (second[0].x - cx)).abs() < 1.0,
                "the two peaks are mirrored about the road: {:.1} and {:.1} against {cx:.1}",
                first[0].x,
                second[0].x
            );
            for half in [first, second] {
                let outward = (half[0].x - cx).signum();
                assert!(
                    (half[1].x - half[0].x) * outward < 0.0,
                    "a half leans towards the road: {half:?}"
                );
            }
        }
        assert!(pairs >= 1, "the gate's two halves are drawn together");
    }

    /// The sun answers the **gradient**, which is the one thing about it that is not a place in the sky: a
    /// climb pulls it down behind the horizon until a sliver of it is left over the line, a descent lifts it
    /// clear of it. His finding: "bei Steigungen soll die Sonne etwas unter den Horizont rutschen ... passend
    /// dazu soll die Sonne bei Abfahrten wieder mehr über den Horizont steigen".
    #[test]
    fn a_climb_sinks_the_sun_and_a_descent_lifts_it() {
        let horizon_of = |output: &egui::FullOutput| -> f32 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    // The one line across the whole width is the horizon.
                    egui::Shape::LineSegment { points, .. }
                        if (points[0].x - area().min.x).abs() < 1.0
                            && (points[1].x - area().max.x).abs() < 1.0 =>
                    {
                        Some(points[0].y)
                    }
                    _ => None,
                })
                .expect("the horizon is drawn")
        };
        let sun_of = |output: &egui::FullOutput| -> egui::Pos2 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Circle(circle) if circle.fill == SUN => Some(circle.center),
                    _ => None,
                })
                .expect("the sun is drawn")
        };
        let radius = area().height() * SUN_RADIUS_OF_AREA;

        // Level ground: the sun is set as it always was — its centre above the line, its lower half behind it.
        let flat = paint(&straight(1_000.0, 25.0, 0.0, 0.0));
        let (flat_sun, flat_horizon) = (sun_of(&flat), horizon_of(&flat));
        assert!(
            flat_sun.y < flat_horizon && flat_sun.y + radius > flat_horizon,
            "on the flat the sun is half set: {:?} against the horizon at {flat_horizon}",
            flat_sun
        );

        // A climb, as steep as the view draws it: the centre is *below* the horizon — the sun has gone down
        // behind the hill, and only the top of it is left.
        let climb = paint(&straight(1_000.0, 25.0, HORIZON_FULL_PCT, -HORIZON_SHIFT));
        let (climb_sun, climb_horizon) = (sun_of(&climb), horizon_of(&climb));
        assert!(
            climb_sun.y > climb_horizon,
            "a climb sinks the sun below the horizon: {:?} against {climb_horizon}",
            climb_sun
        );
        assert!(
            climb_sun.y - radius < climb_horizon,
            "but one sliver of it stays over the line: {:?} against {climb_horizon}",
            climb_sun
        );

        // And a descent lifts it clear: the whole disc above the line.
        let descent = paint(&straight(1_000.0, 25.0, -HORIZON_FULL_PCT, HORIZON_SHIFT));
        let (descent_sun, descent_horizon) = (sun_of(&descent), horizon_of(&descent));
        assert!(
            descent_sun.y + radius < descent_horizon,
            "a descent lifts the sun clear of the horizon: {:?} against {descent_horizon}",
            descent_sun
        );

        // And the horizon is where it always was: the sun moves in the sky, the road does not.
        assert!(climb_horizon < flat_horizon && flat_horizon < descent_horizon);
    }

    /// The sunset's bars are **slices of the disc**: not one of them reaches past the sun's own edge, so a
    /// descent — which lifts the whole disc clear of the horizon — cannot show them hanging in the sky.
    #[test]
    fn the_bars_cut_the_sun_and_never_stick_out_of_it() {
        let descent = paint(&straight(1_000.0, 25.0, -HORIZON_FULL_PCT, HORIZON_SHIFT));
        let sun = descent
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) if circle.fill == SUN => {
                    Some((circle.center, circle.radius))
                }
                _ => None,
            })
            .expect("the sun is drawn");
        let (centre, radius) = sun;
        // The bars are the closed shapes filled with the sky's own colour, drawn over the disc.
        let bars: Vec<Vec<egui::Pos2>> = descent
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path) if path.closed && path.fill == SUN_SLAT => {
                    Some(path.points.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(bars.len(), 5, "five bars cut the sun");
        for (index, bar) in bars.iter().enumerate() {
            for point in bar {
                assert!(
                    (*point - centre).length() <= radius + 0.5,
                    "bar {index} reaches outside the sun: {point:?} is {:.1} from the centre, the disc is {radius:.1}",
                    (*point - centre).length()
                );
            }
        }
        // And they are inside it, not somewhere else on the picture: every bar crosses the sun's own axis.
        for (index, bar) in bars.iter().enumerate() {
            let left = bar
                .iter()
                .map(|point| point.x)
                .fold(f32::INFINITY, f32::min);
            let right = bar
                .iter()
                .map(|point| point.x)
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(
                left < centre.x && right > centre.x,
                "bar {index} does not cross the disc: {left:.1} .. {right:.1} against {:.1}",
                centre.x
            );
        }
    }

    /// The turn the sun is drawn with is the short way round, and that is what brings it back on the other
    /// side: a rider who has come round past the far side of the sky flips the sign, so the sun arrives at
    /// the opposite edge instead of sliding back across the middle of the picture.
    #[test]
    fn the_sun_comes_back_on_the_other_side_after_a_turn() {
        assert_eq!(shortest_turn_deg(0.0, 0.0), 0.0);
        assert_eq!(shortest_turn_deg(350.0, 10.0), 20.0, "the short way east");
        assert_eq!(
            shortest_turn_deg(10.0, 350.0),
            -20.0,
            "and the short way west"
        );
        assert_eq!(
            shortest_turn_deg(0.0, 180.0),
            -180.0,
            "exactly opposite is the ambiguous case: it takes the negative side"
        );
        assert_eq!(
            shortest_turn_deg(0.0, 181.0),
            -179.0,
            "past halfway it is the other way round — the other edge of the sky"
        );
        let east = shortest_turn_deg(0.0, 179.0);
        let west = shortest_turn_deg(0.0, 181.0);
        assert!(
            east > 170.0 && west < -170.0,
            "a degree further on, the sun is on the other side: {east} then {west}"
        );
    }

    /// The bend is drawn: the road's own cross-sections carry it, so the far end of the road stands to the
    /// side of the near end, and the pieces bend steadily rather than jumping.
    #[test]
    fn a_bend_moves_the_road_to_the_side() {
        let mut arcade = straight(1_000.0, 25.0, 0.0, 0.0);
        // Half a metre further to the right every four metres of road — a bend of about 7°.
        for (index, lateral) in arcade.course.iter_mut().enumerate() {
            *lateral = index as f32 * 0.5;
        }
        // …ridden by someone who has turned 30° right of where the ride began.
        arcade.heading_deg = 30.0;
        let output = paint(&arcade);
        let sun_x = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) if circle.fill == SUN => Some(circle.center.x),
                _ => None,
            })
            .expect("the sun is a filled circle");
        assert!(
            sun_x < area().center().x,
            "and against that right-hand bend the sun stands left: {sun_x:.1}"
        );
        let road = road_pieces(&output);
        let middles: Vec<f32> = road.iter().map(|piece| centre_x(piece)).collect();
        let (near, far) = (middles[0], middles[middles.len() - 1]);
        assert!(
            far > near + 20.0,
            "the road bends to the right: the far end is at {far:.1}, the near one at {near:.1}"
        );
        assert!(
            middles.windows(2).all(|pair| pair[0] <= pair[1] + 0.01),
            "and the whole ladder bends with it: {middles:?}"
        );
    }

    /// The sun is a place in the sky, and it crosses a *wide* arc: seen from a rider pointing north, a sun
    /// 30° east of north is a tenth of the picture to the right — a drift, not a sweep — and it is only off
    /// the edge once the route has turned the better part of a half-circle away from it.
    #[test]
    fn the_sun_travels_across_the_sky() {
        let sun_x = |heading_deg: f64, sun_azimuth_deg: f64| -> f32 {
            let mut arcade = straight(1_000.0, 25.0, 0.0, 0.0);
            arcade.heading_deg = heading_deg;
            arcade.sun_azimuth_deg = sun_azimuth_deg;
            paint(&arcade)
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Circle(circle) if circle.fill == SUN => Some(circle.center.x),
                    _ => None,
                })
                .expect("the sun is a filled circle")
        };
        let middle = area().center().x;
        let tenth = area().width() * 0.1;
        assert!(
            (sun_x(0.0, 0.0) - middle).abs() < 0.5,
            "it starts straight ahead"
        );
        // 30° of a 300° arc is a tenth of the width: a bend is a drift across the sky, not a jump.
        assert!(
            (sun_x(0.0, 30.0) - (middle + tenth)).abs() < 0.5,
            "the sun 30° east of where the rider points is a tenth of the picture right: {}",
            sun_x(0.0, 30.0)
        );
        assert!(
            (sun_x(0.0, -30.0) - (middle - tenth)).abs() < 0.5,
            "and the same to the left: {}",
            sun_x(0.0, -30.0)
        );
        // The pair that matters on the road: a right-hand bend puts the road to the right *and* the sun to
        // the left. Both from the same camera — one drawn on the ground, one hanging in the sky.
        assert!(
            sun_x(30.0, 0.0) < middle - tenth + 0.5,
            "turned 30° right, the sun is to the left: {}",
            sun_x(30.0, 0.0)
        );
        // Off the edge takes a long turn, and it comes back on the other side (the fold is at 180°).
        assert!(
            sun_x(0.0, 170.0) > area().max.x,
            "turned the better part of a half-circle away, it is off the right edge: {}",
            sun_x(0.0, 170.0)
        );
        assert!(
            sun_x(0.0, -170.0) < area().min.x,
            "and off the left one, which is where it comes back in: {}",
            sun_x(0.0, -170.0)
        );
    }

    /// A sun fixed in the sky travels the **other** way from the road: a rider who turns right turns the
    /// world left, so the sun goes left while the bend goes right. The two signs are the pair that was wrong
    /// once — the road is drawn at `bearing − heading`, the sun at `azimuth − heading`.
    #[test]
    fn the_sun_moves_the_other_way_from_the_road() {
        assert_eq!(sun_offset_deg(0.0, 0.0), 0.0, "straight ahead");
        assert_eq!(
            sun_offset_deg(30.0, 0.0),
            -30.0,
            "turned 30° right of the sun, it is 30° to the *left* of straight ahead"
        );
        assert_eq!(
            sun_offset_deg(-30.0, 0.0),
            30.0,
            "and a left-hand turn takes it to the right"
        );
        // The road's own datum, for the comparison: a bend to the right lies to the right, i.e. positive.
        let bend = ElevationProfile::from_route(
            &bent_route(&[(200.0, 0.0), (500.0, 30.0)]),
            &ProfileConfig::default(),
        );
        let right = road_ahead(&bend, 0.0, 0.0)[55];
        assert!(right > 0.0, "a right-hand bend lies to the right: {right}");
    }

    /// A track that does not move has no shape, and a shape of nothing is not worth a plate.
    #[test]
    fn a_route_that_does_not_move_has_no_corner_map() {
        let still =
            ElevationProfile::from_route(&bent_route(&[(0.0, 0.0)]), &ProfileConfig::default());
        assert!(MiniMap::of(&still).is_none());
    }

    /// It is drawn in the top-left corner, keeps the route's proportions, and carries the rider: north is up
    /// and the track's first point is the bottom-left of the plate, so the ride runs *up* it as it is ridden.
    #[test]
    fn the_corner_map_sits_in_the_corner_with_the_rider_on_it() {
        let profile = corner_map_route();
        let mut minimap = MiniMap::of(&profile).expect("a route gets a corner map");
        let mut arcade = straight(1_000.0, 25.0, 0.0, 0.0);
        arcade.minimap = Some(&minimap);

        let (plate, track, dot) = corner_map(&paint(&arcade));
        assert!(
            (plate.min.x - MINIMAP_MARGIN_PX).abs() < 0.5
                && (plate.min.y - MINIMAP_MARGIN_PX).abs() < 0.5,
            "the plate sits in the corner: {plate:?}"
        );
        assert!(
            plate.max.x < area().width() * 0.25 && plate.max.y < area().height() * 0.25,
            "a corner's worth of the picture, not half of it: {plate:?}"
        );
        assert!(
            plate.height() > plate.width(),
            "and taller than wide, like the route it shows: {plate:?}"
        );
        assert!(
            track.iter().all(|point| plate.contains(*point)),
            "the whole track is inside the plate"
        );
        // The plate *is* the route's box, so the track reaches all four of its edges — a plate fitted to the
        // box and then drawn in units of the box twice would leave a strip of empty plate on its short axis.
        let edges = plate.shrink(MINIMAP_PAD_PX);
        let (left, right, top, bottom) = track.iter().fold(
            (
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
            ),
            |(left, right, top, bottom), point| {
                (
                    left.min(point.x),
                    right.max(point.x),
                    top.min(point.y),
                    bottom.max(point.y),
                )
            },
        );
        for (edge, reached) in [
            ("the top", (top - edges.min.y).abs()),
            ("the bottom", (bottom - edges.max.y).abs()),
            ("the left", (left - edges.min.x).abs()),
            ("the right", (right - edges.max.x).abs()),
        ] {
            assert!(
                reached < 1.5,
                "{edge} of the plate is not reached by the track ({reached:.1} px short)"
            );
        }
        // The rider, at the start of the ride: the bottom-left of the inside of the plate.
        let inner = plate.shrink(MINIMAP_PAD_PX);
        assert!(
            (dot.x - inner.min.x).abs() < 1.0 && (dot.y - inner.max.y).abs() < 1.0,
            "the dot starts at the ride's own start: {dot:?} against {:?}",
            inner.min
        );

        // Ride on to the end: the dot is at the other end of the shape. (A fresh frame, because the one
        // above still holds the map's shape — the picture is built from what it is handed, it owns nothing.)
        let last = profile.samples.last().expect("a track");
        minimap.place(last.latlon, last.distance_m);
        let mut later = straight(1_000.0, 25.0, 0.0, 0.0);
        later.minimap = Some(&minimap);
        let (_, _, moved) = corner_map(&paint(&later));
        assert!(
            moved.x > dot.x + 10.0 && moved.y < dot.y - 10.0,
            "and travels up and right along the track: {moved:?} from {dot:?}"
        );
    }

    /// What the plate says besides the shape: the part of the route already ridden is drawn in the sign's
    /// amber, the part ahead is dim — and the two meet exactly under the rider, so the split is readable at a
    /// glance even where the route leaves a corner of its own box empty.
    #[test]
    fn the_corner_map_is_bright_behind_the_rider_and_dim_ahead() {
        let profile = corner_map_route();
        let mut minimap = MiniMap::of(&profile).expect("a route gets a corner map");
        let last = profile.samples.last().expect("a track");
        let middle = last.distance_m / 2.0;

        // At the start of the ride nothing is behind, so the whole track is the dim one.
        let mut arcade = straight(0.0, 25.0, 0.0, 0.0);
        arcade.minimap = Some(&minimap);
        let at_start = paint(&arcade);
        let start_ink = corner_skin(corner_map(&at_start).0).behind_ink();
        assert!(
            minimap_line(&at_start, start_ink).is_none(),
            "no part of the route is behind the rider yet"
        );
        assert!(minimap_line(&at_start, MINIMAP_TRACK).is_some());

        // Halfway: an amber piece that ends at the dot and a dim one that starts there — and the amber one is
        // 25 % transparent and laid over the dim one, so a rider reads that he is on his own line again.
        let halfway = profile.at_distance(middle).expect("a reading");
        minimap.place(halfway.latlon, halfway.distance_m);
        let mut halfway_frame = straight(middle, 25.0, 0.0, 0.0);
        halfway_frame.minimap = Some(&minimap);
        let halfway_output = paint(&halfway_frame);
        let (plate, _, dot) = corner_map(&halfway_output);
        let behind =
            minimap_line(&halfway_output, corner_skin(plate).behind_ink()).expect("a ridden piece");
        let ahead = minimap_line(&halfway_output, MINIMAP_TRACK).expect("a piece to come");
        // The two pieces meet under the rider's dot: the ridden one is drawn over the track and covers the
        // joint, so the split still reads as one point.
        let near = |point: &egui::Pos2, dot: &egui::Pos2| {
            (point.x - dot.x).abs() < 0.5 && (point.y - dot.y).abs() < 0.5
        };
        assert!(
            near(behind.last().expect("a point"), &dot),
            "the ridden piece ends under the rider: {:?} against {dot:?}",
            behind.last()
        );
        assert!(
            near(ahead.first().expect("a point"), &dot),
            "and the piece to come starts there: {:?} against {dot:?}",
            ahead.first()
        );

        // At the end of the ride the whole track is behind.
        minimap.place(last.latlon, last.distance_m);
        let mut end_frame = straight(last.distance_m, 25.0, 0.0, 0.0);
        end_frame.minimap = Some(&minimap);
        let done = paint(&end_frame);
        assert!(
            minimap_line(&done, MINIMAP_TRACK).is_none(),
            "nothing of the route is still ahead"
        );
        let end_ink = corner_skin(corner_map(&done).0).behind_ink();
        let behind = minimap_line(&done, end_ink).expect("a ridden track");
        let (_, track, _) = corner_map(&done);
        assert!(
            (behind.len() as i32 - track.len() as i32).abs() <= 1,
            "the ridden line is the whole track: {} against {}",
            behind.len(),
            track.len()
        );

        // The split is by distance along the route, not by the nearest track point — and a hairpin is where
        // that difference shows: three quarters of the way out and back, the rider is standing exactly where
        // the outbound leg passed, and "nearest point" would call that outbound half the part behind.
        let hairpin = ElevationProfile::from_route(
            &bent_route(&[(300.0, 0.0), (300.0, 180.0)]),
            &ProfileConfig::default(),
        );
        let mut hairpin_map = MiniMap::of(&hairpin).expect("a corner map");
        let there = hairpin.at_distance(450.0).expect("a reading");
        hairpin_map.place(there.latlon, there.distance_m);
        let mut hairpin_frame = straight(450.0, 25.0, 0.0, 0.0);
        hairpin_frame.minimap = Some(&hairpin_map);
        let hairpin_output = paint(&hairpin_frame);
        let hairpin_ink = corner_skin(corner_map(&hairpin_output).0).behind_ink();
        let ridden = minimap_line(&hairpin_output, hairpin_ink).expect("a ridden piece");
        let still_to_come = minimap_line(&hairpin_output, MINIMAP_TRACK).expect("a piece to come");
        assert!(
            ridden.len() > still_to_come.len() * 2,
            "three quarters ridden is the long piece, however the route winds: {} against {}",
            ridden.len(),
            still_to_come.len()
        );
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
        let ctx = crate::ui::style::headless_context();
        let floor_top = |shift: f32| -> f32 {
            let arcade = straight(1_000.0, 25.0, 6.0, shift);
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
        let ctx = crate::ui::style::headless_context();
        let arcade = straight(1_000.0, 31.0, 0.0, 0.0);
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
        let ctx = crate::ui::style::headless_context();
        let plate_at = |travelled: f64| -> Option<egui::Rect> {
            let arcade = straight(travelled, 31.0, 0.0, 0.0);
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
        let ctx = crate::ui::style::headless_context();
        let read = |travelled: f64| {
            let arcade = straight(travelled, 31.0, 0.0, 0.0);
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
        let ctx = crate::ui::style::headless_context();
        let arcade = straight(4_800.0, 31.0, 2.5, 0.0);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area()),
                ..Default::default()
            },
            |ui| show(ui, &arcade),
        );
        output.textures_delta.clear();
        let edges = edge_lines(&output);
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
