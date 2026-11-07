//! The glider view: a side-scroller where the rider's **watts** are the wing.
//!
//! The idea was "flappy birds als weitere ansicht ... man muss genügend watt treten, damit der Vogel auf Höhe
//! bleibt" — and the one change that makes it work on a trainer is the one that changes the genre: Flappy Bird
//! is played with discrete taps, and a bike has no taps, it has **continuous power**. So the glider does not
//! flap; it *climbs while the rider is over the target and sinks while he is under it*:
//!
//! ```text
//! height' = k * (watts / target(gradient) - 1)
//! ```
//!
//! Exactly on the target holds the height. That makes the view a second needle on the same dial the trainer is
//! already turning — and it makes it *useful*: the glider is a "over/under target" display, and holding it in
//! the middle of the screen is holding the effort.
//!
//! Two rules it inherits from the arcade view, because both are about not lying to a rider:
//!
//! * **It is a view.** Missing a gate costs the streak, never the ride — nothing here can end, pause or change
//!   a ride, the trainer, or the recording.
//! * **The gates are laid out in metres**, by a hash of the gate's own number, so the same ride meets the same
//!   gates and riding a metre moves them by a metre.
//!
//! Where the watts are missing (no power meter on the trainer) it falls back to the cadence, which is a rough
//! conversion and says so: a view that stands still because a sensor is absent is worse than one that guesses
//! out loud.

use egui::{Align2, Color32, FontId, Rect, Stroke};

use crate::units::Units;

/// A gate every two hundred and fifty metres: at riding speed that is one every twenty to forty seconds — often
/// enough to be a rhythm, rare enough that a rider can look at the road between them.
const GATE_EVERY_M: f64 = 250.0;
/// Half the opening, as a share of the play area's height. A quarter of the height in total: tight enough to
/// need steering, wide enough that a rider holding the target fits through without thinking about it.
const GATE_HALF: f32 = 0.13;
/// How far the openings wander from the middle, as a share of the height.
const GATE_WANDER: f32 = 0.24;
/// The sky kept above the highest opening, as a share of the height: a gate pulled all the way up leaves a
/// sliver of a block against the top edge, which reads as the picture being cut off rather than as a gate.
const GATE_TOP_AIR: f32 = 0.16;
/// The play area is the drawing area less this much air, so a gate at the top or bottom is still a gate.
const PLAY_PAD: f32 = 26.0;
/// A band above the play area for what the cabinet says about the ride — the streak, and the notice that a gate
/// was missed. It is *taken out* of the play area rather than drawn over it, so neither the numbers nor the
/// gates end up half outside the picture ("die Statusinfo oben rutscht aus dem Bild"). In shares of the height.
const HEADER_OF_AREA: f32 = 0.085;
const HEADER_LEAST: f32 = 34.0;
/// Pixels per metre along the road: how far ahead a gate is drawn. A gate enters the screen when it is this
/// many metres away.
const PX_PER_M: f32 = 1.0;
/// How many gates are drawn ahead.
const GATES_AHEAD: usize = 4;
/// The glider sits this far into the picture, in shares of its width: near enough to see where it is going.
const GLIDER_X: f32 = 0.30;
/// The size of the glider, in shares of the play area's height.
const GLIDER_SIZE: f32 = 0.055;

/// The watts a rider has to hold to keep the height, before the gradient: a light endurance effort, because
/// the target is a *needed* effort, not a hard one.
const TARGET_BASE_W: f64 = 130.0;
/// How much the gradient adds to that target, per percent. Uphill costs more, downhill less — the same story
/// the trainer tells, which is what makes the glider agree with the ride.
const TARGET_PER_PCT_W: f64 = 20.0;
/// The target never goes below this: a descent is not a free pass to fall out of the sky.
const TARGET_FLOOR_W: f64 = 60.0;
/// How hard the difference between ridden and needed watts moves the glider, in shares of the height per second,
/// per one unit of the ratio (0.5 = half the target again above it).
const LIFT: f32 = 0.55;
/// The fastest the glider may climb or sink, in shares of the height per second.
const MAX_VY: f32 = 0.45;
/// The glider's own drag, so a push does not carry it forever.
const DRAG: f32 = 1.1;
/// Without a power meter, one turn of the cranks is worth this much: 85 rpm comes out near 190 W, which is a
/// plausible endurance effort and is at least the same shape as the real thing.
const WATTS_PER_RPM: f64 = 2.2;

