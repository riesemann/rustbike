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
/// Where the **first** gate stands — five spacings out rather than one.
///
/// A picture is about a kilometre of road wide (a pixel is a metre, and the glider sits at 30 % of the width, so
/// roughly 1.3 km of it lies ahead), and a gate at 250 m would therefore stand in the *middle* of the picture the
/// moment a ride starts: the view would begin with three or four gates already hanging there, and the first thing
/// the rider sees is a game that is already running. With the first gate out here, the picture starts empty and
/// every gate arrives the way the others do — from the right rim, fading in ([`gate_appear`]).
///
/// A constant and not a share of the width on purpose: the layout is what the *ride* is measured against (the
/// flight judges a gate when the distance passes it), so it must not move when the window does. On a much wider
/// window than this the first gate is that much further inside the picture; the cost of the other choice — gates
/// that jump when a window is resized — is paid by the ride.
const GATE_FIRST_M: f64 = 1_250.0;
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
/// How far a gate has to come in from the right before it is drawn at full strength, in pixels of road.
///
/// The other end of the fade-out, and deliberately shorter than it: a gate arriving is news, and news that takes
/// as long to arrive as it takes to leave would read as fog. Measured on the gate's **leading** edge, so it
/// starts to appear the moment that edge crosses the rim — which is the whole point: it used to be dropped until
/// half of it was already inside the picture, and that is what popped.
const GATE_ENTER_PX: f32 = 40.0;
/// How many verdicts the flight keeps.
///
/// Every gate still **on the picture** behind the glider needs its own: it is drawn with the answer in its colour,
/// and a verdict that had been dropped would turn a gate the rider has just flown through back into an unjudged
/// one. How many that is depends on how wide the window is — a pixel is a metre, and the glider sits at 30 % of the
/// width, so a picture three kilometres wide shows a dozen of them. Generous on purpose: these are a handful of
/// numbers, and being short of one is a wrong picture.
const VERDICTS_KEPT: usize = 12;
/// The glider sits this far into the picture, in shares of its width: near enough to see where it is going.
const GLIDER_X: f32 = 0.30;

/// The **speed lines** of the opening stretch: a few pale streaks that scroll past while there is no gate in the
/// picture yet.
///
/// A rider who has just started has nothing to aim at and nothing to read the road by — the gates are a
/// kilometre out ([`GATE_FIRST_M`]) and the numbers are in the corner — so the streaks are what says "this is
/// moving, and this is how fast". They are laid out exactly like the gates (one every [`STREAK_EVERY_M`] of road,
/// placed by a hash of their own number), which is what makes them move at the ride's own speed: a metre is a
/// pixel, so a streak that passed passed because the rider rode it.
///
/// **They belong to the road before the first gate**, and that is the whole of their lifetime: the last streak
/// stands some way short of [`GATE_FIRST_M`], so the layer simply **runs out of the picture** — streak after streak
/// scrolling off the left rim while the first gate comes in from the right. Nothing is switched off, so nothing
/// can be switched off abruptly; the stretch is over when its last line has left.
const STREAK_EVERY_M: f64 = 130.0;
/// How long a streak is at [`STREAK_FULL_KMH`], in pixels of road, and the speed at which it is at its longest
/// and brightest. Below that it shrinks towards [`STREAK_LEAST`]; above it it stops growing, so a fast ride does
/// not turn the picture into a comb.
const STREAK_LEN_M: f32 = 52.0;
const STREAK_FULL_KMH: f64 = 32.0;
const STREAK_LEAST: f32 = 0.35;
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
/// The streaks: pale, and a shade of the sky rather than of the gates, so nothing in the opening stretch is read
/// as something to aim at.
const STREAK: Color32 = Color32::from_rgb(108, 96, 134);
/// How opaque a streak is at its faintest and at its strongest — both below the gates' own strength, because the
/// lines are a **hint**: a rider has to be able to read the road and the gates through them, and a hint that wins
/// over the thing it points at is not a hint.
const STREAK_ALPHA: (f32, f32) = (0.20, 0.62);
/// How wide the corridor is **where the stretch begins**, as a half-width in shares of the play area's height:
/// wider than the gate's opening, so there is something to steer in and something to correct — and it narrows to
/// exactly [`GATE_HALF`] by the time the first gate arrives.
const STREAK_CORRIDOR_HALF: f32 = 0.24;
/// The corridor never reaches the ground strip or the top edge, whatever the first gate's opening is: a line in
/// the scenery is a line nobody reads.
const STREAK_CORRIDOR_MARGIN: f32 = 0.02;
/// Where inside the corridor a line may sit: kept off its very edges, so the outermost lines are the band's rim.
const STREAK_INSIDE: (f32, f32) = (0.06, 0.94);
const GOOD: Color32 = Color32::from_rgb(120, 240, 140);
const FAULT: Color32 = Color32::from_rgb(235, 110, 110);

/// Why the streak just ended.
///
/// Two causes, and they are not the same news: a gate flown past outside its opening is a **miss**, while the
/// ground (or the sky) is a **stall** — the corner used to say `MISSED` for both, so a rider who had not pedalled
/// yet was told he had missed a gate that was a kilometre away and not yet in the picture. What the view does
/// about it is the same either way: the streak goes, the glider stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// A gate passed outside its opening.
    Missed,
    /// Flown into the ground, or into the ceiling.
    Stalled,
}

impl Notice {
    /// The one word the corner says.
    pub fn word(self) -> &'static str {
        match self {
            Notice::Missed => "MISSED",
            Notice::Stalled => "STALLED",
        }
    }
}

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
    /// The verdicts of the last few gates, oldest first: whether each was flown through. What lets a passed
    /// gate keep its answer while it is still on the picture — the gate itself is what says green or red.
    judged: Vec<(u64, bool)>,
    /// How many gates in a row were met cleanly.
    streak: u32,
    /// The best streak of this ride.
    best: u32,
    /// What just happened to the streak, and how many seconds are left of saying it.
    notice: Option<Notice>,
    notice_s: f32,
    /// Whether power had to be guessed from the cadence this frame.
    guessed: bool,
}