const SKY: Color32 = Color32::from_rgb(12, 6, 26);
const SKY_NEAR: Color32 = Color32::from_rgb(44, 12, 60);
const GROUND: Color32 = Color32::from_rgb(24, 10, 34);
const HILLS: Color32 = Color32::from_rgb(30, 12, 48);
/// The gates: a body that is almost the sky and an edge that is the road's own cyan, so the whole cabinet is
/// one palette.
const GATE_BODY: Color32 = Color32::from_rgb(58, 20, 78);
const GATE_EDGE: Color32 = Color32::from_rgb(0, 230, 255);
const GLIDER: Color32 = Color32::from_rgb(255, 196, 40);
const GLIDER_EDGE: Color32 = Color32::from_rgb(255, 236, 160);
const READOUT: Color32 = Color32::from_rgb(0, 240, 255);
const GOOD: Color32 = Color32::from_rgb(120, 240, 140);
const FAULT: Color32 = Color32::from_rgb(235, 110, 110);

/// What the view remembers between frames — the glider's own flight, and what it has met.
///
/// It lives beside the ride screen and is stepped in the frame loop, where the frame's own length is known;
/// the drawing reads it and paints, and never changes it.
#[derive(Debug, Clone)]
pub struct Flight {
    /// Where the glider is, as a share of the play area's height: `0.0` on the ground, `1.0` at the ceiling.
    altitude: f32,
    /// How fast it is climbing, in shares per second.
    vy: f32,
    /// The last gate the glider has passed, so a gate is judged once.
    passed: u64,
    /// How many gates in a row were met cleanly.
    streak: u32,
    /// The best streak of this ride.
    best: u32,
    /// Seconds left of the "you just missed one" notice.
    stall_s: f32,
    /// Whether power had to be guessed from the cadence this frame.
    guessed: bool,
}

impl Default for Flight {
    fn default() -> Self {
        Self {
            altitude: 0.5,
            vy: 0.0,
            passed: 0,
            streak: 0,
            best: 0,
            stall_s: 0.0,
            guessed: false,
        }
    }
}

impl Flight {
    /// The watts the rider has to hold at this gradient.
    pub fn target_w(gradient_pct: f64) -> f64 {
        (TARGET_BASE_W + gradient_pct * TARGET_PER_PCT_W).max(TARGET_FLOOR_W)
    }

    /// One step of the flight: where the glider is, and whether it met the gate it just flew through.
    ///
    /// `dt_s` is the frame's own length (the caller owns the clock), `watts` is `None` when the trainer reports
    /// no power — then the cadence is used and the readout says so.
    pub fn advance(
        &mut self,
        dt_s: f32,
        watts: Option<f64>,
        cadence_rpm: Option<f64>,
        gradient_pct: f64,
        travelled_m: f64,
    ) {
        let dt = dt_s.clamp(0.0, 0.1);
        if dt == 0.0 {
            return;
        }
        let target = Self::target_w(gradient_pct);
        let ridden = match watts {
            Some(watts) => {
                self.guessed = false;
                watts
            }
            None => {
                // No power meter: the cadence, roughly. Said out loud in the corner rather than hidden.
                self.guessed = cadence_rpm.is_some();
                cadence_rpm.map(|rpm| rpm * WATTS_PER_RPM).unwrap_or(0.0)
            }
        };
        let ratio = ridden / target;
        // The one equation the whole view is: over the target climbs, under it sinks, on it holds.
        let accel = (ratio as f32 - 1.0) * LIFT;
        self.vy = (self.vy + accel * dt) * (1.0 - DRAG * dt).max(0.0);
        self.vy = self.vy.clamp(-MAX_VY, MAX_VY);
        self.altitude += self.vy * dt;

        self.stall_s = (self.stall_s - dt).max(0.0);

        // The ground and the ceiling are not death: they are a stall, which costs the streak and stops the glider
        // from leaving the picture. A view may not end a ride.
        if self.altitude <= 0.0 || self.altitude >= 1.0 {
            self.altitude = self.altitude.clamp(0.0, 1.0);
            if self.streak > 0 || self.vy.abs() > 0.05 {
                self.stall();
            }
            self.vy = 0.0;
        }

        // The gates: judge every one the rider has flown past since the last frame.
        while let Some(gate_m) = gate_distance(self.passed + 1)
            && travelled_m >= gate_m
        {
            self.passed += 1;
            let centre = gate_centre(self.passed);
            let inside = (self.altitude - centre).abs() <= GATE_HALF;
            if inside {
                self.streak += 1;
                self.best = self.best.max(self.streak);
            } else {
                self.stall();
            }
        }
    }