impl Default for Flight {
    fn default() -> Self {
        Self {
            altitude: 0.5,
            vy: 0.0,
            passed: 0,
            judged: Vec::new(),
            notice: None,
            notice_s: 0.0,
            streak: 0,
            best: 0,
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

        self.notice_s = (self.notice_s - dt).max(0.0);

        // The ground and the ceiling are not death: they are a stall, which costs the streak and stops the glider
        // from leaving the picture. A view may not end a ride.
        if self.altitude <= 0.0 || self.altitude >= 1.0 {
            self.altitude = self.altitude.clamp(0.0, 1.0);
            if self.streak > 0 || self.vy.abs() > 0.05 {
                self.stall(Notice::Stalled);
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
                self.stall(Notice::Missed);
            }
            // Kept, so the gate can say which it was while it is still being drawn. Trimmed by count rather
            // than by time: what matters is that every gate still on the picture has its answer.
            self.judged.push((self.passed, inside));
            if self.judged.len() > VERDICTS_KEPT {
                self.judged.remove(0);
            }
        }
    }

    /// A missed gate, or the ground: the streak goes, and the corner says which for a moment.
    fn stall(&mut self, reason: Notice) {
        self.streak = 0;
        self.notice = Some(reason);
        self.notice_s = 2.0;
    }

    /// What the corner is saying, if anything: the last thing that cost the streak, for as long as it is worth
    /// reading. `None` once the two seconds are up — the *word* is the readout's business, and which of the two
    /// it was is this one's.
    pub fn notice(&self) -> Option<Notice> {
        if self.notice_s > 0.0 {
            self.notice
        } else {
            None
        }
    }

    pub fn altitude(&self) -> f32 {
        self.altitude
    }

    /// Whether gate `index` was flown through — `None` while it has not been reached yet.
    ///
    /// The view's own question: a gate behind the glider is drawn with the answer in its colour, and a gate
    /// ahead is drawn without one.
    pub fn verdict(&self, index: u64) -> Option<bool> {
        self.judged
            .iter()
            .find(|(gate, _)| *gate == index)
            .map(|(_, met)| *met)
    }

    pub fn streak(&self) -> u32 {
        self.streak
    }

    pub fn best(&self) -> u32 {
        self.best
    }
}

/// The distance of gate `index` (one-based: the first gate stands at [`GATE_FIRST_M`], then every
/// [`GATE_EVERY_M`]).
pub fn gate_distance(index: u64) -> Option<f64> {
    if index == 0 {
        return Some(0.0);
    }
    Some(GATE_FIRST_M + (index as f64 - 1.0) * GATE_EVERY_M)
}

/// The last gate the rider has passed at `travelled_m` — the inverse of [`gate_distance`], and `0` before the
/// first one.
///
/// Beside the layout rather than worked out again where it is used: the two have to agree about where the gates
/// are, and while the first one stood one spacing out, `travelled / GATE_EVERY_M` happened to be right. It is
/// not any more, and a second copy of the rule would have gone on working by accident until it did not.
pub fn gate_index(travelled_m: f64) -> u64 {
    if travelled_m < GATE_FIRST_M {
        return 0;
    }
    (1.0 + ((travelled_m - GATE_FIRST_M) / GATE_EVERY_M).floor()) as u64
}

/// Where the streak of `index` runs, as a share of the play area's height.
///
/// The lines are a **corridor** that opens into the first gate: a band centred on the gate's opening, wider where
/// the stretch begins and exactly the opening's height by the time a rider reaches it ([`corridor`]), with the
/// lines scattered *inside* it by a hash of their own number ([`streak_inside`]).
///
/// A corridor rather than one line, because there is something to aim *between*: a rider who keeps the lines
/// around him is keeping the aim, and he can see how much he still has to climb by how much the band is still
/// leaning. One line would be an answer rather than a hint, and a hint is what this view has room for.
pub fn streak_height(index: u64) -> f32 {
    let share = lead_share(index);
    let (lower, upper) = corridor(share);
    lower + (upper - lower) * streak_inside(index)
}

/// The corridor at `share` of the way to the gate, as `(lower, upper)` in shares of the play area's height.
///
/// Widest where the stretch begins and **exactly the gate's opening** at `share == 1`: centred on the aim
/// throughout, so following it is following the aim, and narrow enough at the end that a rider inside it is
/// inside the gate. Kept off the picture's own edges by [`STREAK_CORRIDOR_MARGIN`].
pub fn corridor(share: f32) -> (f32, f32) {
    let aim = gate_centre(1);
    let half = GATE_HALF + (STREAK_CORRIDOR_HALF - GATE_HALF) * (1.0 - share.clamp(0.0, 1.0));
    (
        (aim - half).max(STREAK_CORRIDOR_MARGIN),
        (aim + half).min(1.0 - STREAK_CORRIDOR_MARGIN),
    )
}

/// Where a line sits **inside** the corridor, `0..=1`: its own hash of its own number, so the band has texture
/// rather than being one line drawn several times, and the same ride gets the same lines in the same places.
pub fn streak_inside(index: u64) -> f32 {
    let tag = index.wrapping_mul(0x2545_F491_4F6C_DD1D);
    let unit = ((tag >> 13) & 0xFFFF) as f32 / 65_535.0;
    // Off the corridor's own edges, so the outer lines read as the band's rim rather than as a coincidence.
    let (least, most) = STREAK_INSIDE;
    least + unit * (most - least)
}

/// How far a streak stands along the stretch towards the gate, `0..=1`: the last line is at the gate's own stretch
/// of road (`1.0`), the first at the beginning of it.
///
/// Split out from the height so the *corridor* can be checked on its own — a test that only looked at the drawn
/// heights would be re-deriving the arithmetic it is testing.
pub fn lead_share(index: u64) -> f32 {
    let last = (GATE_FIRST_M / STREAK_EVERY_M).floor() as u64;
    if last == 0 {
        return 1.0;
    }
    (index as f32 / last as f32).clamp(0.0, 1.0)
}

/// The colour a streak is drawn in at this speed: paler the slower the ride, and **never** as strong as a gate —
/// see [`STREAK_ALPHA`].
pub fn streak_colour(speed_kmh: f64) -> Color32 {
    let (least, most) = STREAK_ALPHA;
    STREAK.gamma_multiply(least + (most - least) * streak_scale(speed_kmh))
}

/// How long and how bright a streak is at this speed, as a share of its full length: [`STREAK_LEAST`] at a crawl,
/// `1.0` at [`STREAK_FULL_KMH`] and above.
///
/// The **length** is the speed cue the moving picture cannot give on its own: a metre is a pixel, so a streak
/// passes at whatever the rider is riding, and at three kilometres an hour that is a slow drift. A longer streak
/// for a faster ride is what reads as speed at a glance.
pub fn streak_scale(speed_kmh: f64) -> f32 {
    let share = (speed_kmh.max(0.0) / STREAK_FULL_KMH) as f32;
    share.clamp(STREAK_LEAST, 1.0)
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

/// How visible a gate is once it is **behind** the glider, from the edge that is still in the picture — its
/// trailing one: full while the gate is beside the glider, nothing once its last pixel has left by the left rim.
///
/// The fade is what makes a passed gate leave the way it arrived — it is not that a gate has to go, it is that
/// it must not blink out at the very moment the rider has just earned its answer. And it is measured on the
/// trailing edge rather than the middle, so the gate is still faintly there while any of it is: a sliver that
/// stays at full strength (or vanishes half-drawn) is the same mistake at the other end. `1.0` for anything
/// still ahead of the glider, so one rule covers the whole row of gates.
pub fn gate_fade(trailing_x: f32, left_edge: f32, glider_x: f32) -> f32 {
    if glider_x <= left_edge {
        return 1.0;
    }
    ((trailing_x - left_edge) / (glider_x - left_edge)).clamp(0.0, 1.0)
}

/// How visible a gate is while it is **coming in** from the right, from its **leading** edge: nothing at the
/// rim, full once it has come [`GATE_ENTER_PX`] in.
///
/// Shorter than the fade-out on purpose (see the constant). It is what stops a gate from appearing as a hard
/// edge at a third of its own width — the rim is where a gate begins, not where half of it already is.
pub fn gate_appear(leading_x: f32, right_edge: f32) -> f32 {
    ((right_edge - leading_x) / GATE_ENTER_PX).clamp(0.0, 1.0)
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
    draw_gates(&painter, area, play, glider.travelled_m, flight);
    // The opening stretch's own lines, drawn with it and never switched off: they run out of the picture on their
    // own, because their road ends where the first gate stands.
    draw_speed_lines(&painter, area, play, glider.travelled_m, glider.speed_kmh);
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

/// The speed lines of the opening stretch: short horizontal streaks that scroll past at the ride's own speed.
///
/// One every [`STREAK_EVERY_M`] of road from the one nearest the left rim, up to the last one that stands before
/// the first gate — the road they belong to. Each at its own height, each as long and as bright as the speed says,
/// and each drawn until it has scrolled off the left rim: that is how the stretch ends, by running out.
fn draw_speed_lines(
    painter: &egui::Painter,
    area: Rect,
    play: Rect,
    travelled_m: f64,
    speed_kmh: f64,
) {
    let glider_x = play.left() + play.width() * GLIDER_X;
    let scale = streak_scale(speed_kmh);
    let length = STREAK_LEN_M * scale;
    let colour = streak_colour(speed_kmh);
    let thickness = (play.height() * 0.006).clamp(1.0, 3.0);
    // The lowest-numbered streak that can still be on the picture, so a ride that has been going a while does
    // not walk through hundreds of them to draw the same few. Clamped to the first streak **once**, before the
    // range is walked: clamping inside the loop draws the first one over and over.
    let lowest = ((travelled_m - (glider_x - area.min.x) as f64) / STREAK_EVERY_M).floor() as i64;
    let start = lowest.max(1) as u64;
    // ...and the range ends at the last streak of the opening stretch: the one before the first gate. Short by
    // construction — a dozen at most — so the loop needs no count of its own.
    let last = (GATE_FIRST_M / STREAK_EVERY_M).floor() as u64;
    for index in start..=last {
        let metres = (index as f64 * STREAK_EVERY_M - travelled_m) as f32;
        let x = glider_x + metres * PX_PER_M;
        if x + length < area.min.x || x > area.max.x {
            continue;
        }
        let y = play.bottom() - play.height() * streak_height(index);
        painter.line_segment(
            [egui::pos2(x, y), egui::pos2(x + length, y)],
            Stroke::new(thickness, colour),
        );
    }
}

/// The gates: an upper block and a lower one, with the opening between them.
///
/// **The ones just flown through are drawn too**, behind the glider, and they say what they were: the edge of a
/// gate the rider met is green, one he missed is red, and one still ahead wears the cabinet's own cyan — the
/// gate a rider is aiming at cannot be a verdict, because there is none yet. A passed gate **fades** on its way
/// out ([`gate_fade`]): full at the glider's column, gone at the picture's left rim. It used to be dropped the
/// instant it was passed, which threw away the only feedback this view has, right at the moment it was earned.
fn draw_gates(painter: &egui::Painter, area: Rect, play: Rect, travelled_m: f64, flight: &Flight) {
    let width = (play.width() * 0.045).clamp(18.0, 64.0);
    let glider_x = play.left() + play.width() * GLIDER_X;
    // Which gates a frame draws is the **road the picture covers**, one gate either side of it — not a fixed count
    // of them. It used to be a count (four ahead, four behind), and because a pixel is a metre that count is a
    // distance: a gate joined the drawing only once the rider was close enough for the counter to allow it, which
    // on a wide window was well inside the picture — so it popped in at full strength, half-way up the screen.
    // With the range taken from the rims, a gate is drawn from the moment its leading edge is at the right rim,
    // which is exactly where its fade-in starts ([`gate_appear`]).
    let behind_m = (glider_x - area.min.x).max(0.0) as f64;
    let ahead_m = (area.max.x - glider_x).max(0.0) as f64;
    // One-based gates: gate 1 stands at [`GATE_FIRST_M`], so the range never reaches index 0.
    let from = gate_index(travelled_m - behind_m).max(1);
    let to = gate_index(travelled_m + ahead_m) + 1;
    for index in from..=to {
        let Some(gate_m) = gate_distance(index) else {
            continue;
        };
        let metres = (gate_m - travelled_m) as f32;
        let x = glider_x + metres * PX_PER_M;
        // Both rims are the **picture's**, not the play area's: a gate is drawn exactly while some of it is
        // inside the picture, and the play area's padding is part of the picture the rider sees.
        if x + width < area.min.x || x > area.max.x {
            continue;
        }
        let (edge, body, behind) = match flight.verdict(index) {
            // Still to come: drawn in the cabinet's own colour.
            None => (GATE_EDGE, GATE_BODY, 1.0),
            Some(met) => {
                let verdict = if met { GOOD } else { FAULT };
                (
                    verdict,
                    GATE_BODY.lerp_to_gamma(verdict, 0.35),
                    gate_fade(x + width, area.min.x, glider_x),
                )
            }
        };
        // ...and multiplied by how much of it has arrived, so nothing appears as a hard edge at the rim.
        let fade = behind * gate_appear(x, area.max.x);
        if fade <= 0.0 {
            continue;
        }
        let edge = edge.gamma_multiply(fade);
        let body = body.gamma_multiply(fade);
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
            painter.rect_filled(block, 4.0, body);
            painter.rect_stroke(block, 4.0, Stroke::new(2.0, edge), egui::StrokeKind::Inside);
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
    if let Some(notice) = flight.notice() {
        painter.text(
            egui::pos2(area.max.x - size * 0.8, play.top() - size * 0.9),
            Align2::RIGHT_CENTER,
            notice.word(),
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
        assert_eq!(gate_distance(1), Some(GATE_FIRST_M));
        assert_eq!(gate_distance(4), Some(GATE_FIRST_M + 3.0 * GATE_EVERY_M));
        assert_eq!(
            gate_distance(2).expect("gate 2") - gate_distance(1).expect("gate 1"),
            GATE_EVERY_M,
            "the spacing is the spacing, however far out the first one stands"
        );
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
            gate_distance(1).expect("gate 1") + 1.0,
        );
        assert_eq!(flight.streak(), 1, "flying through the opening counts");

        // The same ride, but the glider is nowhere near the opening of the second gate.
        flight.altitude = (gate_centre(2) + 0.5).clamp(0.0, 1.0);
        flight.notice_s = 0.0;
        flight.advance(
            0.02,
            Some(Flight::target_w(0.0)),
            None,
            0.0,
            gate_distance(2).expect("gate 2") + 1.0,
        );
        assert_eq!(flight.streak(), 0, "a missed gate costs the streak");
        assert_eq!(
            flight.notice(),
            Some(Notice::Missed),
            "and the corner says what it was"
        );
        assert_eq!(flight.notice().expect("a notice").word(), "MISSED");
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

    /// A gate is drawn **behind** the glider after it has been flown through, fading towards the picture's left
    /// rim — instead of vanishing at the moment its answer was earned, which is what this view used to do.
    #[test]
    fn a_passed_gate_stays_on_the_picture_and_fades_out() {
        let mut flight = new_flight();
        flight.altitude = gate_centre(1);
        // Flown through the opening of gate 1, so its verdict is kept.
        flight.advance(
            0.02,
            Some(Flight::target_w(0.0)),
            None,
            0.0,
            gate_distance(1).expect("gate 1") + 5.0,
        );
        assert_eq!(flight.verdict(1), Some(true));

        let glider_x = PLAY_PAD + (1400.0 - 2.0 * PLAY_PAD) * GLIDER_X;
        let first = gate_distance(1).expect("gate 1");
        // Gate 1's own block, as a frame with the rider `travelled_m` along would draw it.
        let gate_1 = |travelled_m: f64| {
            let x = glider_x + (first - travelled_m) as f32;
            gates(travelled_m, &flight)
                .into_iter()
                .find(|(rect, _, _)| (rect.left() - x).abs() < 1.0)
        };

        // Just past it: still drawn, and green.
        let close = gate_1(first + 5.0).expect("the gate just flown through is still drawn");
        assert!(
            close.2.g() > close.2.r(),
            "and it says the rider met it: {close:?}"
        );

        // A hundred metres later it is still there — and dimmer, which is the fade.
        let further = gate_1(first + 120.0).expect("it is still on the picture");
        assert!(
            further.2.g() < close.2.g(),
            "a passed gate fades on its way out: {:?} then {:?}",
            close.2,
            further.2
        );

        // And it is gone by the rim rather than blinking out somewhere in the middle of the picture.
        assert!(
            gate_1(first + 700.0).is_none(),
            "a gate is gone before the edge it left by"
        );
        // And the rule for both rims is the same one: a gate is drawn **exactly while some of it is inside the
        // picture** — nothing is ever painted wholly outside it, on either end.
        for travelled in [first + 5.0, first + 120.0, first + 400.0, first + 700.0] {
            for (rect, _, _) in gates(travelled, &flight) {
                assert!(
                    rect.max.x > 0.0 && rect.min.x < 1400.0,
                    "a gate is drawn only while some of it is inside the picture: {rect:?}"
                );
            }
        }
    }

    /// The ground is not a missed gate: the corner used to say `MISSED` for both, so a rider who had not pedalled
    /// yet was told he had missed a gate a kilometre out — which was not in the picture at all.
    #[test]
    fn the_corner_does_not_call_the_ground_a_missed_gate() {
        let mut flight = new_flight();
        // No watts: the glider sinks and touches down, which is a stall and nothing to do with a gate.
        for _ in 0..120 {
            flight.advance(1.0 / 60.0, Some(0.0), None, 0.0, 0.0);
        }
        assert_eq!(
            flight.notice(),
            Some(Notice::Stalled),
            "the corner says what actually happened"
        );
        assert_eq!(flight.notice().expect("a notice").word(), "STALLED");
        assert_ne!(
            flight.notice().expect("a notice").word(),
            Notice::Missed.word()
        );

        // And the picture says it too, one frame after the touchdown — with no gate anywhere.
        let texts = drawn_texts(0.0, 0.0, &flight);
        assert!(
            texts.iter().any(|text| text.contains("STALLED")),
            "the corner says STALLED: {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("MISSED")),
            "and never MISSED while no gate has been missed: {texts:?}"
        );

        // The notice runs out on its own, so a rider is not told about it forever.
        for _ in 0..180 {
            flight.advance(1.0 / 60.0, Some(0.0), None, 0.0, 0.0);
        }
        assert_eq!(flight.notice(), None, "two seconds and the corner is quiet");
    }

    /// The opening stretch — before the first gate is anywhere near — carries a few **speed lines**: pale streaks
    /// that scroll past at the ride's own speed, so a rider who has just started can see that the world is moving
    /// and roughly how fast. The first gate arriving is what ends them.
    #[test]
    fn the_opening_stretch_carries_speed_lines() {
        let flight = new_flight();
        let opening = speed_lines(0.0, 24.0, &flight);
        assert!(opening.len() >= 3, "a few streaks, not one: {opening:?}");
        let heights: std::collections::BTreeSet<i32> = opening
            .iter()
            .map(|(from, _, _)| from.y.round() as i32)
            .collect();
        assert_eq!(
            heights.len(),
            opening.len(),
            "each at its own height: {opening:?}"
        );
        assert!(
            opening
                .iter()
                .all(|(from, to, _)| (from.y - to.y).abs() < 0.01),
            "and horizontal, because the road is: {opening:?}"
        );

        // They belong to the road **before the first gate**: even here, with the whole stretch on the picture,
        // the furthest streak stands short of it — nothing of the opening stretch is drawn beyond the gate.
        let glider_x = PLAY_PAD + (1400.0 - 2.0 * PLAY_PAD) * GLIDER_X;
        let rightmost = opening.iter().map(|(_, to, _)| to.x).fold(0.0, f32::max);
        let first_gate_x = glider_x + GATE_FIRST_M as f32;
        assert!(
            rightmost < first_gate_x,
            "the last line stands before the first gate: {rightmost:.1} < {first_gate_x:.1}"
        );

        // And they are **not** switched off when the gates appear: they scroll out of the picture one after
        // another instead of vanishing, which is the whole point of the stretch having an end in the road rather
        // than a switch.
        let count = |travelled_m: f64| speed_lines(travelled_m, 24.0, &flight).len();
        let gate_arrives = GATE_FIRST_M - (1400.0 - glider_x) as f64;
        assert!(
            count(gate_arrives) > 0,
            "the first gate arriving does not wipe them out: {} at {gate_arrives:.0} m",
            count(gate_arrives)
        );
        assert!(
            count(600.0) > count(1_200.0) && count(1_200.0) > 0,
            "they thin out as they leave: {} - {}",
            count(600.0),
            count(1_200.0)
        );
        assert_eq!(
            count(GATE_FIRST_M + 1_000.0),
            0,
            "and the stretch is over once its last line has run out"
        );

        // And the corridor is **drawn**, not only computed: with the whole stretch on the picture, the band
        // narrows towards the gate — the sign and the scale of that height are pinned here — and the line nearest
        // the gate runs inside its opening, which is where the rider is being led.
        let header = (900.0 * HEADER_OF_AREA).max(HEADER_LEAST);
        let play_bottom = 900.0 - PLAY_PAD;
        let play_height = play_bottom - (PLAY_PAD + header);
        let height_at = |y: f32| (play_bottom - y) / play_height;
        let mut drawn = speed_lines(300.0, 24.0, &flight);
        drawn.sort_by(|a, b| a.0.x.partial_cmp(&b.0.x).expect("a position"));
        let band = |lines: &[(egui::Pos2, egui::Pos2, Color32)]| {
            let heights: Vec<f32> = lines.iter().map(|(from, _, _)| height_at(from.y)).collect();
            heights.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                - heights.iter().copied().fold(f32::INFINITY, f32::min)
        };
        let (near, far) = (drawn.split_at(drawn.len() - 2).1, drawn.split_at(2).0);
        assert!(
            band(near) < band(far),
            "the band is narrower at the gate end of the picture: {:.3} against {:.3}",
            band(near),
            band(far)
        );
        let aim = gate_centre(1);
        let nearest = height_at(drawn.last().expect("a line").0.y);
        assert!(
            (aim - GATE_HALF..=aim + GATE_HALF).contains(&nearest),
            "and the line at the gate runs inside its opening: {nearest} not in {}..{}",
            aim - GATE_HALF,
            aim + GATE_HALF
        );

        // A faster ride draws a longer streak: that is the speed cue the moving picture cannot give alone.
        let slow = speed_lines(0.0, 5.0, &flight);
        let fast = speed_lines(0.0, 40.0, &flight);
        assert!(
            longest(&fast) > longest(&slow),
            "40 km/h streaks are longer than 5 km/h ones: {:.1} vs {:.1}",
            longest(&fast),
            longest(&slow)
        );
        assert_eq!(streak_scale(0.0), STREAK_LEAST, "standing still, the least");
        assert_eq!(streak_scale(STREAK_FULL_KMH), 1.0, "full at the reference");
        assert_eq!(streak_scale(200.0), 1.0, "and no longer above it");
    }

    /// The lines are a **corridor into the first gate**: a band centred on the gate's opening, wide where the
    /// rider still has a kilometre to correct, and exactly the opening's height at the gate — with the lines
    /// scattered inside it, so there is something to aim *between* rather than one line to follow.
    #[test]
    fn the_lines_form_a_corridor_into_the_first_gate() {
        let last = (GATE_FIRST_M / STREAK_EVERY_M).floor() as u64;
        let aim = gate_centre(1);

        // The mouth of the corridor **is** the gate's opening, and it is wider at the start of the stretch — the
        // two ends of the rule, checked on their own before anything is drawn.
        let mouth = corridor(1.0);
        assert!(
            (mouth.0 - (aim - GATE_HALF)).abs() < 1e-6
                && (mouth.1 - (aim + GATE_HALF)).abs() < 1e-6,
            "at the gate the corridor is the opening: {mouth:?}"
        );
        let start = corridor(0.0);
        assert!(
            start.1 - start.0 > mouth.1 - mouth.0,
            "and it is wider where the stretch begins: {:.3} against {:.3}",
            start.1 - start.0,
            mouth.1 - mouth.0
        );
        for share in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let (lower, upper) = corridor(share);
            assert!(
                lower >= STREAK_CORRIDOR_MARGIN && upper <= 1.0 - STREAK_CORRIDOR_MARGIN,
                "a corridor never reaches the ground strip or the top edge: {share} -> {lower}, {upper}"
            );
            assert!(
                (lower + upper) / 2.0 - aim < 1e-6,
                "and it is centred on the aim throughout: {share} -> {lower}, {upper}"
            );
        }
        let widths: Vec<f32> = [0.0, 0.25, 0.5, 0.75, 1.0]
            .iter()
            .map(|share| {
                let (lower, upper) = corridor(*share);
                upper - lower
            })
            .collect();
        assert!(
            widths.windows(2).all(|pair| pair[1] < pair[0]),
            "and it only ever narrows on the way to the gate: {widths:?}"
        );

        // Every line is inside its own stretch's corridor — that is what makes following them mean anything.
        for index in 1..=last {
            let (lower, upper) = corridor(lead_share(index));
            let height = streak_height(index);
            assert!(
                (lower..=upper).contains(&height),
                "line {index} runs inside the corridor: {height} not in {lower}..{upper}"
            );
        }

        // Still a band and not one line: the lines differ, and their spread narrows with the corridor.
        let heights: Vec<f32> = (1..=last).map(streak_height).collect();
        let spread = |from: u64, to: u64| {
            let hs: Vec<f32> = (from..=to).map(streak_height).collect();
            hs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                - hs.iter().copied().fold(f32::INFINITY, f32::min)
        };
        assert!(
            spread(1, last) > 0.15,
            "the lines vary in height: {heights:?}"
        );
        assert!(
            spread(1, 3) > spread(last - 2, last),
            "and the closer they stand to the gate the narrower the band: {:.3} against {:.3}",
            spread(1, 3),
            spread(last - 2, last)
        );
    }

    /// The lines are a **hint**, not a gate: paler than anything a rider has to hit, and palest at a crawl.
    #[test]
    fn the_lines_are_softer_than_a_gate() {
        let standing = streak_colour(0.0);
        let fast = streak_colour(STREAK_FULL_KMH);
        assert!(
            standing.a() < fast.a(),
            "a slow ride shows fainter lines: {standing:?} then {fast:?}"
        );
        assert!(
            fast.a() < 200,
            "and even a fast one stays translucent: {fast:?}"
        );
        assert_eq!(
            streak_colour(200.0),
            fast,
            "which is also the strongest they get"
        );
        for colour in [standing, fast] {
            assert!(
                colour.r() > colour.g() && colour.b() > colour.r(),
                "the sky's own shade, and not the gates': {colour:?}"
            );
        }
        assert!(
            fast.a() < GATE_EDGE.a(),
            "softer than the gates they lead to: {fast:?} against {GATE_EDGE:?}"
        );
    }

    /// Every speed line of one frame, as `(from, to, colour)`.
    fn speed_lines(
        travelled_m: f64,
        speed_kmh: f64,
        flight: &Flight,
    ) -> Vec<(egui::Pos2, egui::Pos2, Color32)> {
        let ctx = crate::ui::style::headless_context();
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let glider = Glider {
            travelled_m,
            speed_kmh,
            power_w: Some(180.0),
            cadence_rpm: Some(80.0),
            gradient_pct: 2.0,
            units: Units::Metric,
            paused: false,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| show(ui, &glider, flight),
        );
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                // The streak's own hue: the ground line is the cabinet's cyan and the playhead is white, so a
                // violet-leaning line is a streak and nothing else.
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color.r() > stroke.color.g()
                        && stroke.color.b() > stroke.color.r() =>
                {
                    Some((points[0], points[1], stroke.color))
                }
                _ => None,
            })
            .collect()
    }

    fn longest(lines: &[(egui::Pos2, egui::Pos2, Color32)]) -> f32 {
        lines
            .iter()
            .map(|(from, to, _)| (to.x - from.x).abs())
            .fold(0.0, f32::max)
    }

    /// The words one frame writes, for a ride at `travelled_m` and `speed_kmh`.
    fn drawn_texts(travelled_m: f64, speed_kmh: f64, flight: &Flight) -> Vec<String> {
        let ctx = crate::ui::style::headless_context();
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let glider = Glider {
            travelled_m,
            speed_kmh,
            power_w: Some(180.0),
            cadence_rpm: Some(80.0),
            gradient_pct: 2.0,
            units: Units::Metric,
            paused: false,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| show(ui, &glider, flight),
        );
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }

    /// A ride does not begin in the middle of a game: with the first gate one spacing out, a picture a
    /// kilometre wide used to open with three of them already hanging there. Now the first gate stands out by
    /// the rim, so the picture starts empty and every gate arrives the way the others do.
    #[test]
    fn a_ride_starts_with_an_empty_picture() {
        let flight = new_flight();
        assert!(
            gates(0.0, &flight).is_empty(),
            "nothing is on the picture at the start: {:?}",
            gates(0.0, &flight)
        );
        assert!(
            gates(100.0, &flight).is_empty(),
            "and not a hundred metres in either"
        );
        // The first gate is where the layout says, and it is the *only* one drawn until the next comes in.
        let first = gate_distance(1).expect("gate 1");
        assert_eq!(gate_index(first), 1, "the inverse agrees about where it is");
        assert_eq!(gate_index(first - 1.0), 0, "and just before it");
        assert_eq!(gate_distance(1), Some(GATE_FIRST_M));
        // It comes in from the rim: still nothing twenty metres outside, drawn once its edge is inside.
        let glider_x = PLAY_PAD + (1400.0 - 2.0 * PLAY_PAD) * GLIDER_X;
        let inside = first - (1400.0 - 10.0 - glider_x) as f64;
        assert!(
            gates(inside - 30.0, &flight).is_empty(),
            "wholly outside the picture, it is not drawn"
        );
        assert!(
            !gates(inside, &flight).is_empty(),
            "and drawn from the moment it is in"
        );
    }

    /// The gates a frame draws are the ones **on the picture**, both sides of it — so a gate is drawn from the
    /// moment its leading edge reaches the right rim, where its fade-in begins.
    ///
    /// This used to be a fixed count of gates ("four ahead"), and a count is a distance: on a window wider than
    /// that distance the gate was added to the drawing while it was already standing well inside the picture — with
    /// its fade already over — and so appeared at full strength, half-way up the screen.
    #[test]
    fn the_gates_a_frame_draws_are_the_ones_on_the_picture() {
        let flight = new_flight();
        // A narrow window and a wide one: the count this used to be was enough for the first and too small for the
        // second, which is exactly how the pop came in.
        for area in [1_400.0_f32, 2_560.0] {
            let glider_x = PLAY_PAD + (area - 2.0 * PLAY_PAD) * GLIDER_X;
            let ahead_m = (area - glider_x) as f64;
            let behind_m = (glider_x - 0.0) as f64;

            for travelled in [0.0, 250.0, 1_000.0, 2_500.0, 7_777.0] {
                let drawn = gates_in(travelled, &flight, egui::vec2(area, 900.0));
                // Nothing at all is ever drawn beyond either rim.
                assert!(
                    drawn
                        .iter()
                        .all(|(rect, _, _)| rect.min.x <= area && rect.max.x >= 0.0),
                    "a gate stands on the picture at {travelled} m: {drawn:?}"
                );
                // The last gate the picture covers **is** drawn — the direction that popped: it was missing and then
                // appeared, instead of arriving at the rim.
                let covered = gate_index(travelled + ahead_m);
                if covered == 0 {
                    assert!(
                        drawn.is_empty(),
                        "no gate is on the picture yet at {travelled} m: {drawn:?}"
                    );
                    continue;
                }
                let x = glider_x + (gate_distance(covered).expect("a gate") - travelled) as f32;
                assert!(
                    drawn
                        .iter()
                        .any(|(rect, _, _)| (rect.left() - x).abs() < 1.0),
                    "the last gate the picture covers ({covered}, at {x:.1}) is drawn at {travelled} m: {drawn:?}"
                );
                // And the range has no hole: **every** gate between the oldest and the newest one the picture covers,
                // while any part of it is inside the picture, is drawn.
                let width = ((area - 2.0 * PLAY_PAD) * 0.045).clamp(18.0, 64.0);
                for index in gate_index(travelled - behind_m).max(1)..=covered {
                    let x = glider_x + (gate_distance(index).expect("a gate") - travelled) as f32;
                    if x + width <= 0.0 || x >= area {
                        continue;
                    }
                    assert!(
                        drawn
                            .iter()
                            .any(|(rect, _, _)| (rect.left() - x).abs() < 1.0),
                        "gate {index} stands on the picture and is drawn, at {travelled} m: {drawn:?}"
                    );
                }
            }
        }
    }

    /// A gate coming in from the right **slides in** rather than popping: it is drawn from the moment its
    /// leading edge crosses the rim, and comes up to full strength over a short stretch of road — shorter than
    /// the way out, because arriving is news and leaving is old news.
    #[test]
    fn a_gate_slides_in_from_the_right() {
        let flight = new_flight();
        let glider_x = PLAY_PAD + (1400.0 - 2.0 * PLAY_PAD) * GLIDER_X;
        // Where the rider has to be for gate 5 to stand with its leading edge `inside` pixels within the rim.
        let travelled_for =
            |inside: f32| gate_distance(5).expect("gate 5") - (1400.0 - inside - glider_x) as f64;
        let gate_5 = |travelled_m: f64| {
            let x = glider_x + (gate_distance(5).expect("gate 5") - travelled_m) as f32;
            gates(travelled_m, &flight)
                .into_iter()
                .find(|(rect, _, _)| (rect.left() - x).abs() < 1.0)
        };

        // Ten pixels in: drawn at all — which is the whole fix; it used to be dropped until more than half of
        // it was already inside — and still faint.
        let entering = gate_5(travelled_for(10.0)).expect("a gate that has just come in is drawn");
        assert!(
            entering.2.b() > entering.2.g() && entering.2.g() > entering.2.r(),
            "and it wears the cabinet's own colour: {entering:?}"
        );
        assert!(
            entering.2.b() < GATE_EDGE.b(),
            "faint, because only a sliver of it has arrived: {entering:?}"
        );

        // Forty pixels in it is at full strength — and its trailing edge is still outside the picture, which is
        // the point: a gate must not be half-arrived before it is shown at all.
        let full = gate_5(travelled_for(40.0)).expect("still drawn");
        assert_eq!(full.2, GATE_EDGE, "at full strength: {full:?}");
        assert!(
            full.0.max.x > 1400.0,
            "and its trailing edge is still outside the picture: {full:?}"
        );

        // And while it is wholly outside, it is not drawn at all.
        assert!(
            gate_5(travelled_for(-20.0)).is_none(),
            "a gate wholly outside the picture is not drawn"
        );
    }

    /// The fade is the picture's own left rim: full at the glider's column, nothing at the edge, and never
    /// negative in between — one rule for the whole row of gates.
    #[test]
    fn the_fade_runs_from_the_glider_to_the_rim() {
        let (left, glider_x) = (0.0, 400.0);
        assert_eq!(gate_fade(glider_x, left, glider_x), 1.0, "at the glider");
        assert_eq!(
            gate_fade(glider_x + 200.0, left, glider_x),
            1.0,
            "and ahead of it"
        );
        assert_eq!(gate_fade(left, left, glider_x), 0.0, "nothing at the rim");
        assert_eq!(
            gate_fade(left - 90.0, left, glider_x),
            0.0,
            "and nothing past it"
        );
        assert!(
            (gate_fade(200.0, left, glider_x) - 0.5).abs() < 1e-6,
            "halfway is half"
        );
        let ramp: Vec<f32> = (0..=10)
            .map(|step| gate_fade(left + 40.0 * step as f32, left, glider_x))
            .collect();
        assert!(
            ramp.windows(2).all(|pair| pair[0] <= pair[1]),
            "and it only ever gets fainter: {ramp:?}"
        );
    }

    /// Green when the gate was met, red when it was missed, cyan while it is still to come — the verdict is in
    /// the colour, so a rider reads the last gate without reading a number.
    #[test]
    fn a_gate_says_whether_it_was_met() {
        let mut flight = new_flight();
        let target = Flight::target_w(0.0);
        // Gate 1 through the opening, gate 2 nowhere near it.
        flight.altitude = gate_centre(1);
        flight.advance(
            0.02,
            Some(target),
            None,
            0.0,
            gate_distance(1).expect("gate 1") + 1.0,
        );
        flight.altitude = (gate_centre(2) + 0.5).clamp(0.0, 1.0);
        flight.notice_s = 0.0;
        flight.advance(
            0.02,
            Some(target),
            None,
            0.0,
            gate_distance(2).expect("gate 2") + 1.0,
        );

        assert_eq!(flight.verdict(1), Some(true), "gate 1 was met");
        assert_eq!(flight.verdict(2), Some(false), "gate 2 was missed");
        assert_eq!(flight.verdict(3), None, "gate 3 has not been reached");

        // Gate 2 stands exactly at the glider's column here, so its fade is full and its colour is exact.
        let painted = gates(gate_distance(2).expect("gate 2"), &flight);
        assert!(
            painted.iter().any(|(_, _, edge)| *edge == FAULT),
            "the gate just missed is red: {painted:?}"
        );
        // Gate 1 is 250 m back, i.e. part-way through its fade — the hue survives it.
        let green = painted
            .iter()
            .filter(|(_, _, edge)| edge.g() > edge.r() && edge.g() > edge.b())
            .count();
        let red = painted
            .iter()
            .filter(|(_, _, edge)| edge.r() > edge.g() && edge.r() > edge.b())
            .count();
        assert_eq!(red, 2, "both halves of the missed gate: {painted:?}");
        assert_eq!(green, 2, "and both halves of the met one: {painted:?}");
        assert!(
            painted.iter().any(|(_, _, edge)| *edge == GATE_EDGE),
            "while a gate still to come wears the cabinet's own colour: {painted:?}"
        );

        // A gate that was only passed *by* the glider's column keeps nothing: there is no verdict yet.
        assert!(flight.verdict(3).is_none());
    }

    /// Every gate the frame paints, left to right: the block's rectangle, its fill and its edge.
    ///
    /// Found by the corner radius — the gates are the only rounded blocks in the cabinet (sky, ground and hills
    /// are square, the glider is a path) — so a test can look at the colours without knowing the palette.
    fn gates(travelled_m: f64, flight: &Flight) -> Vec<(egui::Rect, Color32, Color32)> {
        gates_in(travelled_m, flight, egui::vec2(1400.0, 900.0))
    }

    fn gates_in(
        travelled_m: f64,
        flight: &Flight,
        size: egui::Vec2,
    ) -> Vec<(egui::Rect, Color32, Color32)> {
        let ctx = crate::ui::style::headless_context();
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), size);
        let glider = Glider {
            travelled_m,
            speed_kmh: 28.0,
            power_w: Some(180.0),
            cadence_rpm: Some(80.0),
            gradient_pct: 2.0,
            units: Units::Metric,
            paused: false,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| show(ui, &glider, flight),
        );
        output.textures_delta.clear();
        // A block is drawn as two shapes — the body filled, then its edge stroked — so they are gathered into
        // one row per block, keyed by where it stands.
        let mut blocks: Vec<(egui::Rect, Color32, Color32)> = Vec::new();
        for clipped in &output.shapes {
            let egui::Shape::Rect(rect) = &clipped.shape else {
                continue;
            };
            if rect.corner_radius != egui::CornerRadius::same(4) {
                continue;
            }
            let row = match blocks
                .iter_mut()
                .find(|(known, _, _)| known.min == rect.rect.min && known.max == rect.rect.max)
            {
                Some(row) => row,
                None => {
                    blocks.push((rect.rect, Color32::TRANSPARENT, Color32::TRANSPARENT));
                    blocks.last_mut().expect("just pushed")
                }
            };
            if rect.fill != Color32::TRANSPARENT {
                row.1 = rect.fill;
            }
            if rect.stroke.width > 0.0 {
                row.2 = rect.stroke.color;
            }
        }
        blocks
    }

    /// One frame paints the gates, the glider and the numbers — and the glider sits where the flight says.
    #[test]
    fn one_frame_paints_the_gates_and_the_glider() {
        let ctx = crate::ui::style::headless_context();
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let glider = Glider {
            // A kilometre in: the first gate stands at GATE_FIRST_M, so this is where the picture is a picture
            // of gates rather than of the road before the first one.
            travelled_m: 1_000.0,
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