    /// A missed gate, or the ground: the streak goes, and the corner says why for a moment.
    fn stall(&mut self) {
        self.streak = 0;
        self.stall_s = 2.0;
    }

    pub fn altitude(&self) -> f32 {
        self.altitude
    }

    pub fn streak(&self) -> u32 {
        self.streak
    }

    pub fn best(&self) -> u32 {
        self.best
    }
}

/// The distance of gate `index` (one-based: the first gate stands at 250 m).
pub fn gate_distance(index: u64) -> Option<f64> {
    Some(index as f64 * GATE_EVERY_M)
}

/// Where gate `index` leaves its opening, as a share of the play area's height.
///
/// A hash of the gate's own number and nothing else: the same ride meets the same gates, gate 7 is in the same
/// place whether it is reached in five minutes or in twenty, and no state has to be carried for it.
pub fn gate_centre(index: u64) -> f32 {
    let tag = index.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let unit = ((tag >> 11) & 0xFFFF) as f32 / 65_535.0; // 0..1
    let wander = (unit - 0.5) * 2.0 * GATE_WANDER;
    // Kept clear of the edges: room below for the lower block, and GATE_TOP_AIR of sky above the highest
    // opening so the gate is a gate and not a sliver against the top edge.
    (0.5 + wander).clamp(GATE_HALF + 0.06, 1.0 - GATE_HALF - GATE_TOP_AIR)
}

/// What the glider view is told about the ride, once a frame.
pub struct Glider {
    pub travelled_m: f64,
    pub speed_kmh: f64,
    pub power_w: Option<f64>,
    pub cadence_rpm: Option<f64>,
    pub gradient_pct: f64,
    pub units: Units,
    pub paused: bool,
}

/// One frame of the glider view.
pub fn show(ui: &mut egui::Ui, glider: &Glider, flight: &Flight) {
    let area = ui.available_rect_before_wrap();
    if area.width() < 200.0 || area.height() < 140.0 {
        return;
    }
    let painter = ui.painter_at(area);
    // The header band comes off the top first: the play area starts under it, so nothing the game draws can
    // wander under the numbers or off the top edge.
    let header = (area.height() * HEADER_OF_AREA).max(HEADER_LEAST);
    let play = Rect::from_min_max(
        egui::pos2(area.min.x + PLAY_PAD, area.min.y + PLAY_PAD + header),
        egui::pos2(area.max.x - PLAY_PAD, area.max.y - PLAY_PAD),
    );

    draw_background(&painter, area, play);
    draw_gates(&painter, play, glider.travelled_m);
    draw_glider(&painter, play, flight);
    draw_readout(&painter, area, play, glider, flight);
    if glider.paused {
        painter.text(
            egui::pos2(area.center().x, play.center().y - play.height() * 0.20),
            Align2::CENTER_CENTER,
            "PAUSED",
            FontId::monospace((area.height() * 0.05).max(14.0)),
            Color32::from_gray(235),
        );
    }
}

/// The sky, two ranks of hills and the ground strip: enough scenery to give the flight a place without asking
/// attention from the rider.
fn draw_background(painter: &egui::Painter, area: Rect, play: Rect) {
    painter.rect_filled(area, 0.0, SKY);
    // A band of lighter sky behind the hills, so the picture has a horizon of its own.
    let horizon = play.top() + play.height() * 0.78;
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(area.min.x, horizon - play.height() * 0.22),
            area.max,
        ),
        0.0,
        SKY_NEAR,
    );
    for (rank, height, tint) in [(0, 0.22, HILLS), (1, 0.14, HILLS.gamma_multiply(1.4))] {
        let baseline = horizon + rank as f32 * 2.0;
        let half = play.width() * 0.16;
        let mut x = area.min.x - half;
        while x < area.max.x + half {
            let peak = baseline - play.height() * height;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x, baseline),
                    egui::pos2(x + half / 2.0, peak),
                    egui::pos2(x + half, baseline),
                ],
                tint,
                Stroke::NONE,
            ));
            x += half;
        }
    }
    painter.rect_filled(
        Rect::from_min_max(egui::pos2(area.min.x, play.bottom()), area.max),
        0.0,
        GROUND,
    );
    painter.line_segment(
        [
            egui::pos2(area.min.x, play.bottom()),
            egui::pos2(area.max.x, play.bottom()),
        ],
        Stroke::new(2.0, GATE_EDGE.gamma_multiply(0.5)),
    );
}

/// The gates ahead: an upper block and a lower one, with the opening between them.
fn draw_gates(painter: &egui::Painter, play: Rect, travelled_m: f64) {
    let first = (travelled_m / GATE_EVERY_M).floor().max(0.0) as u64;
    let width = (play.width() * 0.045).clamp(18.0, 64.0);
    let glider_x = play.left() + play.width() * GLIDER_X;
    for ahead in 0..=GATES_AHEAD as u64 {
        let index = first + ahead + 1;
        let Some(gate_m) = gate_distance(index) else {
            continue;
        };
        let metres = (gate_m - travelled_m) as f32;
        let x = glider_x + metres * PX_PER_M;
        // The opening is drawn from the far side of the glider's own column, so its approach reads as passing.
        if x < play.left() - width || x > play.right() {
            continue;
        }
        let centre = play.bottom() - play.height() * gate_centre(index);
        let half = play.height() * GATE_HALF;
        let top = Rect::from_min_max(
            egui::pos2(x, play.top()),
            egui::pos2(x + width, centre - half),
        );
        let bottom = Rect::from_min_max(
            egui::pos2(x, centre + half),
            egui::pos2(x + width, play.bottom()),
        );
        for block in [top, bottom] {
            if block.height() < 1.0 {
                continue;
            }
            painter.rect_filled(block, 4.0, GATE_BODY);
            painter.rect_stroke(
                block,
                4.0,
                Stroke::new(2.0, GATE_EDGE),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// The glider: a triangle, its nose tipped by how hard it is climbing. One shape and nothing else — the wing line
/// it had read as a second, smaller glider at riding distance.
fn draw_glider(painter: &egui::Painter, play: Rect, flight: &Flight) {
    let size = play.height() * GLIDER_SIZE;
    let x = play.left() + play.width() * GLIDER_X;
    let y = play.bottom() - play.height() * flight.altitude();
    let nose = (flight.vy * 0.5).clamp(-0.5, 0.5) * size;
    let points = vec![
        egui::pos2(x + size * 1.3, y + nose),
        egui::pos2(x - size, y - size * 0.75),
        egui::pos2(x - size, y + size * 0.75),
    ];
    painter.add(egui::Shape::convex_polygon(
        points,
        GLIDER,
        Stroke::new(1.5, GLIDER_EDGE),
    ));
}

/// What the cabinet says: the streak, the watts the rider is holding against the watts needed, the speed and
/// the distance — and, in the corner, the streak and the worst thing that just happened.
fn draw_readout(painter: &egui::Painter, area: Rect, play: Rect, glider: &Glider, flight: &Flight) {
    let size = (area.height() * 0.040).clamp(12.0, 34.0);
    let font = FontId::monospace(size);
    let small = FontId::monospace(size * 0.62);
    let left = area.min.x + size * 0.8;
    let bottom = area.max.y - size * 2.4;
    let target = Flight::target_w(glider.gradient_pct);
    let ridden = glider
        .power_w
        .or_else(|| glider.cadence_rpm.map(|rpm| rpm * WATTS_PER_RPM))
        .unwrap_or(0.0);
    let on_target = (ridden - target).abs() <= target * 0.08;
    painter.text(
        egui::pos2(left, bottom),
        Align2::LEFT_BOTTOM,
        format!("{ridden:.0} / {target:.0} W"),
        font.clone(),
        if on_target { GOOD } else { READOUT },
    );
    painter.text(
        egui::pos2(left, bottom + size * 1.1),
        Align2::LEFT_BOTTOM,
        if flight.guessed {
            "watts from the cadence - no power meter".to_string()
        } else {
            "watts ridden / watts needed".to_string()
        },
        small.clone(),
        Color32::from_gray(150),
    );
    painter.text(
        egui::pos2(area.max.x - size * 0.8, bottom),
        Align2::RIGHT_BOTTOM,
        format!(
            "{}  {:.0} {}",
            glider.units.format_distance(glider.travelled_m),
            glider.speed_kmh,
            glider.units.speed_unit()
        ),
        font,
        READOUT,
    );
    // The streak and the gate just missed sit in the header band, where they have the room to be read and are
    // never over the road the glider is flying through.
    painter.text(
        egui::pos2(area.center().x, play.top() - size * 0.9),
        Align2::CENTER_CENTER,
        format!("{} gates  ·  best {}", flight.streak(), flight.best()),
        FontId::monospace(size * 0.85),
        READOUT,
    );
    if flight.stall_s > 0.0 {
        painter.text(
            egui::pos2(area.max.x - size * 0.8, play.top() - size * 0.9),
            Align2::RIGHT_CENTER,
            "MISSED",
            FontId::monospace(size * 0.85),
            FAULT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_flight() -> Flight {
        Flight::default()
    }

    /// The whole mechanic in one place: over the target the glider climbs, under it sinks, exactly on it holds.
    #[test]
    fn the_glider_climbs_on_watts_above_the_target_and_sinks_below_it() {
        let target = Flight::target_w(0.0);
        let mut strong = new_flight();
        for _ in 0..60 {
            strong.advance(1.0 / 60.0, Some(target * 1.6), None, 0.0, 0.0);
        }
        assert!(
            strong.altitude() > 0.55,
            "hard pedalling climbs: {}",
            strong.altitude()
        );

        let mut weak = new_flight();
        for _ in 0..60 {
            weak.advance(1.0 / 60.0, Some(target * 0.3), None, 0.0, 0.0);
        }
        assert!(
            weak.altitude() < 0.45,
            "coasting sinks: {}",
            weak.altitude()
        );

        let mut even = new_flight();
        for _ in 0..120 {
            even.advance(1.0 / 60.0, Some(target), None, 0.0, 0.0);
        }
        assert!(
            (even.altitude() - 0.5).abs() < 0.01,
            "exactly on the target holds the height: {}",
            even.altitude()
        );
    }

    /// Uphill costs more: the target rises with the gradient, which is what makes the glider agree with the
    /// trainer instead of contradicting it.
    #[test]
    fn the_target_rises_with_the_gradient() {
        assert_eq!(Flight::target_w(0.0), TARGET_BASE_W);
        assert!(Flight::target_w(6.0) > Flight::target_w(0.0));
        assert!(Flight::target_w(-6.0) < Flight::target_w(0.0));
        assert_eq!(
            Flight::target_w(-30.0),
            TARGET_FLOOR_W,
            "a long descent is not a free pass out of the sky"
        );
    }

    /// Without a power meter the cadence flies the glider, and the view says that it had to guess.
    #[test]
    fn without_a_power_meter_the_cadence_flies_it() {
        let mut flight = new_flight();
        for _ in 0..60 {
            flight.advance(1.0 / 60.0, None, Some(90.0), 0.0, 0.0);
        }
        assert!(flight.guessed, "the readout has to admit the guess");
        assert!(
            flight.altitude() > 0.5,
            "ninety turns is above the target: {}",
            flight.altitude()
        );

        let mut still = new_flight();
        still.advance(1.0 / 60.0, None, None, 0.0, 0.0);
        assert!(!still.guessed, "with neither, there is nothing to guess");
    }

    /// The gates are laid out in metres by a hash of their own number: the same ride meets the same gates, and
    /// the horse's mouth is not needed to agree with itself.
    #[test]
    fn the_gates_are_the_same_every_ride() {
        assert_eq!(gate_distance(1), Some(GATE_EVERY_M));
        assert_eq!(gate_distance(4), Some(4.0 * GATE_EVERY_M));
        let places: Vec<f32> = (1..40).map(gate_centre).collect();
        assert_eq!(places, (1..40).map(gate_centre).collect::<Vec<f32>>());
        for place in &places {
            assert!(
                *place > GATE_HALF && *place < 1.0 - GATE_HALF,
                "an opening is never against the sky or the ground: {place}"
            );
            assert!(
                *place <= 1.0 - GATE_HALF - GATE_TOP_AIR + 0.0001,
                "and never pulled so far up that its gate is a sliver: {place}"
            );
        }
        assert!(
            places.iter().any(|place| *place < 0.45),
            "and they do wander: {places:?}"
        );
    }

    /// A gate met inside its opening keeps the streak, a gate missed costs it — and nothing about the ride is
    /// touched either way.
    #[test]
    fn a_gate_met_keeps_the_streak_and_a_gate_missed_costs_it() {
        let gate = gate_centre(1);
        let mut flight = new_flight();
        flight.altitude = gate;
        flight.advance(
            0.02,
            Some(Flight::target_w(0.0)),
            None,
            0.0,
            GATE_EVERY_M + 1.0,
        );
        assert_eq!(flight.streak(), 1, "flying through the opening counts");

        // The same ride, but the glider is nowhere near the opening of the second gate.
        flight.altitude = (gate_centre(2) + 0.5).clamp(0.0, 1.0);
        flight.stall_s = 0.0;
        flight.advance(
            0.02,
            Some(Flight::target_w(0.0)),
            None,
            0.0,
            2.0 * GATE_EVERY_M + 1.0,
        );
        assert_eq!(flight.streak(), 0, "a missed gate costs the streak");
        assert!(flight.stall_s > 0.0, "and the corner says so");
        assert_eq!(flight.best(), 1, "the best of the ride stays");
    }

    /// The ground is a stall, not a death: a view may not end a ride, and the glider stays in the picture.
    #[test]
    fn the_ground_is_a_stall_not_a_death() {
        let mut flight = new_flight();
        flight.streak = 4;
        flight.altitude = 0.02;
        for _ in 0..120 {
            flight.advance(1.0 / 60.0, Some(0.0), None, 0.0, 0.0);
        }
        assert_eq!(flight.altitude(), 0.0, "the glider stands on the ground");
        assert_eq!(flight.streak(), 0, "and the streak is gone");
    }

    /// One frame paints the gates, the glider and the numbers — and the glider sits where the flight says.
    #[test]
    fn one_frame_paints_the_gates_and_the_glider() {
        let ctx = crate::ui::style::headless_context();
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let glider = Glider {
            travelled_m: 240.0,
            speed_kmh: 28.0,
            power_w: Some(180.0),
            cadence_rpm: Some(80.0),
            gradient_pct: 2.0,
            units: Units::Metric,
            paused: false,
        };
        let flight = Flight {
            altitude: 0.7,
            ..Flight::default()
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| show(ui, &glider, &flight),
        );
        output.textures_delta.clear();

        let gate_blocks = output
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => rect.fill == GATE_BODY,
                _ => false,
            })
            .count();
        assert!(
            gate_blocks >= 2 && gate_blocks % 2 == 0,
            "every gate is two blocks with an opening between them: {gate_blocks}"
        );
        let distinct: std::collections::BTreeSet<i32> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == GATE_BODY => Some(rect.rect.left() as i32),
                _ => None,
            })
            .collect();
        assert!(
            distinct.len() >= 2,
            "more than one gate is on the screen at riding speed: {distinct:?}"
        );
        let glider_shapes = output
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                egui::Shape::Path(path) => matches!(
                    path.stroke.color,
                    egui::epaint::ColorMode::Solid(colour) if colour == GLIDER_EDGE
                ),
                _ => false,
            })
            .count();
        assert!(
            glider_shapes >= 1,
            "and the glider is drawn: {glider_shapes}"
        );
        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|text| text.contains("180 / 170 W")),
            "the watts ridden against the watts needed: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("gates")),
            "and the streak: {texts:?}"
        );
        // The status has a band of its own above the play area, and nothing is drawn under it or over it.
        let header_bottom = 900.0 * 0.0 + PLAY_PAD + (900.0 * HEADER_OF_AREA).max(HEADER_LEAST);
        let streaks = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().contains("gates") => {
                    Some(text.pos.y + text.galley.size().y / 2.0)
                }
                _ => None,
            });
        for centre in streaks {
            assert!(
                centre > 0.0 && centre < header_bottom,
                "the streak stands in the header band, not above the picture: {centre} of {header_bottom}"
            );
        }
        for clipped in &output.shapes {
            if let egui::Shape::Rect(rect) = &clipped.shape
                && rect.fill == GATE_BODY
            {
                assert!(
                    rect.rect.top() >= header_bottom - 0.5,
                    "a gate reaches into the header: {:?}",
                    rect.rect
                );
            }
        }
    }
}
