//! The eframe application: map, elevation profile and telemetry, driven by the
//! ride engine and fed live from the trainer.
//!
//! The BLE side lives in [`crate::ble::session`]; the app only drains it once per
//! frame and hands the telemetry to the engine, whose slope goes back to the
//! trainer. If no trainer can be reached the ride falls back to a synthetic
//! constant speed, so the view is still usable — the status line says which.
//!
//! egui 0.36 hands the app a root `Ui` (its entry point is `App::ui`, not the
//! older `update(ctx, frame)`) and panels are `egui::Panel::top/bottom(..)`.

use std::path::PathBuf;
use std::time::Instant;

use crate::ble::Role;
use crate::ble::session::{Session, SessionEvent};
use crate::compare::RouteReference;
use crate::config::{Config, Setting, View};
use crate::record::{Recorder, RideMeta, RideSummary};
use crate::ride::{Inputs, Physics, Resistance, RideEngine, RideState};
use crate::route::Route;
use crate::route::climb::ClimbList;
use crate::route::profile::{ElevationProfile, ProfileReading, ProfileSample};
use crate::ui::dialog::{Dialog, DialogAction};
use crate::ui::map::{self, MapState, PositionMarker};
use crate::ui::profile as profile_view;
use crate::ui::tiles::TileStore;
use crate::units::Units;

/// Where the map sits before a route is loaded.
const FALLBACK_CENTER: crate::geo::LatLon = crate::geo::LatLon::new(48.1374, 11.5755);
const FALLBACK_ZOOM: u8 = 12;

/// Speed of the fallback drive when no trainer is connected — the figure the *power-driven* demo runs at,
/// i.e. `--no-ble` **without** `--speed`. With `--speed` that flag is the speed (see
/// [`RustbikeApp::synthetic_inputs`]).
const SYNTHETIC_SPEED_KMH: f64 = 25.0;

/// What the power-driven demo reports, and the only reason a synthetic ride has a wattage at all: the
/// numbers, the fan's curve and the glider's wing all live on watts. Not used with `--speed`, where the
/// ride is a speed and no power is invented for it.
const SYNTHETIC_POWER_W: i16 = 180;
/// The demo's cadence — representative, like the power beside it.
const SYNTHETIC_CADENCE_RPM: f64 = 85.0;

/// How much one keypress changes the map magnification.
const MAP_SCALE_STEP: f32 = 1.15;

/// The highest constant resistance the rider can dial in with `d`/`D`, in percent. Above
/// this the ride is not harder, it is broken: 8 % is a wall no gear helps with.
const TUNE_MAX_PCT: f64 = 8.0;

/// How far ahead the shifting hint reads the route, and how far back "now" is
/// averaged.
///
/// A rider sees a *stretch*, not a point, and rides over a wave instead of
/// shifting for it. Reading the road as the average over these spans is what
/// makes the hint say "this is a climb" rather than "this metre is 3 % steeper
/// than the last one".
const SHIFT_LOOKAHEAD_NEAR_M: f64 = 100.0;
const SHIFT_LOOKAHEAD_FAR_M: f64 = 300.0;
const SHIFT_LOOKBACK_M: f64 = 75.0;

/// Gradient change worth reacting to; below this the road counts as steady and
/// the rider just rides over it.
const SHIFT_DEADBAND_PCT: f64 = 1.0;

/// How long a verdict holds before the hint may change its mind, and the change
/// that overrides the hold.
///
/// This is the difference between a display that is useful and one that is not:
/// three verdicts in three seconds is not information, it is noise. A cyclist
/// commits to a gear and rides through the small stuff — so the hint does too,
/// unless the road changes enough to be worth interrupting for.
const SHIFT_HOLD_S: f64 = 8.0;
const SHIFT_ESCAPE_PCT: f64 = 2.5;

/// Time constant of the running average over the measured change, in seconds.
/// The spatial averaging above does most of the work; this keeps a single odd
/// frame from moving the verdict.
const SHIFT_DELTA_TAU_S: f64 = 4.0;

/// The hint bar's scale: from a fast descent to a wall.
const SHIFT_BAR_MIN_PCT: f64 = -8.0;
const SHIFT_BAR_MAX_PCT: f64 = 16.0;

/// How much route the shifting hint's excerpt of the profile shows: a little
/// behind the wheels for context, a good stretch ahead.
const SHIFT_WINDOW_BEHIND_M: f64 = 150.0;
const SHIFT_WINDOW_AHEAD_M: f64 = 850.0;

/// The smallest elevation span the excerpt draws. Without it the auto-fit would
/// blow a nearly flat stretch up into a mountain range.
const SHIFT_EXCERPT_MIN_SPAN_M: f64 = 10.0;

/// The excerpt resamples its window to this spacing, averaging height and
/// gradient over ±[`SHIFT_EXCERPT_SMOOTH_M`] of samples.
///
/// The panel fits a few dozen metres of height into a couple of hundred pixels,
/// so the vertical gain is enormous: without this the curve is mostly GPS noise,
/// read as a mountain range. The big profile panel can afford the raw samples;
/// here the shape is what has to read.
const SHIFT_EXCERPT_STEP_M: f64 = 10.0;
const SHIFT_EXCERPT_SMOOTH_M: f64 = 50.0;

/// One vertex of the shifting hint's profile excerpt.
#[derive(Clone, Copy, Debug)]
struct ExcerptPoint {
    distance_m: f64,
    elevation_m: f64,
    gradient_pct: f64,
    segment: usize,
}

/// The hint's colour scale.
const HINT_GOOD: egui::Color32 = egui::Color32::from_rgb(80, 205, 100);
const HINT_AMBER: egui::Color32 = crate::ui::style::AMBER;
const HINT_BAD: egui::Color32 = egui::Color32::from_rgb(235, 80, 70);

/// Which way the road ahead differs from the road under the wheels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShiftTrend {
    Steepens,
    Eases,
    Steady,
}

/// What the route does over the next [`SHIFT_LOOKAHEAD_M`].
///
/// Outdoors the rider simply sees this; the hint is what puts it back on the
/// screen, so the small waves are shifted for *before* they arrive instead of
/// being ground out a gear too hard.
#[derive(Clone, Copy, Debug)]
struct ShiftHint {
    now_pct: f64,
    ahead_pct: f64,
}

impl ShiftHint {
    fn delta_pct(&self) -> f64 {
        self.ahead_pct - self.now_pct
    }
}

/// The verdict a measured change asks for.
fn trend_of(delta_pct: f64) -> ShiftTrend {
    if delta_pct >= SHIFT_DEADBAND_PCT {
        ShiftTrend::Steepens
    } else if delta_pct <= -SHIFT_DEADBAND_PCT {
        ShiftTrend::Eases
    } else {
        ShiftTrend::Steady
    }
}

/// How many gear steps a change is worth — in the gears **this ride actually sends**.
///
/// `pct_per_gear` is `[shifting] gear_resistance_pct`, the number the trainer feels. The hint used to
/// count with a constant of its own (1.5 % of gradient per gear), which is nearly four times what a gear
/// is on this trainer (0.4 %): it told a rider "about 2 gears" where the road asked for eight, so he
/// turned two taps and could not tell that anything had happened. A count that disagrees with the trainer
/// is worse than none.
///
/// A ride whose gears are switched off (`0`) has nothing to count: the answer is none, and the hint says
/// what the road does instead.
fn gears_of(delta_pct: f64, pct_per_gear: f64) -> i32 {
    if pct_per_gear <= 0.0 {
        return 0;
    }
    (delta_pct.abs() / pct_per_gear).round() as i32
}

/// The line under the arrow: how far to move the gear, or — with the gears switched off — what the road
/// itself does. Beside [`gears_of`] so that both are read together, and testable without a frame.
fn shift_advice(trend: ShiftTrend, delta_pct: f64, pct_per_gear: f64) -> String {
    if trend == ShiftTrend::Steady {
        return "no change needed".to_string();
    }
    let direction = if trend == ShiftTrend::Steepens {
        "easier"
    } else {
        "harder"
    };
    let gears = gears_of(delta_pct, pct_per_gear);
    if gears == 0 {
        // The gears change nothing on this ride; the size of the change is what is left to say.
        let way = if trend == ShiftTrend::Steepens {
            "steeper"
        } else {
            "flatter"
        };
        return format!("about {:.1} % {way}", delta_pct.abs());
    }
    format!(
        "about {gears} {} {direction}",
        if gears == 1 { "gear" } else { "gears" }
    )
}

/// The verdict to show: what the road asks for, unless the one already up is
/// still holding and the change is not urgent enough to cut that short.
///
/// A cyclist commits to a gear and rides *over* a small wave instead of shifting
/// for each one, so the display has to be at least as calm as the rider.
/// `since_s` is how long the current verdict has been standing.
fn held_trend(current: ShiftTrend, wanted: ShiftTrend, delta_pct: f64, since_s: f64) -> ShiftTrend {
    if wanted == current {
        return current;
    }
    let holding = since_s < SHIFT_HOLD_S;
    let urgent = delta_pct.abs() >= SHIFT_ESCAPE_PCT;
    if holding && !urgent { current } else { wanted }
}

/// The hint's memory: the running average of the measured change, and the verdict
/// currently standing.
///
/// Kept out of the window so the calm it promises can be measured against a real
/// route in a test, instead of only asserted in prose. The clock is the ride's own
/// elapsed seconds, so a hold is measured in riding time.
#[derive(Clone, Copy, Debug)]
struct ShiftMemory {
    delta_ema: f64,
    trend: ShiftTrend,
    since_s: f64,
}

impl ShiftMemory {
    /// Start from a reading already taken, so the first verdict is immediate
    /// rather than creeping in over the time constant.
    fn new(delta_pct: f64) -> Self {
        Self {
            delta_ema: delta_pct,
            trend: ShiftTrend::Steady,
            // Settled: the opening verdict does not have to serve a hold.
            since_s: -SHIFT_HOLD_S,
        }
    }

    /// Fold one reading in. `dt` is the step, `now_s` the ride's elapsed seconds.
    fn update(&mut self, delta_pct: f64, dt: f64, now_s: f64) {
        let alpha = 1.0 - (-dt / SHIFT_DELTA_TAU_S).exp();
        self.delta_ema += alpha * (delta_pct - self.delta_ema);

        let wanted = trend_of(self.delta_ema);
        let verdict = held_trend(self.trend, wanted, self.delta_ema, now_s - self.since_s);
        if verdict != self.trend {
            self.trend = verdict;
            self.since_s = now_s;
        }
    }
}

/// Mean gradient of the profile between two travelled distances.
///
/// Never averages across a track break: the two sides are different rides, and
/// joining them would invent a gradient that is not on the road.
fn mean_gradient_between(profile: &ElevationProfile, from_m: f64, to_m: f64) -> Option<f64> {
    let samples = &profile.samples;
    let low = samples.partition_point(|sample| sample.distance_m < from_m);
    let high = samples.partition_point(|sample| sample.distance_m <= to_m);
    let segment = samples.get(low)?.segment;
    let mut sum = 0.0;
    let mut counted = 0.0;
    for sample in &samples[low..high] {
        if sample.segment != segment {
            continue;
        }
        sum += sample.gradient_pct;
        counted += 1.0;
    }
    (counted > 0.0).then(|| sum / counted)
}

/// Average height and gradient of `samples` within ±`half_window_m` of
/// `distance_m`, together with the segment that was averaged.
///
/// Never averages across a track break: the two sides are different rides, and
/// joining them would invent a wall that is not there. The segment of the first
/// sample in the window decides which side of a break wins.
fn average_around(
    samples: &[ProfileSample],
    distance_m: f64,
    half_window_m: f64,
) -> Option<(f64, f64, usize)> {
    let low = samples.partition_point(|sample| sample.distance_m < distance_m - half_window_m);
    let high = samples.partition_point(|sample| sample.distance_m <= distance_m + half_window_m);
    let segment = samples.get(low)?.segment;
    let mut elevation = 0.0;
    let mut gradient = 0.0;
    let mut counted = 0.0;
    for sample in &samples[low..high] {
        if sample.segment != segment {
            continue;
        }
        elevation += sample.elevation_m;
        gradient += sample.gradient_pct;
        counted += 1.0;
    }
    if counted == 0.0 {
        return None;
    }
    Some((elevation / counted, gradient / counted, segment))
}

/// Speed of the fallback drive: whatever `--speed` asked for, else the default.
///
/// Only the *power-driven* demo reads this one: with `--speed` the ride runs at that figure because the flag
/// is the speed, and without it the speed is what the power buys.
fn fallback_speed(sim_speed_kmh: Option<f64>) -> f64 {
    sim_speed_kmh.unwrap_or(SYNTHETIC_SPEED_KMH)
}

/// Wall-clock seconds since the epoch — the ride file's name and the timestamp
/// in its metadata. Written once per ride, at the moment the ride starts.
fn now_unix() -> f64 {
    time::OffsetDateTime::now_utc().unix_timestamp() as f64
}

/// One line for the finish banner: what the ride came to.
///
/// A piece a ride cannot know is **left out** rather than shown as zero: without
/// a chest strap "avg 0 bpm · max 0 bpm" would read as a measurement, and the
/// rider would believe his heart had stopped. Empty when there is nothing to
/// say (a ride that ended before the first sample).
fn summary_line(units: Units, summary: &RideSummary) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(avg) = summary.avg_power_w {
        let max = summary
            .max_power_w
            .map(|max| format!(" · max {max} W"))
            .unwrap_or_default();
        parts.push(format!("avg {avg:.0} W{max}"));
    }
    if let Some(avg) = summary.avg_heart_rate_bpm {
        let max = summary
            .max_heart_rate_bpm
            .map(|max| format!(" · max {max} bpm"))
            .unwrap_or_default();
        parts.push(format!("avg {avg:.0} bpm{max}"));
    }
    if summary.ascent_m > 0.5 {
        parts.push(format!("{} up", units.format_elevation(summary.ascent_m)));
    }
    parts.join(" · ")
}

/// What the three BLE roles are talking to right now — the status line's answer
/// to "is everything connected?".
///
/// Only the device names live here. The detail a dropped link is diagnosed with
/// (firmware, battery, packet counts, rescan counters) is in the terminal log,
/// where it can be piped and searched; the line in the window is read at a glance
/// from the saddle.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Devices {
    trainer: Option<String>,
    strap: Option<String>,
    shifter: Option<String>,
    /// What the device reported about its own battery when it connected. Only the peer
    /// roles carry one — FTMS says nothing about it, so the trainer's stays `None`.
    trainer_battery: Option<u8>,
    strap_battery: Option<u8>,
    shifter_battery: Option<u8>,
    /// Whether a role was ever connected **in this ride**, in [`Role`] order.
    ///
    /// It is what separates "not missing, simply not used" (a rider with no strap) from "was there and
    /// went away" — the second is a fault, and the ride's status line shows it.
    expected: [bool; 3],
}

impl Devices {
    /// The roles the connection on the start screen already reported, so a ride starts knowing what it
    /// is connected to instead of waiting for events that were drained before it existed.
    pub(crate) fn from_names(
        trainer: Option<String>,
        strap: Option<String>,
        shifter: Option<String>,
    ) -> Self {
        let expected = [trainer.is_some(), strap.is_some(), shifter.is_some()];
        Self {
            trainer,
            strap,
            shifter,
            expected,
            ..Self::default()
        }
    }

    /// Where a role sits in the arrays this struct keeps.
    fn index(role: Role) -> usize {
        match role {
            Role::Trainer => 0,
            Role::Strap => 1,
            Role::Controller => 2,
        }
    }

    /// Whether the ride ever saw this role, so its absence means something.
    fn expected(&self, role: Role) -> bool {
        self.expected[Self::index(role)]
    }

    /// Which device role is at which name — `None` while it is missing.
    fn slot(&mut self, role: Role) -> &mut Option<String> {
        match role {
            Role::Trainer => &mut self.trainer,
            Role::Strap => &mut self.strap,
            Role::Controller => &mut self.shifter,
        }
    }

    /// A role reported in.
    fn joined(&mut self, role: Role, name: &str) {
        *self.slot(role) = Some(name.to_string());
        self.expected[Self::index(role)] = true;
    }

    /// A role dropped (or never arrived). Its battery goes with it: a reading from a device
    /// that is not connected is not a reading.
    fn lost(&mut self, role: Role) {
        *self.slot(role) = None;
        *self.battery_slot(role) = None;
    }

    /// The battery the device reported at connect, if it reports one at all.
    fn set_battery(&mut self, role: Role, percent: Option<u8>) {
        *self.battery_slot(role) = percent;
    }

    /// The battery of a role, for the status and the broker.
    fn battery(&self, role: Role) -> Option<u8> {
        match role {
            Role::Trainer => self.trainer_battery,
            Role::Strap => self.strap_battery,
            Role::Controller => self.shifter_battery,
        }
    }

    fn battery_slot(&mut self, role: Role) -> &mut Option<u8> {
        match role {
            Role::Trainer => &mut self.trainer_battery,
            Role::Strap => &mut self.strap_battery,
            Role::Controller => &mut self.shifter_battery,
        }
    }

    /// The name a role is connected to, if any.
    fn name(&self, role: Role) -> Option<&str> {
        match role {
            Role::Trainer => self.trainer.as_deref(),
            Role::Strap => self.strap.as_deref(),
            Role::Controller => self.shifter.as_deref(),
        }
    }

    /// The whole session is down, so all three devices go.
    ///
    /// The *expectation* stays, though: they were connected a moment ago, so the ride's status line shows
    /// three roles gone red rather than going quiet — a session that died must not look like a ride that
    /// never needed one.
    fn clear(&mut self) {
        let expected = self.expected;
        *self = Self::default();
        self.expected = expected;
    }

    /// The three roles in the order the status line shows them: the role, its word, and what it talks to.
    fn roles(&self) -> [(Role, &'static str, &Option<String>); 3] {
        [
            (Role::Trainer, "trainer", &self.trainer),
            (Role::Strap, "strap", &self.strap),
            (Role::Controller, "shifter", &self.shifter),
        ]
    }

    /// The three names in the order [`crate::ui::start::HardwareNames`] uses.
    ///
    /// Read when a ride hands its hardware back to the home screen: the column there says which devices the
    /// standing connection is talking to.
    pub(crate) fn names(&self) -> (Option<String>, Option<String>, Option<String>) {
        (
            self.trainer.clone(),
            self.strap.clone(),
            self.shifter.clone(),
        )
    }
}

/// One piece of the status line.
#[derive(Debug, PartialEq)]
enum StatusPart {
    /// Text as it stands, separators included.
    Text(String),
    /// One BLE role with the device it is talking to — `None` while it is missing.
    ///
    /// The window paints a **green tick** or a **red cross** after it. Painted, not
    /// typed: egui's default font set has neither a check mark nor a cross (pitfall
    /// no. 1 in the notes), and a status line arriving as boxes would be worse than
    /// no status line.
    Role {
        role: &'static str,
        device: Option<String>,
    },
}

/// The word the status line uses for a ride state.
/// The window's title in the full view.
const WINDOW_TITLE: &str = "rustbike";
/// Its title while the compact HUD is up. Its own title on purpose: keeping the HUD above
/// other windows is a **window rule of the desktop** under Wayland (`winit`'s
/// `set_window_level` is an empty body there), and a rule is matched by the title — so the
/// HUD has to be recognisable to the compositor. See [`crate::ui::overlay`].
const WINDOW_TITLE_OVERLAY: &str = "rustbike overlay";

/// How many frames after a mode change the window's size is ignored: the compositor's answer to
/// our request arrives a frame or two later (thirty is generous, and it costs nothing).
const SETTLE_FRAMES: u8 = 30;

/// Where the full view asks to be put when the HUD gives the window back: the rider asked for a fixed corner
/// ("bitte beim Zurückstellen immer eine feste Position am Monitor einnehmen (z.B. 50,50)"), because a window
/// manager can let the window drift a little with every mode switch.
///
/// Honest about the backend: on **Wayland this request is a no-op** — `winit`'s Wayland window leaves
/// `set_outer_position` an empty function body ("Not possible on Wayland"), because a client cannot place its
/// own window there; only a window rule can (the README says how). On X11 it does what it says. The request
/// stands either way: it is what the app wants, and the one backend that can honour it does.
const FULL_VIEW_CORNER: egui::Pos2 = egui::pos2(50.0, 50.0);

/// What a window has to leave of the screen it opens on: the title bar, the menu bar, and the room a panel or
/// a dock takes.
///
/// eframe clamps the **initial** size to the monitor's own size, which is not enough: a window as tall as the
/// screen has its bottom edge — and with it the foot of every page — under the title bar and the dock. His
/// finding on a Mac with a small monitor was exactly that ("die Bedienelemente im Footer nicht mehr
/// sichtbar"). Points, not pixels: the window's size is in points.
const WINDOW_MARGIN: egui::Vec2 = egui::vec2(48.0, 96.0);

/// The smallest the full view is allowed to be, in points: what `main` hands the window manager at creation,
/// what a mode switch re-asserts, and the floor a window that is made to fit a small screen cannot go below.
pub const MIN_WINDOW: egui::Vec2 = egui::vec2(1280.0, 720.0);

/// The size a window of `current` should have on a screen of `monitor` — or `None` when it fits as it is.
///
/// The desktop takes [`WINDOW_MARGIN`] off the screen (title bar, menu bar, a panel or a dock), and the app's
/// own [`MIN_WINDOW`] is the floor: a screen smaller than that cannot be served by a smaller window, only by a
/// compositor that clamps what it was asked for.
fn window_that_fits(monitor: egui::Vec2, current: egui::Vec2) -> Option<egui::Vec2> {
    let room = (monitor - WINDOW_MARGIN).max(MIN_WINDOW);
    if current.x <= room.x + 1.0 && current.y <= room.y + 1.0 {
        return None;
    }
    Some(egui::vec2(current.x.min(room.x), current.y.min(room.y)))
}

pub(crate) fn state_word(state: RideState) -> &'static str {
    match state {
        RideState::Idle => "idle",
        RideState::Running => "riding",
        RideState::Paused => "paused",
        RideState::Finished => "finished",
    }
}

/// The colour the status line paints each state in, so the state is readable
/// without reading: `idle` gray (nothing is running), `riding` the app's green,
/// `paused` its amber (a stopped ride wants a glance), and `finished` a calm cyan
/// of its own — the palette's blue belongs to the map's position marker, and a state
/// wearing it would say "here I am" instead of "done".
pub(crate) fn state_color(state: RideState) -> egui::Color32 {
    match state {
        RideState::Idle => egui::Color32::from_gray(150),
        RideState::Running => STATUS_ONLINE,
        RideState::Paused => HINT_AMBER,
        RideState::Finished => egui::Color32::from_rgb(120, 200, 225),
    }
}

/// The status line in parts: what went wrong with the ride's hardware, and `scanning` while the app is
/// looking for a shifter again.
///
/// The ride's **state** is not here any more: it is the side column's own headline now
/// ([`RustbikeApp::side_panel`]), where a rider looks for the ride's numbers — one word in a line that is
/// otherwise the log's line was the wrong place for the one word he glances at.
///
/// Built here rather than in the draw code because it is a line with a shape worth
/// pinning in a test — a status line that quietly loses a role is worse than none.
///
/// Nothing else belongs here. The gear is in the telemetry tiles, the tile count is
/// the map's own business (it changes with every pan, and a tile that fails to load
/// shows on the map — `r` retries it), and the climbs are what the AHEAD column is
/// for; the terminal log has the detail (firmware, battery, rescan counters).
fn status_parts(devices: &Devices, scanning: bool) -> Vec<StatusPart> {
    let mut parts = Vec::new();
    // Only a **fault** is left of the connection here. *Which* device the ride is talking to is the start
    // screen's column now ("im Ride-View sind noch die Verbindungsinfos zu sehen => raus"); repeating the
    // names costs the ride view exactly the space that moving the block up gave back. A role that was in
    // and is gone is not information though — it is why the ride has no resistance or no heart rate — so
    // that one stays: a ride losing its trainer must not look like a ride that never had one.
    for (role, label, device) in devices.roles() {
        if device.is_none() && devices.expected(role) {
            // The separator only **between** two parts: the line starts with the first thing that is wrong.
            if !parts.is_empty() {
                parts.push(StatusPart::Text(" · ".to_string()));
            }
            parts.push(StatusPart::Role {
                role: label,
                device: None,
            });
        }
    }
    if scanning {
        if !parts.is_empty() {
            parts.push(StatusPart::Text(" · ".to_string()));
        }
        parts.push(StatusPart::Text("scanning".to_string()));
    }
    parts
}

/// The whole line as text — the tests' view of it, where the painted marks stand
/// for `x` (red cross) and `OK` (green tick). Test-only: the window paints them.
#[cfg(test)]
fn status_line_text(parts: &[StatusPart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            StatusPart::Text(text) => text.clone(),
            StatusPart::Role { role, device } => match device {
                Some(name) => format!("{role} {name} OK"),
                None => format!("{role} x"),
            },
        })
        .collect()
}

/// Where the best ride on the route was after `elapsed_s` of **its own moving
/// time** — the position the map draws as a ring under the rider's own arrow.
///
/// Free rather than a method so the wiring can be pinned in a test without a window.
/// The reference's moving time is the one number the two rides share: a pause on
/// either side must not shift the comparison, which is also why the rider's side of
/// it is `RideEngine::elapsed_s` (it only advances while moving).
///
/// `None` while there is no reference for this route, while the ride is still idle
/// (at 0 s the best ride sits on the start dot, where a ring is noise rather than
/// information), and when the reference's splits or the profile cannot answer.
fn ghost_position(
    reference: Option<&RouteReference>,
    profile: &ElevationProfile,
    state: RideState,
    elapsed_s: f64,
) -> Option<crate::geo::LatLon> {
    let distance_m = ghost_distance(reference, state, elapsed_s)?;
    Some(profile.at_distance(distance_m)?.latlon)
}

/// Where the reference ride was at this moment, **in metres along the route** — the figure both the
/// map's ring and the distance bar's marker are drawn from, so the two can never disagree.
fn ghost_distance(
    reference: Option<&RouteReference>,
    state: RideState,
    elapsed_s: f64,
) -> Option<f64> {
    if state == RideState::Idle {
        return None;
    }
    reference?.distance_at(elapsed_s)
}

/// Ground per pedal stroke in a gear: the ratio times the trainer's implied wheel.
///
/// `None` when the rider has switched the constant off (`wheel_m = 0`), because a made-up
/// number is worse than none in a line meant to be compared with a real bike.
fn metres_per_turn(ratio: f64, wheel_m: f64) -> Option<f64> {
    (wheel_m > 0.0 && ratio > 0.0).then_some(ratio * wheel_m)
}

/// A gear in the units a rider can hold against his own bike: `"7.1 m per crank turn (your
/// bike: 5.5)"`. The comparison is the point — the bare number says nothing, and "4 km/h too
/// fast" is not something anyone can shift to.
fn crank_turn_note(per_turn: f64, bike_m: f64) -> String {
    if bike_m > 0.0 {
        format!("{per_turn:.1} m per crank turn (your bike: {bike_m:.1})")
    } else {
        format!("{per_turn:.1} m per crank turn")
    }
}

/// What the ride's resistance becomes after one `d`/`D` step: the constant term moves,
/// the difficulty does not.
///
/// `None` when nothing would change (already at the floor or the ceiling), so the app does
/// not log a "tuned" line and does not write the config for a keypress that did nothing.
/// The floor is zero rather than a negative number: a ride can always be *less* hard than
/// the route itself, but not easier than the road.
/// The same resistance with the **gear's** term set — `None` when it already is.
///
/// Its own function, beside [`tuned_resistance`] and for the same reason: the rule a rider's shifted
/// gear turns into a number is worth a test that needs no trainer and no session.
fn with_gear(
    current: Resistance,
    gear: usize,
    neutral: usize,
    per_step: f64,
) -> Option<Resistance> {
    let pct = crate::ride::gear_offset_pct(gear, neutral, per_step);
    if (pct - current.gear_pct).abs() < 1e-9 {
        return None;
    }
    Some(Resistance {
        gear_pct: pct,
        ..current
    })
}

fn tuned_resistance(current: Resistance, step: f64) -> Option<Resistance> {
    let pct = (current.surface_pct + step).clamp(0.0, TUNE_MAX_PCT);
    if (pct - current.surface_pct).abs() < 1e-9 {
        return None;
    }
    Some(Resistance {
        difficulty: current.difficulty,
        surface_pct: pct,
        // The tuned resistance is the *surface* one; the gear's term rides along untouched, or
        // tuning with `d`/`D` would silently undo the gears.
        gear_pct: current.gear_pct,
    })
}

/// What a box over a ride is asking for: what its affirmative answer means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// Keep the ride that just ended: write it out.
    Save,
    /// Nothing: a box that only has to be read.
    Nothing,
}

pub struct RustbikeApp {
    config: Config,
    /// The training sessions, for the ride view's own list of the archive: a ride on one of them is drawn
    /// from the session's definition, and a session the rider designed lives in a file rather than in the
    /// code. Read once, when a ride begins — which is after any edit to that file.
    profiles: crate::profiles::Profiles,
    route: Route,
    profile: ElevationProfile,
    climbs: ClimbList,
    map: MapState,
    tiles: TileStore,
    engine: RideEngine,

    /// The live trainer session; `None` when BLE could not be started at all.
    session: Option<Session>,
    /// What the session's three roles are connected to, for the status line.
    devices: Devices,
    /// The handlebar remote the config names, if it is here: a key press beside the pucks and
    /// the keyboard (`Remote`). `None` is the normal case.
    remote: Option<crate::input::Remote>,
    /// can be tested without hardware.
    sim_speed_kmh: Option<f64>,
    /// `--speed`: the rider named the speed, so the ride is driven at it and no power is invented for it
    /// ([`Options::pinned_speed`] — the one flag `sim_speed_kmh` cannot carry).
    pinned_speed: bool,
    /// The shifting hint's committed verdict and the running average behind it.
    shift: ShiftMemory,
    /// The gear the ride started in — the **neutral** point of the gear's resistance.
    ///
    /// The gear is sent as an extra gradient ([`RustbikeApp::apply_gear_resistance`]), and this is
    /// the gear at which that gradient is zero: a ride feels exactly as calibrated until the rider
    /// shifts, and a rider who never touches the gears gets the ride they configured.
    gear_neutral: usize,
    /// The last failure, kept visible in red — the informational log is hidden
    /// once the ride is running, but a fault must never be.
    last_error: Option<String>,
    /// Whether the "slope is being held back" line has been said for the current
    /// session. The FTMS handshake takes a few seconds and the slope is withheld
    /// until it is done — a state the log used to be silent about, which is what
    /// makes "the slope never arrived" undiagnosable after the fact.
    slope_held_noted: bool,
    /// Whether the end of the route has been announced (once, in the log; the
    /// banner itself follows the engine's state).
    finish_noted: bool,
    /// The rider pressed `b` on the end screen: this ride is over and the next route
    /// is to be chosen. The window ([`Root`]) reads it and swaps the screens — a ride
    /// cannot unload itself, and the route it ran on belongs to it until it is gone.
    leave_to_routes: bool,
    /// What this ride is scaled with (difficulty and the surface's rolling
    /// resistance) — the ride's metadata records the difficulty.
    resistance: Resistance,
    /// The surface this ride is on, and the config file to write a tuned resistance back
    /// to.
    surface_kind: crate::config::SurfaceKind,
    config_path: PathBuf,
    /// The constant resistance the rider tuned **during** this ride, in percent, when they
    /// did: `Some` means "this felt right", and it is what goes back into the config when
    /// the ride ends. `None` means the ride felt right as it was configured, and then the
    /// app has no business rewriting a file it did not change.
    tuned_surface_pct: Option<f64>,
    /// This ride's route is a built-in training profile — a generated line with no place behind it.
    /// The ride view draws the distance bar instead of the map ([`crate::ui::distance`]).
    profile_ride: bool,
    /// The compact HUD is up: a small, borderless, transparent window that shows only the
    /// few numbers ([`crate::ui::overlay`]). `T` toggles it.
    overlay: bool,
    /// Whether the HUD may swallow the mouse (`--overlay-passthrough`, else `[ui]`).
    overlay_passthrough: bool,
    /// Which window mode has actually been applied, so the viewport commands go out on a
    /// change instead of every frame.
    window_mode: Option<bool>,
    /// The window's size before the HUD took it over: the full view comes back the size
    /// the rider left it.
    full_size: Option<egui::Vec2>,
    /// Whether the window was *maximized* before the HUD took it over. A maximized window cannot be
    /// resized at all, so the HUD has to leave that state to become small — and the full view has to ask
    /// for it back, or a trip into the HUD would cost the rider the window he was riding in.
    full_maximized: bool,
    /// The same for **fullscreen** — the other state that holds a window at a size of its own, and the one
    /// the report named: "wandert bei fullscreen jedesmal weiter raus, bis es weg ist". Left on the way into
    /// the HUD and asked for again on the way back, exactly like the maximized state.
    full_fullscreen: bool,
    /// The size the rider gave the HUD by resizing its window. Written back to the config when the
    /// full view returns — the window is theirs to size, and the next overlay should open the size
    /// they left it in.
    overlay_size: Option<egui::Vec2>,
    /// The size the current mode asked the window for: a difference from it is the rider.
    window_size: Option<egui::Vec2>,
    /// The inner size seen last frame, so a resize is only believed once it holds still.
    last_size: Option<egui::Vec2>,
    /// Frames still to ignore after a mode change. The compositor answers our size request a frame
    /// or two later, and until it does the window still carries the *other* mode's size — which
    /// must not be mistaken for the rider sizing the HUD.
    window_settle: u8,
    /// The route's stable id (a hash of its profile), so every ride recorded on
    /// this route can be recognised again later.
    route_id: String,
    route_name: Option<String>,
    /// The ride being written, while one is running. The journal is appended at
    /// 1 Hz and flushed, so a crash costs the last second, not the ride.
    recorder: Option<Recorder>,
    /// The finished ride: where it was written and what it came to. `Some` from
    /// the moment the files are on disk — the end screen and the export button
    /// both work from it.
    finished: Option<crate::record::Finalized>,
    /// Whether writing the ride out failed (the reason is in `last_error`), so
    /// the end screen can say so instead of showing an empty summary.
    save_failed: bool,
    /// What the export button did — the directory it wrote to, or why it failed.
    exported: Option<String>,

    /// Whether the history is in the place of the map / end screen right now.
    history_open: bool,
    /// Where the arcade view's horizon stands: eased towards the gradient as the ride climbs and descends.
    /// The view is stateless by design (it draws one frame from what it is told), so the memory lives with
    /// the ride.
    arcade_horizon: crate::ui::arcade::Horizon,
    /// The azimuth the arcade view's sun stands at: pinned to the heading the ride began on, so the sun
    /// starts straight ahead and travels across the sky as the route turns. `None` until a heading is
    /// known — and again after a ride restarts, which is a new ride from the top of the route.
    arcade_sun_deg: Option<f64>,
    /// The arcade view's corner map: the route's own shape, built once, told where the rider is each frame.
    /// `None` for a ride with no place behind it — a built-in session's generated line has no shape to draw,
    /// the same rule that disables its map chip.
    minimap: Option<crate::ui::minimap::MiniMap>,
    /// The glider view's own flight: its altitude integrates over time, so it lives here where the frame's
    /// length is known, and the view paints it.
    flight: crate::ui::glider::Flight,
    /// Which of the views the ride is shown in: the map, the distance bar, or the arcade floor. Chosen on the
    /// home screen before the ride and switchable here with `v`. A view, not a mode: the ride, the trainer
    /// and the recording are the same in all of them.
    view: View,
    /// The best complete ride on **this** route, if there is one: what the ride
    /// view compares against. Reloaded when a ride is written, so a new best is
    /// the reference straight away.
    reference: Option<crate::compare::RouteReference>,
    /// The ride list, drawn in the place of the map: loaded when it is opened (`h`).
    history: crate::ui::history::HistoryScreen,
    /// A box over the ride, and what its affirmative answer means: the question a finished ride asks
    /// ("save ride?"), and the news about where it was written. The box takes the mouse and
    /// `enter`/`escape` and leaves every other key to the ride — the rider's hands are on the bike.
    dialog: Option<(Dialog, Ask)>,

    /// How *this* ride ended against the best from before it (seconds, negative =
    /// faster). Taken when the ride finishes — before the reference is reloaded, or
    /// a new best would compare against itself — and shown on the end screen.
    finish_vs_best: Option<f64>,
    /// Recording failed (a full disk, no permission): say it once and keep
    /// riding instead of retrying on every frame.
    record_failed: bool,

    nav_enabled: bool,
    nav_zoom: u8,
    /// Fit the route into the viewport on the next frame (there is no viewport
    /// size yet when the app is constructed).
    fit_pending: bool,
    /// Keeps the desktop from blanking the screen while the ride runs (KDE turned
    /// it black mid-ride); held for the ride, not for the process.
    awake: crate::awake::WakeHold,
    /// When the window opened, so every log line can carry the ride's clock.
    started: Instant,
    last_frame: Option<Instant>,
}

/// What a ride starts with — decided on the command line and, when nothing was given
/// there, on the start screen.
///
/// Every mode flag has to reach the GUI (a flag honoured only by the headless paths
/// silently does nothing exactly where the rider needs it), so they are threaded
/// through here rather than read from the config inside the window.
pub struct Launch {
    /// What the ride is scaled with: the route's difficulty and the surface's rolling
    /// resistance.
    pub resistance: Resistance,
    /// The rolling resistance the FTMS frame carries. Which of the two carries the
    /// surface is `[surface] mode`'s business, not the ride's.
    pub surface_crr: f64,
    /// The surface this ride is on — the key its tuned resistance is written back to.
    pub surface_kind: crate::config::SurfaceKind,
    /// The config file in use, where a value tuned by feel goes back.
    pub config_path: PathBuf,
    /// `--no-ble`: drive the ride synthetically at this speed instead of touching the
    /// radio.
    pub sim_speed_kmh: Option<f64>,
    /// `--speed`: that speed was **named** by the rider, so the ride is driven at it and no power is
    /// invented for it — see [`Options::pinned_speed`].
    pub pinned_speed: bool,
    /// The session the start screen has been holding open — the connection happened there, so a ride
    /// never begins by scanning.
    pub(crate) session: Option<Session>,
    /// The handlebar remote the connection already opened — its reader, and with it the exclusive grab
    /// on the device ([`crate::input::Remote`]). `None` when none is configured.
    pub(crate) remote: Option<crate::input::Remote>,
    /// What that connection came to (trainer, strap, shifter), so the ride does not have to learn it
    /// again: the events that carried it were drained on the start screen.
    pub(crate) devices: Devices,
    /// `--overlay`: start the ride in the compact HUD (small, borderless, transparent).
    pub overlay: bool,
    /// `--overlay-passthrough`: may the HUD take no mouse at all? `None` = `[ui]` decides.
    pub overlay_passthrough: Option<bool>,
    /// The route is a built-in training profile: a generated straight line with no place behind it,
    /// so the ride view draws the distance bar where a route ride gets the map.
    pub profile_ride: bool,
    /// The ride is an `.erg` **workout**: a power prescribed over time rather than a route to be ridden.
    ///
    /// It comes with its own line (flat, and as long as the workout is guessed to be), which is why the
    /// route/profile/climbs a caller hands to [`RustbikeApp::new`] are a formality for such a ride. What
    /// changes with it: the trainer is asked for watts instead of a slope ([`crate::ride::Drive::Erg`]),
    /// and every screen that speaks in gradients speaks in loads instead.
    pub erg: Option<crate::erg::ErgWorkout>,
}

/// What the command line decided, before any route is known: the two overrides the
/// start screen offers, the headless flags, and whether a route was given at all.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `--speed`: the rider **named** the speed, so the ride is driven at it exactly, and no power is
    /// invented for it.
    ///
    /// A field of its own, because [`Self::sim_speed_kmh`] cannot say it: `--no-ble` fills that one in with
    /// a default even when `--speed` was not given (the demo needs *some* speed to be driven by), so
    /// `sim_speed_kmh.is_some()` means "a synthetic ride", never "the speed was chosen". It is
    /// [`RustbikeApp::synthetic_inputs`] that needs the difference.
    pub pinned_speed: bool,
    /// `--difficulty`: pins the difficulty for this run.
    pub difficulty: Option<f64>,
    /// `--surface`: pins the surface for this run.
    pub surface: Option<crate::config::SurfaceKind>,
    pub sim_speed_kmh: Option<f64>,
    pub scan_seconds: Option<u64>,
    /// A route file on the command line: ride it straight away, no start screen.
    pub route: Option<PathBuf>,
    /// The config file in use: what a value tuned by feel is written back to.
    pub config_path: PathBuf,
    /// `--overlay`: start the ride in the compact HUD.
    pub overlay: bool,
    /// `--overlay-passthrough`: let the mouse through the HUD. `None` = `[ui]` decides.
    pub overlay_passthrough: Option<bool>,
}

impl RustbikeApp {
    /// Build the ride view for a loaded route.
    ///
    /// No `CreationContext`: nothing here needs the window, which is what lets the
    /// start screen create a ride the moment a route is picked.
    pub fn new(
        config: Config,
        route: Route,
        profile: ElevationProfile,
        climbs: ClimbList,
        launch: Launch,
    ) -> Self {
        let Launch {
            resistance,
            surface_crr,
            surface_kind,
            config_path,
            sim_speed_kmh,
            pinned_speed,
            session,
            remote,
            devices,
            overlay,
            overlay_passthrough,
            profile_ride,
            erg,
        } = launch;
        // A ride with no place behind it cannot be shown on a map — the home screen already said so, and this
        // is the same rule, applied once where the view is built. A workout goes further: it has no road
        // either, so the graph is the only view that draws something true about it (`View::reachable`).
        let view = config.ui.view.for_ride(!profile_ride, erg.is_some());
        let min_zoom = config.tiles.min_zoom;
        let max_zoom = config.tiles.max_zoom;
        let cache_dir = config
            .tiles
            .cache_dir
            .clone()
            .unwrap_or_else(default_tile_cache);
        let tiles = TileStore::new(config.tiles.clone(), cache_dir);
        let nav_zoom = config.nav.zoom.clamp(min_zoom, max_zoom);
        let map = MapState {
            scale: config.map.scale.clamp(map::MIN_SCALE, map::MAX_SCALE),
            ..MapState::new(FALLBACK_CENTER, FALLBACK_ZOOM, min_zoom, max_zoom)
        };
        // The speed is computed from the rider's power, so the engine needs to know whose legs they are and
        // what the bike in the wind looks like: the config carries both.
        let physics = Physics {
            mass_kg: config.rider.weight_kg + config.rider.bike_weight_kg,
            cda_m2: config.rider.cda_m2,
            max_descent_kmh: config.rider.max_descent_kmh,
        };
        let mut engine = RideEngine::new(
            profile.clone(),
            &config.ride,
            resistance,
            physics,
            // A workout ride has no place at all: the line under it is flat and invented, and writing its
            // coordinates into the TCX would be writing down a road nobody rode.
            config.record.record_gps && erg.is_none(),
        );
        // …and the workout, when this ride is one: from here on the trainer is asked for a load rather than
        // a slope, and the ride ends on the workout's clock.
        if let Some(workout) = erg {
            engine.set_erg(workout);
        }
        // Ride from the start: with no trainer the fallback speed moves the
        // marker, with one it stands still until the rider pedals.
        engine.start();
        let nav_enabled = config.nav.enabled;
        // Computed once: the id is a hash of the whole profile, and every ride
        // recorded on this route has to carry the same one (that is what makes
        // the best-time comparison a lookup later).
        let route_id = crate::record::route_id(&profile);
        let route_name = route.name.clone();

        // `--no-ble`: leave the radio alone and drive the ride ourselves. The
        // window can then be exercised end to end — map, profile, the shifting
        // hint walking through the route — without a trainer and without getting
        // on the bike.
        // The session was opened by the start screen, where the connection is now shown; `--no-ble`
        // hands `None` and the ride drives itself, exactly as before.
        let mut session = session;

        // The surface rides in the frame the trainer's resistance comes from, so it is
        // set before the first grade goes out.
        if let Some(session) = session.as_mut() {
            session.set_sim_crr(surface_crr);
        }

        let keep_awake = config.ui.keep_awake;
        // Taking the mouse away from the HUD is opt-in: with it on, the way back is a key
        // rather than the button the rider can see.
        let overlay_passthrough = overlay_passthrough.unwrap_or(config.ui.overlay_passthrough);
        // The arcade view's corner map, measured off the route once — `profile` is moved into the struct
        // below, and the shape does not change while the ride does.
        let minimap = if profile_ride {
            None
        } else {
            crate::ui::minimap::MiniMap::of(&profile)
        };
        // The remote comes with the session from the start screen: its reader (and with it the
        // exclusive grab) is up from the moment the rider pressed Connect, not from the moment the
        // ride began — otherwise the desktop keeps the keys while the rider is getting ready.
        // The gear the ride begins in: the neutral point of the gear's resistance. Taken from the
        // session when there is one (it holds the shifting state), else from the config.
        let gear_neutral = session
            .as_ref()
            .map_or(config.shifting.default_gear, |session| session.gear());
        let profiles = crate::profiles::Profiles::load(&config);
        let mut app = Self {
            profiles,
            arcade_horizon: crate::ui::arcade::Horizon::default(),
            arcade_sun_deg: None,
            minimap,
            flight: crate::ui::glider::Flight::default(),
            config,
            route,
            profile,
            climbs,
            map,
            tiles,
            engine,
            session,
            devices,
            remote,
            last_error: None,
            slope_held_noted: false,
            finish_noted: false,
            leave_to_routes: false,
            resistance,
            surface_kind,
            gear_neutral,
            config_path,
            profile_ride,
            overlay,
            overlay_passthrough,
            window_mode: None,
            full_size: None,
            full_maximized: false,
            full_fullscreen: false,
            overlay_size: None,
            window_size: None,
            last_size: None,
            window_settle: 0,
            tuned_surface_pct: None,
            route_id,
            route_name,
            recorder: None,
            finished: None,
            save_failed: false,
            exported: None,
            history_open: false,
            view,
            // No box at the start of a ride: whether now is the time is asked on the page the route was
            // picked on (the start screen asks before it starts anything), and a ride that is already
            // running is not news.
            dialog: None,
            reference: None,
            history: crate::ui::history::HistoryScreen::new(),
            finish_vs_best: None,
            record_failed: false,
            nav_enabled,
            nav_zoom,
            fit_pending: true,
            last_frame: None,
            sim_speed_kmh,
            pinned_speed,
            shift: ShiftMemory::new(0.0),
            awake: crate::awake::WakeHold::new(keep_awake),
            started: Instant::now(),
        };
        // What this route has seen so far: the best complete ride is what the
        // ride view compares against.
        app.refresh_reference();
        // Seed the running average from the road under the wheels, or the hint
        // would spend its first half-minute creeping towards the truth.
        if let Some(hint) = app.shift_hint() {
            app.shift = ShiftMemory::new(hint.delta_pct());
        }
        app.note(format!(
            "ride scaled: difficulty {:.2}, surface {:+.1} % constant (crr {:.3} in the frame)",
            resistance.difficulty, resistance.surface_pct, surface_crr
        ));
        // The start gear, in the same unit as the ride view logs on every shift: the
        // rider can see straight away whether it is his bike's gear or a bigger one.
        if let Some(per_turn) = app.current_metres_per_turn() {
            app.note(format!(
                "start gear {} - {}",
                app.session.as_ref().map(|s| s.gear()).unwrap_or(0),
                crank_turn_note(per_turn, app.config.shifting.bike_m)
            ));
        }
        if let Some(speed) = sim_speed_kmh {
            // Through `note`, so it also reaches the terminal: "is it really not
            // touching the radio?" should be answerable from the log.
            app.note(format!(
                "simulation: no Bluetooth, driving the route at {speed:.0} km/h"
            ));
        }
        app
    }

    /// Whether the ride is driven by the trainer rather than the fallback.
    fn live(&self) -> bool {
        self.session.is_some()
    }

    /// Ground per pedal stroke in the current gear — the number that says whether a gear
    /// will feel like the bike outside (a real gravel bike is ~5.5 m).
    fn current_metres_per_turn(&self) -> Option<f64> {
        let wheel = self.config.shifting.wheel_m;
        metres_per_turn(self.session.as_ref()?.gear_ratio(), wheel)
    }

    /// Speed of the fallback drive: whatever `--no-ble` asked for, else the
    /// default.
    fn fallback_speed_kmh(&self) -> f64 {
        fallback_speed(self.sim_speed_kmh)
    }

    fn reading_at_position(&self) -> Option<ProfileReading> {
        self.profile.at_distance(self.engine.position_m())
    }

    /// The workout strip's own data, when this ride is an `.erg` workout: the workout (the engine holds it),
    /// where the ride stands on its clock, and the samples the recorder has written so far.
    ///
    /// `None` on a route ride — which is what makes the panel fall back to the profile strip. One question
    /// ("what does this ride ask of me"), two answers, and the screen that shows it is the same one either
    /// way.
    fn workout_strip(&self) -> Option<crate::ui::workout::Strip<'_>> {
        let workout = self.engine.erg()?;
        Some(crate::ui::workout::Strip {
            workout,
            elapsed_s: self.engine.elapsed_s(),
            samples: self
                .recorder
                .as_ref()
                .map(|recorder| recorder.samples())
                .unwrap_or(&[]),
        })
    }

    /// What the profile strip marks: where the rider is, and where the ride being compared was at this
    /// moment.
    ///
    /// Both views that draw a strip ask for this one value — the ride view's own panel and the compact
    /// HUD — so "how do I stand against that ride" is answered from the same numbers in both, and the
    /// ghost is the one the map and the distance bar draw ([`ghost_distance`]).
    fn profile_marks(&self) -> profile_view::Marks {
        profile_view::Marks {
            playhead_m: Some(self.engine.position_m()),
            ghost_m: ghost_distance(
                self.reference.as_ref(),
                self.engine.state(),
                self.engine.elapsed_s(),
            ),
            route_color: map::route_color(&self.config.map),
        }
    }

    fn note(&mut self, text: String) {
        // To stdout only: the terminal is where the BLE conversation is read (and
        // piped into a log file), and the window keeps the ride's own numbers
        // instead of repeating the commentary. Timestamped with the ride's own
        // clock, because "the link keeps dropping" is only answerable as "dropping
        // every 40 seconds" — and a log that cannot say when is a log that cannot
        // say why.
        let elapsed = self.started.elapsed().as_secs();
        println!("[{:02}:{:02}] {text}", elapsed / 60, elapsed % 60);
    }

    /// Drain the BLE session and update what the UI shows.
    fn poll_session(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let mut notes = Vec::new();
        for event in session.poll() {
            match event {
                SessionEvent::Adapter(text) => notes.push(format!("adapter {text}")),
                SessionEvent::Device(_) | SessionEvent::ScanFinished { .. } => {}
                SessionEvent::Connected(info) => {
                    self.devices.joined(Role::Trainer, &info.name);
                    notes.push(format!(
                        "connected: {} (fw {})",
                        info.name,
                        info.firmware_revision.as_deref().unwrap_or("?")
                    ));
                    if let Some(weight) = info.weight_kg {
                        notes.push(format!("trainer knows a rider weight of {weight:.0} kg"));
                    }
                }
                SessionEvent::Peer {
                    role,
                    name,
                    battery,
                    firmware,
                } => {
                    self.devices.joined(role, &name);
                    self.devices.set_battery(role, battery);
                    // The firmware of the two Click shells is worth seeing: they
                    // are separate devices and can disagree.
                    notes.push(format!(
                        "{} {name}{}{}",
                        role.as_str(),
                        battery.map(|b| format!(" ({b} %)")).unwrap_or_default(),
                        firmware.map(|f| format!(" fw {f}")).unwrap_or_default()
                    ));
                }
                SessionEvent::PeerLost { role, name, reason } => {
                    self.devices.lost(role);
                    notes.push(format!("{} {name}: {reason}", role.as_str()));
                }
                SessionEvent::Telemetry(_) => {}
                SessionEvent::Shift { gear, harder, from } => {
                    // The gear is not a gear to this trainer: it becomes resistance, and that is
                    // what the rider feels (see `apply_gear_resistance`).
                    self.apply_gear_resistance();
                    let mut line = format!(
                        "gear {gear}/24 ({}){}",
                        if harder { "harder" } else { "easier" },
                        from.map(|f| format!("  <- {f}")).unwrap_or_default()
                    );
                    // What the gear is worth as ground per pedal stroke: the one number
                    // that tells a rider whether the trainer will feel like the bike
                    // outside (see the README).
                    if let Some(per_turn) = self.current_metres_per_turn() {
                        // Every shift repeats the comparison, because shifting up is how a
                        // rider answers a ride that feels too easy — and it is also how the
                        // speed stops matching the bike.
                        line.push_str(&format!(
                            " - {}",
                            crank_turn_note(per_turn, self.config.shifting.bike_m)
                        ));
                    }
                    notes.push(line);
                }
                SessionEvent::Note(text) => notes.push(text),
                SessionEvent::Error(text) => {
                    self.last_error = Some(text.clone());
                    notes.push(format!("error: {text}"));
                }
                SessionEvent::Disconnected { reason, packets } => {
                    // A new session starts from scratch: the slope has not gone
                    // out yet, and the log may say so once again.
                    self.slope_held_noted = false;
                    self.devices.clear();
                    notes.push(format!("disconnected: {reason} ({packets} packets)"));
                }
            }
        }
        for text in notes {
            self.note(text);
        }
    }

    /// Centre, rotation, zoom and tilt for the navigation view.
    fn apply_nav(&mut self, reading: &ProfileReading) {
        if !self.nav_enabled {
            return;
        }
        let window = self.config.nav.heading_window_m;
        if let Some(heading) = self.profile.heading_at(reading.distance_m, window) {
            self.map.bearing_up = heading;
        }
        self.map.zoom = self.nav_zoom.clamp(self.map.min_zoom, self.map.max_zoom);
        self.map.tilt = self.config.nav.tilt.clamp(0.0, 8.0);
        self.map.anchor_from_top = self.config.nav.anchor.clamp(0.0, 1.0);
        self.map.center = reading.latlon;
    }

    /// The cabinet's camera: which way the rider is pointing, where the ride's sun stands, and the road's
    /// course ahead — `(heading_deg, sun_azimuth_deg, course)`.
    ///
    /// The heading is the direction of travel over the same window the navigation view measures it over —
    /// one heading in the app, so the map's arrow and the cabinet's road cannot disagree about a turn. The
    /// sun's azimuth was pinned where the ride began (in the frame loop, whatever view was up then). Both are
    /// handed over as the world quantities they are; where they leave the sun on the screen — it travels the
    /// *other* way from the road — is the view's business (`ui::arcade::sun_offset_deg`).
    fn arcade_camera(&mut self) -> (f64, f64, [f32; crate::ui::arcade::ROAD_SAMPLES]) {
        let position = self.engine.position_m();
        let Some(heading) = self
            .profile
            .heading_at(position, self.config.nav.heading_window_m)
        else {
            // No direction yet — the very start of a route whose first metres are shorter than the window,
            // or a profile with nothing to measure. A straight road, and the sun where it is.
            return (0.0, 0.0, [0.0; crate::ui::arcade::ROAD_SAMPLES]);
        };
        let azimuth = self.arcade_sun_deg.unwrap_or(heading);
        let course = crate::ui::arcade::road_ahead(&self.profile, position, heading);
        (heading, azimuth, course)
    }

    /// Leave the navigation view (a pan means looking around).
    fn leave_nav(&mut self) {
        self.nav_enabled = false;
        self.map.bearing_up = 0.0;
        self.map.tilt = 0.0;
        self.map.anchor_from_top = 0.5;
    }

    fn advance(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = self
            .last_frame
            .map(|last| now.saturating_duration_since(last).as_secs_f64().min(0.25))
            .unwrap_or(0.0);
        self.last_frame = Some(now);
        // The arcade view's horizon follows the gradient the ride is on, eased over a few seconds — a
        // camera that snapped whenever the route's gradient wobbled would make a rider seasick. Kept here
        // because this is the one place a frame's length is known.
        let reading = self.reading_at_position();
        let gradient = reading.map(|reading| reading.gradient_pct).unwrap_or(0.0);
        self.arcade_horizon.follow(gradient, dt as f32);
        // …and the corner map's dot, which is nothing but the rider's own place on the shape of the route.
        if let (Some(minimap), Some(reading)) = (self.minimap.as_mut(), reading) {
            minimap.place(reading.latlon, reading.distance_m);
        }
        // The cabinet's sun stands at the azimuth the ride *began* on, so it is pinned as soon as a heading
        // is known — whichever view the ride happens to be shown in. Left to the drawing, switching to the
        // arcade view mid-ride would put the sun back in the middle of the sky.
        if self.arcade_sun_deg.is_none()
            && let Some(heading) = self
                .profile
                .heading_at(self.engine.position_m(), self.config.nav.heading_window_m)
        {
            self.arcade_sun_deg = Some(heading);
        }

        if self.engine.state() == RideState::Running {
            // Live: whatever the trainer reports — 0 while nobody pedals, so the
            // marker stops when the rider stops. Without hardware: the one set of
            // inputs both the driver and every readout are built from.
            let inputs = self.ride_inputs();
            let tick = self.engine.tick(dt, inputs);
            // The glider view's flight: its wing is the rider's watts, and it only beats while the ride runs.
            let gradient = self
                .reading_at_position()
                .map(|reading| reading.gradient_pct)
                .unwrap_or(0.0);
            self.flight.advance(
                dt as f32,
                inputs.power_w.map(|watts| watts as f64),
                inputs.cadence_rpm,
                gradient,
                self.engine.position_m(),
            );
            // The recorder hangs off the ride, not off a menu: a ride that is
            // under way is a ride that is being written.
            if self.recorder.is_none() && !self.record_failed {
                self.start_recording();
            }
            let mut write_error = None;
            if let Some(sample) = tick.sample
                && let Some(recorder) = self.recorder.as_mut()
            {
                write_error = recorder.record(sample).err();
            }
            if let Some(err) = write_error {
                // The journal write failed mid-ride (a full or unmounted disk).
                // Write out what was ridden instead of losing it, and say so.
                self.record_failed = true;
                let text = format!("the journal write failed: {err:#}");
                self.note(format!("error: {text}"));
                self.last_error = Some(text);
                self.finish_recording();
            }
            if let Some(grade) = tick.grade {
                // The slope may only go out once the handshake finished.
                let ready = self
                    .session
                    .as_ref()
                    .is_some_and(|session| session.is_ready());
                if ready {
                    if let Some(session) = self.session.as_mut() {
                        session.set_grade(grade);
                    }
                } else if self.session.is_some() && !self.slope_held_noted {
                    // Say it once, and say why: on the fifth ride test the
                    // trainer never got a slope and the log said nothing at all
                    // about it — "holding the slope back" and "the slope is
                    // fine" looked exactly alike afterwards.
                    self.slope_held_noted = true;
                    self.note(
                        "slope held back - the trainer has not taken control yet (FTMS handshake)"
                            .into(),
                    );
                }
            }
            // …and the load a workout prescribes, by the same rule: nothing goes out before the handshake is
            // through. A **refused** write is asked again on the next tick rather than dropped — an interval
            // can begin inside those few seconds, and a workout that started there would otherwise never be
            // prescribed at all.
            if let Some(target) = tick.target_w {
                let sent = match self.session.as_mut() {
                    Some(session) => session.set_target_power(target),
                    None => false,
                };
                if !sent {
                    self.engine.hold_target_back();
                }
            }
        }
        // The route is done. The banner follows the state on its own; this is
        // the one line in the log that outlives the window, and it says the two
        // numbers a rider wants after an hour (the engine has no averages yet,
        // they come with the end screen in M4).
        if self.engine.state() == RideState::Finished && !self.finish_noted {
            self.finish_noted = true;
            let units = Units::from_name(&self.config.ui.units);
            // The finish line carries the comparison when there is one: "did I beat
            // it?" is the question a rider asks the moment the route ends.
            let mut line = format!(
                "finish - {} in {}",
                units.format_distance(self.engine.position_m()),
                Units::format_duration(self.engine.elapsed_s())
            );
            let vs_best = self.reference.as_ref().and_then(|reference| {
                reference.delta(self.engine.position_m(), self.engine.elapsed_s())
            });
            if let Some(delta) = vs_best {
                line.push_str(&format!(" ({} vs best)", Units::format_delta(delta)));
            }
            self.finish_vs_best = vs_best;
            self.note(line);
            // The ride is over, and whether it is kept is the rider's call — so it is asked, and the
            // writing happens on the answer ("save ride?"). A ride that is not kept leaves its journal
            // behind (the raw samples are on disk already) but no TCX and no sidecar, so it never shows up
            // in the history.
            let line = format!(
                "{} in {}",
                units.format_distance(self.engine.position_m()),
                Units::format_duration(self.engine.elapsed_s())
            );
            self.dialog = Some((
                Dialog::question("Save ride?", &line, "OK", "Discard"),
                Ask::Save,
            ));
            // The ride is over: what felt right is worth keeping.
            self.save_tuned();
            // One more frame: a finished ride repaints for no other reason, and
            // the banner is drawn in this frame's panels.
            ctx.request_repaint();
        }
        // The hint's verdict is folded forward with the same clock as the ride,
        // so its hold is measured in seconds the rider would recognise.
        self.update_shift_hint(dt);
        // egui only repaints on input by default. The ride needs frames to move,
        // the fade needs frames to fade, and — just as important — the BLE session
        // is only polled inside `ui()`, so without a repaint the scan would never
        // be read and the trainer never connected.
        if self.engine.state() == RideState::Running {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        } else if self.session.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // Hold the desktop's idle timer off for as long as the ride lasts (KDE
        // blanked the screen in the middle of one). The ride starts itself, so
        // the guard is taken on the first frame and given up when it ends.
        if let Some(note) = self.awake.sync(self.engine.state()) {
            self.note(note);
        }
    }

    /// What the ride is reporting this moment: the session's inputs, or — with `--no-ble` — the
    /// synthetic ones the window is driven by.
    ///
    /// One owner for both: the frame that advances the ride ([`Self::advance`]) and everything that reads
    /// a number off it (the HUD, MQTT, the fan) ask here, so what is shown is what is ridden. It used to be
    /// two copies of the same literal, which is how the ride could be driven by one number and drawn from
    /// another.
    fn ride_inputs(&self) -> Inputs {
        self.session
            .as_ref()
            .map(|session| session.inputs())
            .unwrap_or_else(|| self.synthetic_inputs())
    }

    /// The inputs of a ride without hardware.
    ///
    /// **With `--speed` the ride is driven by that speed and no power is invented for it.** The flag names
    /// a speed, the app's own line says so ("driving the route at N km/h"), and the demo it exists for is a
    /// *comparison* — a planted 60 km/h reference against a ride at 50 or 70. Left to the physics the flag
    /// would mean nothing, which is the choice `record::simulate_frames` already makes for `--simulate`.
    ///
    /// **Without `--speed`** there is no named speed to honour, so the demo is power-driven: a
    /// representative [SYNTHETIC_POWER_W], so the numbers (and the glider's wing) have something to live
    /// on, and the ride behaves like a real one — slower up a climb, faster down it.
    ///
    /// The question is [`Options::pinned_speed`], not whether a speed is *set*: `--no-ble` alone sets
    /// [`Self::sim_speed_kmh`] to the default, so "there is a synthetic speed" is true of every run without
    /// hardware.
    fn synthetic_inputs(&self) -> Inputs {
        Inputs {
            speed_kmh: self.fallback_speed_kmh(),
            power_w: (!self.pinned_speed).then_some(SYNTHETIC_POWER_W),
            cadence_rpm: Some(SYNTHETIC_CADENCE_RPM),
            heart_rate_bpm: None,
        }
    }

    /// What MQTT publishes.
    ///
    /// Built from the same values the HUD shows, so a number in Home Assistant and the
    /// number on the bars cannot drift apart. The gradient is the one the rider *feels*
    /// (`grade_sent_pct`: the route's gradient plus the surface's constant term) — that is
    /// what a fan curve reacts to, not what the map says.
    pub(crate) fn mqtt_snapshot(&self) -> crate::mqtt::Snapshot {
        let inputs = self.ride_inputs();
        crate::mqtt::Snapshot {
            state: self.engine.state(),
            speed_kmh: self.engine.speed_kmh(),
            gradient_pct: self.engine.grade_sent_pct(),
            power_w: inputs.power_w,
            cadence_rpm: inputs.cadence_rpm,
            heart_rate_bpm: inputs.heart_rate_bpm,
            gear: self.session.as_ref().map(|session| session.gear()),
            distance_m: self.engine.position_m(),
            elapsed_s: self.engine.elapsed_s(),
            best_delta_s: self.reference.as_ref().and_then(|reference| {
                reference.delta(self.engine.position_m(), self.engine.elapsed_s())
            }),
            devices: crate::mqtt::ROLES.map(|role| crate::mqtt::Device {
                role,
                connected: self.devices.name(role).is_some(),
                battery_pct: self.devices.battery(role),
                // A connected device's signal strength is not something the BLE layer
                // reports (only scans are), so the entity honestly reads `unknown`.
                rssi_dbm: None,
            }),
        }
    }

    /// The watts and the ride's state, for the fan's rule — which lives in the root, because a fan is not
    /// a thing of the ride: it runs before one, after one, and while the ride view is gone.
    pub(crate) fn fan_inputs(&self) -> (RideState, Option<i16>) {
        (self.engine.state(), self.ride_inputs().power_w)
    }

    /// The config as the ride has it — it starts from the picker's copy and writes back what was tuned
    /// while riding, so this is the newer one when the ride ends.
    pub fn config(&self) -> &Config {
        &self.config
    }

    fn telemetry_bar(&self, ui: &mut egui::Ui) {
        let units = Units::from_name(&self.config.ui.units);
        let scale = self.config.ui.text_scale.clamp(0.6, 4.0);
        let inputs = self.ride_inputs();
        // A grid, so the values spread across the whole width instead of
        // huddling on the left (the canvas mock-up has them as tiles).
        let metrics: Vec<(&str, String, bool)> = vec![
            ("Time", format_duration(self.engine.elapsed_s()), false),
            (
                "Distance",
                units.format_distance(self.engine.position_m()),
                false,
            ),
            ("Speed", units.format_speed(self.engine.speed_kmh()), false),
            (
                "Power",
                inputs
                    .power_w
                    .map(|p| format!("{p} W"))
                    .unwrap_or_else(|| "- W".into()),
                false,
            ),
            (
                "Cadence",
                inputs
                    .cadence_rpm
                    .map(|c| format!("{c:.0} rpm"))
                    .unwrap_or_else(|| "- rpm".into()),
                false,
            ),
            (
                "HR",
                inputs
                    .heart_rate_bpm
                    .map(|h| format!("{h} bpm"))
                    .unwrap_or_else(|| "- bpm".into()),
                false,
            ),
            // What the ride is being *asked* for: a gradient on a route ride, a load on a workout — the same
            // slot, because it is the same question ("what am I supposed to be doing"). On an ERG ride the
            // gradient is nothing by definition and the surface and the gears stop mattering, so a grade
            // there would be a number that means nothing at all.
            match self.engine.target_w() {
                Some(target) => ("Target", format!("{target:.0} W"), false),
                None => (
                    "Grade",
                    format!("{:+.1} %", self.engine.grade_sent_pct()),
                    false,
                ),
            },
            // The gear stands **last**, at the right end of the row: it is the one value the rider changes
            // while riding, and he asked for it there ("die Ganganzeige nach ganz rechts verschieben").
            (
                "Gear",
                self.session
                    .as_ref()
                    .map(|session| format!("{}/24", session.gear()))
                    .unwrap_or_else(|| "-".into()),
                true,
            ),
        ];
        metrics_row(ui, scale, &metrics);

        // Status line, then the last few log lines.
        //
        // What it carries: the ride's state (each state in its own colour, so riding
        // is green and a stopped ride amber at a glance) and which of the three BLE
        // roles is connected — the two things a rider glances at from the
        // saddle. Nothing else. No "no Bluetooth: simulated drive at ..." and no "nav
        // view": the first repeats the SIMULATION line right below, the second is
        // visible in the tilted map itself. "scanning" stays — that one is feedback
        // about the ride's own hardware.
        let scanning = self.live()
            && self
                .session
                .as_ref()
                .is_some_and(|session| session.is_scanning());
        let parts = status_parts(&self.devices, scanning);
        // One wrapped row so a long line (three devices) still breaks where the
        // window is narrow; no item spacing, because the text
        // parts carry their own separators.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for part in &parts {
                match part {
                    StatusPart::Text(text) => {
                        ui.label(egui::RichText::new(text).size(15.0 * scale));
                    }
                    StatusPart::Role { role, device } => match device {
                        Some(name) => {
                            ui.label(
                                egui::RichText::new(format!("{role} {name} ")).size(15.0 * scale),
                            );
                            crate::ui::style::tick_marker(ui, 15.0 * scale, STATUS_ONLINE);
                        }
                        None => {
                            ui.label(egui::RichText::new(format!("{role} ")).size(15.0 * scale));
                            crate::ui::style::cross_marker(ui, 15.0 * scale, STATUS_OFFLINE);
                        }
                    },
                }
            }
        });
        self.simulation_ui(ui, scale);
        self.finish_ui(ui, scale);
        // The running commentary lives in the terminal, where it can be piped and
        // searched; the window would only repeat it. A fault is the exception and
        // stays visible for good.
        if let Some(error) = &self.last_error {
            crate::ui::style::status_error(ui, error, scale);
        }
    }

    /// The right-hand column: what is ahead on the route. The best-time
    /// comparison joins it once rides are archived.
    fn side_panel(&self, ui: &mut egui::Ui) {
        let scale = self.config.ui.text_scale.clamp(0.6, 4.0);
        let units = Units::from_name(&self.config.ui.units);
        // What the ride is *doing*, at the top of the column and cut off from the rest by a line: one word a
        // rider glances at from the saddle, in the column where the ride's own numbers live. It used to be the
        // first word of the status line, and that line is where the app writes its faults — a state among
        // faults is read as one of them ("zeige 'riding' (status) im Panel oberhalb von BEST TIME als mit Linie
        // getrennter Section").
        //
        // A plain label, so it starts at the column's left edge like everything under it ("'riding'-Anzeige
        // bitte linksbündig"). The right-aligned version had to sit in a `ui.horizontal` row — a
        // `with_layout(right_to_left)` on its own takes all the space that is left in the panel and squeezes
        // everything below it out.
        ui.label(
            egui::RichText::new(state_word(self.engine.state()))
                .size(22.0 * scale)
                .strong()
                .color(state_color(self.engine.state())),
        );
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(12.0);
        self.shift_hint_ui(ui, scale);
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(egui::RichText::new("AHEAD").weak().size(13.0 * scale));
        ui.add_space(6.0);
        // …and on a workout ride the same column answers the question that ride has instead of a climb's:
        // what the session holds right now, what is left of it, and what it changes to next.
        if let Some(workout) = self.engine.erg() {
            self.workout_ahead_ui(ui, scale, workout);
            self.best_time_ui(ui, scale);
            return;
        }
        match self
            .climbs
            .progress(&self.profile, self.engine.position_m())
        {
            Some(progress) => {
                let climb = progress.climb;
                ui.label(egui::RichText::new("Climb").weak().size(14.0 * scale));
                ui.label(
                    egui::RichText::new(units.format_distance(progress.remaining_m))
                        .strong()
                        .size(36.0 * scale)
                        .color(egui::Color32::from_rgb(235, 140, 70)),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{} to go - {:.1} % average",
                        units.format_elevation(progress.remaining_gain_m),
                        climb.avg_gradient_pct
                    ))
                    .size(15.0 * scale),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(format!(
                        "summit at {} (start {})",
                        units.format_distance(climb.summit_m),
                        units.format_distance(climb.start_m)
                    ))
                    .weak()
                    .size(13.0 * scale),
                );
            }
            None => {
                ui.label(egui::RichText::new("no climb ahead").size(18.0 * scale));
            }
        }
        self.best_time_ui(ui, scale);
    }

    /// The workout ride's own answer for the side column's `AHEAD`: what the session holds **now**, how much
    /// of it is left, and what it changes to next.
    ///
    /// The same three questions a climb answers there — how hard, how long, what comes after — which is why
    /// it is the same place on the screen and not a panel of its own.
    fn workout_ahead_ui(&self, ui: &mut egui::Ui, scale: f32, workout: &crate::erg::ErgWorkout) {
        let elapsed = self.engine.elapsed_s();
        ui.label(egui::RichText::new("Now").weak().size(14.0 * scale));
        ui.label(
            egui::RichText::new(format!("{:.0} W", workout.target_w_at(elapsed)))
                .strong()
                .size(36.0 * scale)
                // The app's amber: the same tone the workout strip fills the prescription in, so the number
                // and the picture are the same thing twice.
                .color(crate::ui::style::AMBER),
        );
        ui.label(
            egui::RichText::new(format!(
                "in {} - {} left of {}",
                Units::format_duration(elapsed),
                Units::format_duration(workout.remaining_s(elapsed)),
                Units::format_duration(workout.duration_s())
            ))
            .size(15.0 * scale),
        );
        ui.add_space(10.0);
        match workout.next_change(elapsed) {
            Some((at_s, watts)) => {
                ui.label(egui::RichText::new("Next").weak().size(14.0 * scale));
                ui.label(
                    egui::RichText::new(format!(
                        "{:.0} W in {}",
                        watts,
                        Units::format_duration((at_s - elapsed).max(0.0))
                    ))
                    .strong()
                    .size(22.0 * scale),
                );
            }
            None => {
                ui.label(egui::RichText::new("last block").weak().size(14.0 * scale));
            }
        }
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(format!(
                "average {:.0} W - peak {:.0} W",
                workout.average_w(),
                workout.peak_w()
            ))
            .weak()
            .size(13.0 * scale),
        );
    }

    /// What the reference ride says: its time, when it was ridden, and where the rider stands against it.
    /// Split out because the side column reaches it from two places — a route ride through its climbs, a
    /// workout ride directly.
    fn best_time_ui(&self, ui: &mut egui::Ui, scale: f32) {
        ui.add_space(20.0);
        ui.separator();
        ui.label(egui::RichText::new("BEST TIME").weak().size(13.0 * scale));
        match &self.reference {
            Some(reference) => {
                ui.label(
                    egui::RichText::new(Units::format_duration(reference.duration_s))
                        .strong()
                        .size(34.0 * scale),
                );
                let when = crate::history::format_started(
                    reference.started_at_unix,
                    crate::history::local_offset(),
                );
                ui.label(
                    egui::RichText::new(format!("the ride from {when}"))
                        .weak()
                        .size(13.0 * scale),
                );
                ui.add_space(6.0);
                // Where the rider stands *right now*, measured over distance (so a
                // pause does not push him back) and interpolated inside the bin (so
                // the number moves instead of stepping every 100 m).
                match reference.delta(self.engine.position_m(), self.engine.elapsed_s()) {
                    Some(delta) => {
                        let text = Units::format_delta(delta);
                        let ahead = text.starts_with('-');
                        ui.label(egui::RichText::new(text).strong().size(28.0 * scale).color(
                            if ahead {
                                egui::Color32::from_rgb(120, 230, 140)
                            } else {
                                egui::Color32::from_rgb(235, 140, 70)
                            },
                        ));
                        ui.label(
                            egui::RichText::new(if ahead { "ahead" } else { "behind" })
                                .weak()
                                .size(13.0 * scale),
                        );
                    }
                    // Past what the reference covered: nothing to compare.
                    None => {
                        ui.label(
                            egui::RichText::new("past your best ride's end")
                                .weak()
                                .size(14.0 * scale),
                        );
                    }
                }
            }
            None => {
                ui.label(
                    egui::RichText::new("no complete ride on this route yet - finish one and it becomes the reference")
                        .weak()
                        .italics()
                        .size(14.0 * scale),
                );
            }
        }
    }

    /// What the route does over the next [`SHIFT_LOOKAHEAD_FAR_M`]: the
    /// observation that riding outdoors gives for free.
    ///
    /// Both sides of the comparison are *averages over a stretch* rather than
    /// point readings — see the constants above. A point reading on a wavy route
    /// changes several times a second, which is exactly the twitchiness that
    /// makes a display useless in the saddle.
    fn shift_hint(&self) -> Option<ShiftHint> {
        let position = self.engine.position_m();
        let total = self.profile.total_distance_m;
        // "Now" is the stretch just ridden, not the metre under the wheel.
        let now_pct = mean_gradient_between(
            &self.profile,
            (position - SHIFT_LOOKBACK_M).max(0.0),
            position,
        )?;
        // Near the end of the route there is nothing left to look at, so the
        // hint falls back to the road under the wheels and goes quiet.
        let near = (position + SHIFT_LOOKAHEAD_NEAR_M).min(total);
        let far = (position + SHIFT_LOOKAHEAD_FAR_M).min(total);
        let ahead_pct = if far > near {
            mean_gradient_between(&self.profile, near, far)?
        } else {
            now_pct
        };
        Some(ShiftHint { now_pct, ahead_pct })
    }

    /// Fold the current reading into the hint's memory, and let it decide whether
    /// the verdict may move.
    ///
    /// Time-based rather than per-frame, so the hint behaves the same at 30 and
    /// at 144 frames per second; the clock is the ride's own elapsed time.
    fn update_shift_hint(&mut self, dt: f64) {
        let Some(hint) = self.shift_hint() else {
            return;
        };
        self.shift
            .update(hint.delta_pct(), dt, self.engine.elapsed_s());
    }

    /// The excerpt's own reading of the profile at `distance_m`: height and
    /// gradient averaged over ±[`SHIFT_EXCERPT_SMOOTH_M`] of samples.
    ///
    /// Averaging never crosses a track break — the two sides are different rides,
    /// and joining them would invent a wall that is not there.
    fn excerpt_point(&self, distance_m: f64) -> Option<ExcerptPoint> {
        let (elevation_m, gradient_pct, segment) =
            average_around(&self.profile.samples, distance_m, SHIFT_EXCERPT_SMOOTH_M)?;
        Some(ExcerptPoint {
            distance_m,
            elevation_m,
            gradient_pct,
            segment,
        })
    }

    /// The shifting hint, big enough to read from the saddle: an arrow for the
    /// way the road is about to change, a colour for how hard what is coming will
    /// be (green easy, red it hurts), and how far to move the gear.
    fn shift_hint_ui(&self, ui: &mut egui::Ui, scale: f32) {
        let Some(hint) = self.shift_hint() else {
            return;
        };
        // The *held* verdict, not this instant's reading: the point of the whole
        // exercise is that the call does not follow every bump in the road.
        let trend = self.shift.trend;
        // The colour is the *difficulty ahead*, not the size of the change: red
        // means "shift now", whichever way the arrow points.
        let colour = grade_colour(hint.ahead_pct);

        ui.label(egui::RichText::new("SHIFTING").weak().size(13.0 * scale));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            match trend {
                ShiftTrend::Steepens => arrow_marker(ui, 38.0 * scale, colour, true),
                ShiftTrend::Eases => arrow_marker(ui, 38.0 * scale, colour, false),
                ShiftTrend::Steady => steady_marker(ui, 38.0 * scale, colour),
            }
            let word = match trend {
                ShiftTrend::Steepens => "EASIER",
                ShiftTrend::Eases => "HARDER",
                ShiftTrend::Steady => "HOLD",
            };
            ui.label(
                egui::RichText::new(word)
                    .strong()
                    .size(34.0 * scale)
                    .color(colour),
            );
        });

        let advice = shift_advice(
            trend,
            self.shift.delta_ema,
            self.config.shifting.gear_resistance_pct,
        );
        ui.label(egui::RichText::new(advice).size(17.0 * scale));
        ui.add_space(8.0);
        self.profile_excerpt_ui(ui, scale);
    }

    /// A magnified window on the real elevation profile, ahead of the wheels.
    ///
    /// The steepness bar said how hard the next stretch is; this says what it
    /// *does* — the rider can watch the route develop, waves and all, which is
    /// the thing they would simply see outdoors. The height auto-fits the window
    /// it shows, so the waves stay readable instead of flattening into a line,
    /// and the white line marks the wheels. The shaded band is the stretch the
    /// verdict averages over ([`SHIFT_LOOKAHEAD_NEAR_M`]..[`SHIFT_LOOKAHEAD_FAR_M`]),
    /// drawn so the rider can see the road the arrow is talking about.
    fn profile_excerpt_ui(&self, ui: &mut egui::Ui, scale: f32) {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(60.0), 110.0 * scale),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, egui::Color32::from_gray(22));

        let position = self.engine.position_m();
        let from = (position - SHIFT_WINDOW_BEHIND_M).max(0.0);
        let to = (position + SHIFT_WINDOW_AHEAD_M).min(self.profile.total_distance_m);
        let span = to - from;
        if span <= 0.0 || self.profile.samples.len() < 2 {
            return;
        }

        // Resample the window into a smooth curve. The excerpt fits a few dozen
        // metres of height into a couple of hundred pixels, so the vertical gain
        // is enormous and every centimetre of noise in the samples would become a
        // spike; the raw samples are right for the big profile panel, but here
        // the shape is what has to read.
        let mut curve: Vec<ExcerptPoint> = Vec::new();
        let mut distance = from;
        while distance <= to {
            if let Some(point) = self.excerpt_point(distance) {
                curve.push(point);
            }
            distance += SHIFT_EXCERPT_STEP_M;
        }
        if curve.len() < 2 {
            return;
        }

        let mut min_elevation = f64::INFINITY;
        let mut max_elevation = f64::NEG_INFINITY;
        for point in &curve {
            min_elevation = min_elevation.min(point.elevation_m);
            max_elevation = max_elevation.max(point.elevation_m);
        }
        let centre = (min_elevation + max_elevation) / 2.0;
        let elevation_span = (max_elevation - min_elevation).max(SHIFT_EXCERPT_MIN_SPAN_M);

        let x_of = |distance_m: f64| {
            rect.min.x + (((distance_m - from) / span) as f32).clamp(0.0, 1.0) * rect.width()
        };
        let y_of = |elevation_m: f64| {
            rect.center().y
                - ((elevation_m - centre) / elevation_span) as f32 * rect.height() * 0.80
        };

        // Drawn pair by pair: a profile is not convex, so a single filled polygon
        // would triangulate wrongly — but every pair is a trapezoid, and a
        // trapezoid is.
        let width = (2.6 * scale).max(1.8);
        for pair in curve.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            // Never draw across a segment break: the two ends are not adjacent.
            if a.segment != b.segment {
                continue;
            }
            let (x0, x1) = (x_of(a.distance_m), x_of(b.distance_m));
            let (y0, y1) = (y_of(a.elevation_m), y_of(b.elevation_m));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x0, rect.max.y - 1.0),
                    egui::pos2(x1, rect.max.y - 1.0),
                    egui::pos2(x1, y1),
                    egui::pos2(x0, y0),
                ],
                egui::Color32::from_gray(48),
                egui::Stroke::NONE,
            ));
            let colour = grade_colour((a.gradient_pct + b.gradient_pct) / 2.0);
            painter.line_segment(
                [egui::pos2(x0, y0), egui::pos2(x1, y1)],
                egui::Stroke::new(width, colour),
            );
        }
        // A filled dot at every vertex: a stroke has square ends, so without
        // these the curve reads as a chain of straight bits.
        for point in &curve {
            painter.circle_filled(
                egui::pos2(x_of(point.distance_m), y_of(point.elevation_m)),
                width / 2.0,
                grade_colour(point.gradient_pct),
            );
        }

        // Where the wheels are now, and where the hint's look-ahead ends.
        let now_x = x_of(position);
        painter.line_segment(
            [
                egui::pos2(now_x, rect.min.y + 2.0),
                egui::pos2(now_x, rect.max.y - 2.0),
            ],
            egui::Stroke::new(2.0, egui::Color32::WHITE),
        );
        // The stretch the hint compares against: a band rather than a line,
        // because that is what it averages over.
        let band_from = x_of(position + SHIFT_LOOKAHEAD_NEAR_M);
        let band_to = x_of(position + SHIFT_LOOKAHEAD_FAR_M);
        if band_to > band_from {
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(band_from, rect.min.y + 1.0),
                    egui::pos2(band_to, rect.max.y - 1.0),
                ),
                0.0,
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            );
        }
    }
    /// The one line a synthetic ride needs: there is no hardware at all, and the speed is the app's
    /// own (`--no-ble`, `--simulate`).
    ///
    /// The start-up checklist that used to sit here lives on the **home screen** now
    /// ([`crate::ui::connect`]): the connection is about the hardware, not about the ride, and it
    /// belongs where the ride is chosen — which is also the space this gives back to the ride view.
    fn simulation_ui(&self, ui: &mut egui::Ui, scale: f32) {
        let Some(speed) = self.sim_speed_kmh else {
            return;
        };
        ui.label(
            egui::RichText::new(format!(
                "SIMULATION - no Bluetooth, driving the route at {speed:.0} km/h"
            ))
            .size(17.0 * scale)
            .color(crate::ui::style::AMBER),
        );
    }

    /// The finish banner: the ride reached the end of the route.
    ///
    /// The moment itself, in the same shape as "READY - GO!" at the start, because
    /// this is the moment that answers it — a rider who has just spent half an hour
    /// on the bike looks up and has to see at a glance that the route is done. It
    /// stays up (space starts a new ride) instead of fading: unlike the start
    /// banner there is nothing to wait for after it. What he rode, where it was
    /// saved and how it compares are on the **end screen** that takes the map's
    /// place at the same moment, and in the terminal log.
    ///
    /// Text only, in ASCII: egui's default font set has no check mark and no
    /// arrows (pitfall no. 1 in the notes), and this line must never arrive as a
    /// row of boxes.
    fn finish_ui(&self, ui: &mut egui::Ui, scale: f32) {
        if self.engine.state() != RideState::Finished {
            return;
        }
        ui.label(
            egui::RichText::new("FINISHED")
                .size(46.0 * scale)
                .strong()
                .color(crate::ui::style::AMBER),
        );
        // The headline only: the numbers, the file and the comparison are on the end
        // screen that replaces the map in the same moment (and in the terminal log),
        // so a banner repeating them is noise on the rider's own screen. A save
        // failure is the exception - it has no other home.
        if self.finished.is_none() && self.save_failed {
            ui.label(
                egui::RichText::new("not saved - see the error below")
                    .size(15.0 * scale)
                    .color(egui::Color32::from_rgb(235, 110, 100)),
            );
        }
    }

    /// The end screen: what the ride came to, and what can be done with it.
    ///
    /// It takes the place of the map while it is up — the ride is over, so the
    /// map has nothing left to show — and it goes away with `space`, which starts
    /// the next ride. A **proper end screen, not a dialog**: the rider is still on
    /// the bike and reads this from the saddle, hence the same tile grid as the
    /// telemetry bar.
    fn end_screen(&mut self, ui: &mut egui::Ui) {
        let scale = self.config.ui.text_scale.clamp(0.6, 4.0);
        let units = Units::from_name(&self.config.ui.units);
        let na = "n/a".to_string();

        ui.add_space(26.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new("Ride finished")
                    .size(30.0 * scale)
                    .strong(),
            );
        });
        ui.add_space(20.0);

        let (duration, distance, ascent, samples) = match &self.finished {
            Some(finished) => (
                Units::format_duration(finished.meta.duration_s),
                units.format_distance(finished.meta.distance_m),
                units.format_elevation(finished.meta.summary.ascent_m),
                finished.meta.summary.samples,
            ),
            // The ride could not be written: the engine still knows how far it
            // got, and hiding that behind "n/a" would be worse.
            None => (
                Units::format_duration(self.engine.elapsed_s()),
                units.format_distance(self.engine.position_m()),
                na.clone(),
                0,
            ),
        };
        let summary = self
            .finished
            .as_ref()
            .map(|finished| &finished.meta.summary);
        let power = |value: Option<f64>, unit: &str| match value {
            Some(value) => format!("{value:.0} {unit}"),
            None => "n/a".to_string(),
        };
        let max_power = match summary.and_then(|s| s.max_power_w) {
            Some(max) => format!("{max} W"),
            None => na.clone(),
        };
        let max_hr = match summary.and_then(|s| s.max_heart_rate_bpm) {
            Some(max) => format!("{max} bpm"),
            None => na.clone(),
        };

        metrics_row(
            ui,
            scale,
            &[
                ("Time", duration, false),
                ("Distance", distance, false),
                ("Climbed", ascent, false),
                (
                    "Samples",
                    if samples > 0 {
                        samples.to_string()
                    } else {
                        na.clone()
                    },
                    false,
                ),
            ],
        );
        ui.add_space(16.0);
        metrics_row(
            ui,
            scale,
            &[
                (
                    "Avg power",
                    power(summary.and_then(|s| s.avg_power_w), "W"),
                    false,
                ),
                ("Max power", max_power, false),
                (
                    "Avg heart rate",
                    power(summary.and_then(|s| s.avg_heart_rate_bpm), "bpm"),
                    false,
                ),
                ("Max heart rate", max_hr, false),
            ],
        );

        // "Did I beat it?" — against the best ride from *before* this one, so a new
        // best does not compare against itself.
        if let Some(delta) = self.finish_vs_best {
            ui.add_space(18.0);
            let (text, colour) = if delta < -0.5 {
                (
                    format!(
                        "new best — {} faster than your previous best",
                        Units::format_duration(-delta)
                    ),
                    egui::Color32::from_rgb(120, 230, 140),
                )
            } else if delta > 0.5 {
                (
                    format!("{} vs your best", Units::format_delta(delta)),
                    egui::Color32::from_rgb(235, 140, 70),
                )
            } else {
                (
                    "dead level with your best".to_string(),
                    crate::ui::style::AMBER,
                )
            };
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(text)
                        .strong()
                        .size(22.0 * scale)
                        .color(colour),
                );
            });
        }

        ui.add_space(24.0);
        ui.separator();
        ui.add_space(14.0);
        let can_export = self.finished.is_some();
        ui.horizontal(|ui| {
            // The way on to the next ride on the **left**, and what is about *this* ride at the right
            // end ("‚Back to start page' nach links … ‚export ride' und ‚History' nach rechts"): a
            // finished ride is read first, then left behind.
            if crate::ui::style::shortcut(
                crate::ui::style::button_with_icon(
                    ui,
                    crate::ui::style::Variant::Outline,
                    crate::ui::icons::BACK,
                    "Back to the start page",
                    17.0 * scale,
                ),
                "b",
                scale,
            )
            .clicked()
            {
                self.leave_to_routes = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // In a right-to-left layout the first widget is the rightmost, so the pair goes in
                // backwards: the archive beside the ride's own file, the ride's own file first to the
                // left of it.
                if crate::ui::style::shortcut(
                    crate::ui::style::button_with_icon(
                        ui,
                        crate::ui::style::Variant::Secondary,
                        crate::ui::icons::HISTORY,
                        "History",
                        17.0 * scale,
                    ),
                    "h",
                    scale,
                )
                .clicked()
                {
                    self.toggle_history();
                }
                if crate::ui::style::button_enabled_with_icon(
                    ui,
                    can_export,
                    crate::ui::style::Variant::Primary,
                    crate::ui::icons::EXPORT,
                    "Export ride",
                    17.0 * scale,
                )
                .clicked()
                {
                    self.export_ride();
                }
            });
        });
        // Where it went, small, under the row it answers — the same place the home screen keeps its
        // status.
        if let Some(line) = &self.exported {
            crate::ui::style::status_line(ui, line, scale);
        }
    }

    /// Write what the rider tuned by feel back into the config file.
    ///
    /// Called when the ride is over (finished, left, or the window is closing). Only what
    /// they actually tuned: a ride that felt right with the config's own numbers leaves the
    /// file alone. A failure is said out loud — a value that silently did not stick would
    /// have the rider tuning the same thing again next time.
    fn save_tuned(&mut self) {
        let Some(pct) = self.tuned_surface_pct.take() else {
            return;
        };
        let kind = self.surface_kind.as_str();
        let crr = pct / 100.0;
        let path = self.config_path.clone();
        match Config::set_values(&path, &[("surface.crr", kind, Setting::Num(crr))]) {
            Ok(()) => self.note(format!(
                "saved: surface.crr.{kind} = {crr:.3} ({pct:+.1} % constant) in {}",
                path.display()
            )),
            Err(err) => self.note(format!("could not save the tuned surface: {err:#}")),
        }
    }

    /// Open the recorder for the ride that has just started.
    ///
    /// The journal goes to `<data_dir>/rides/` and is written while the ride
    /// runs, so the samples are on disk from the first second: a crash, a closed
    /// window or a route abandoned early must not cost the whole ride.
    fn start_recording(&mut self) {
        let dir = self.config.rides_dir();
        let meta = RideMeta::new(
            self.route_id.clone(),
            self.route_name.clone(),
            now_unix(),
            self.resistance.difficulty,
            self.config.record.record_gps,
            self.profile.total_distance_m,
            self.config.profile.bin_size_m,
        );
        // A ride the window **drove** is marked as one, and it is the same question as "is there a session
        // at all": with no trainer the numbers are the app's own (`--no-ble`, `--speed`, or a radio that
        // would not start), and such a ride never goes to Strava. Decided here, at the start, because that
        // is when the recording is opened and the session is what is known.
        let meta = if self.live() { meta } else { meta.simulated() };
        // …and the same moment decides whether this ride is a **workout**: the engine holds the `.erg` it is
        // riding, the list has to be able to say so afterwards, and the ride's own sidecar keeps the
        // prescription itself — so the row still knows what this ride was ridden to when the `.erg` has been
        // edited or deleted (see `RideMeta::prescription`).
        let meta = match self.engine.erg() {
            Some(workout) => meta.workout().prescription(Some(workout)),
            None => meta,
        };
        match Recorder::create(&dir, meta, self.config.profile.bin_size_m) {
            Ok(recorder) => {
                self.note(format!(
                    "recording to {}",
                    recorder.journal_path().display()
                ));
                self.recorder = Some(recorder);
            }
            Err(err) => {
                // A ride without a file beats no ride: say it once and keep
                // riding rather than retrying on every frame.
                self.record_failed = true;
                let text = format!("this ride cannot be recorded: {err:#}");
                self.note(format!("error: {text}"));
                self.last_error = Some(text);
            }
        }
    }

    /// Write the ride out — the TCX next to its journal, plus the sidecar with
    /// the route id and the distance-bin splits.
    fn finish_recording(&mut self) {
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        let journal = recorder.journal_path().to_path_buf();
        match recorder.finalize() {
            Ok(done) => {
                let units = Units::from_name(&self.config.ui.units);
                // The count is the **summary's**, not the journal's line count: a
                // paused minute at the start writes a line every second, and
                // "1270 samples in 20:00" was the log contradicting itself.
                self.note(format!(
                    "ride written: {} ({} samples, {} in {})",
                    done.tcx.display(),
                    done.meta.summary.samples,
                    units.format_distance(done.meta.distance_m),
                    Units::format_duration(done.meta.duration_s)
                ));
                let summary = summary_line(units, &done.meta.summary);
                if !summary.is_empty() {
                    self.note(summary);
                }
                self.dialog = Some((
                    Dialog::notice("Ride saved", format!("{}", done.tcx.display())),
                    Ask::Nothing,
                ));
                self.finished = Some(done);
                // A ride that just became the best is the new reference.
                self.refresh_reference();
            }
            Err(err) => {
                let text = format!(
                    "cannot write the ride: {err:#} (the journal is kept: {})",
                    journal.display()
                );
                self.note(format!("error: {text}"));
                self.dialog = Some((
                    Dialog::notice("Ride not written", text.clone()),
                    Ask::Nothing,
                ));
                self.last_error = Some(text);
                self.save_failed = true;
            }
        }
    }

    /// Copy the finished ride (TCX + sidecar) into the export directory —
    /// `[paths] export_dir`, else `<data_dir>/exports`.
    ///
    /// The knob a rider presses to hand the file to another program. It stays a
    /// copy: the ride in `rides/` is the history.
    fn export_ride(&mut self) {
        // The click itself gets a line: a click that arrives and does nothing and
        // a click that never arrived look identical afterwards, and one of them
        // is a fault in the UI while the other is the rider's aim.
        self.note("export requested".into());
        let Some(finished) = self.finished.clone() else {
            return;
        };
        let dir = self.config.export_dir();
        match crate::record::export(&finished, &dir) {
            Ok(written) => {
                let paths = written
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.note(format!("exported: {paths}"));
                self.exported = Some(format!("exported to {}", dir.display()));
            }
            Err(err) => {
                let text = format!("the export failed: {err:#}");
                self.note(format!("error: {text}"));
                self.last_error = Some(text);
                self.exported = Some("the export failed - see the error above".into());
            }
        }
    }

    /// Reload the reference ride for this route — the fastest complete ride in the
    /// archive. Called at start-up and again whenever a ride is written, so a new
    /// best becomes the reference immediately.
    fn refresh_reference(&mut self) {
        let dir = self.config.rides_dir();
        self.reference = match crate::history::list_rides(&dir) {
            Ok(history) => crate::compare::RouteReference::fastest(
                &history.rides,
                &self.route_id,
                self.profile.total_distance_m,
            ),
            Err(err) => {
                self.note(format!("no reference ride ({err:#})"));
                None
            }
        };
        if let Some(reference) = &self.reference {
            self.note(format!(
                "reference: your best ride on this route, {}",
                Units::format_duration(reference.duration_s)
            ));
        }
    }

    /// Show or hide the ride list.
    ///
    /// Read fresh on every open, never cached: a ride that was finished a moment
    /// ago is in the directory, and a stale list is the one thing this screen must
    /// not be.
    fn toggle_history(&mut self) {
        if self.history_open {
            self.history_open = false;
            return;
        }
        self.history_open = true;
        let dir = self.config.rides_dir();
        self.history.load(&self.config, &dir, &self.profiles);
        match self.history.failed().map(str::to_string) {
            Some(err) => {
                let text = format!("cannot read the history: {err}");
                self.note(format!("error: {text}"));
                self.last_error = Some(text);
            }
            None => {
                let broken = self.history.unreadable();
                self.note(format!(
                    "history: {} ride(s) in {}{}",
                    self.history.rides(),
                    dir.display(),
                    if broken > 0 {
                        format!(", {broken} unreadable")
                    } else {
                        String::new()
                    }
                ));
            }
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let mut shift: Option<i32> = None;
        let mut tune: Option<f64> = None;
        let mut rescan = false;
        let mut scale_by: Option<f32> = None;
        let mut toggle_history = false;
        let mut cycle_view = false;
        let mut to_arcade = false;
        let mut toggle_overlay = false;
        let mut end_ride = false;
        // The remote's keys do not come through egui: they arrive on their own thread, and this
        // frame drains whatever it caught.
        let remote_shift = self
            .remote
            .as_mut()
            .and_then(crate::input::Remote::direction);
        ctx.input(|input| {
            if input.key_pressed(egui::Key::Space) {
                match self.engine.state() {
                    RideState::Running => self.engine.pause(),
                    RideState::Paused => self.engine.resume(),
                    _ => {
                        // A new ride, not a resume: from the end of the route
                        // resuming is over before it began (the map flashes up
                        // and is gone again), so the engine gets a real reset.
                        self.engine.restart();
                        // The sun is pinned to the heading a ride began on, and this is a new ride.
                        self.arcade_sun_deg = None;
                        // A finished ride leaves its banner up; a new one takes
                        // it down (and gets a fresh log line at its own end) and
                        // starts a new ride file.
                        self.finish_noted = false;
                        self.finished = None;
                        self.finish_vs_best = None;
                        self.save_failed = false;
                        self.exported = None;
                        self.record_failed = false;
                    }
                }
            }
            if input.key_pressed(egui::Key::F) {
                self.fit_pending = true;
                self.leave_nav();
            }
            if input.key_pressed(egui::Key::N) {
                self.nav_enabled = !self.nav_enabled;
            }
            if input.key_pressed(egui::Key::R) {
                self.tiles.retry_failed();
            }
            if input.key_pressed(egui::Key::S) {
                rescan = true;
            }
            // The ride list: `h` (like "history"), and Escape gets out of it —
            // a screen the rider opened by accident must always have a way back.
            if input.key_pressed(egui::Key::H)
                || (self.history_open && input.key_pressed(egui::Key::Escape))
            {
                toggle_history = true;
            }
            // `b` on the end screen: back to the route list. Only when the ride is
            // over — a key that threw away a ride in progress would be a trap, and
            // there is nothing to go back for while it is still running.
            if input.key_pressed(egui::Key::B) && self.engine.state() == RideState::Finished {
                self.leave_to_routes = true;
            }
            // Magnify the whole map, so it stays readable from the saddle — no
            // zoom, so the tiles (and what the map shows) stay the same. `.` and
            // `,` are unshifted on a German keyboard; `[`/`]` need AltGr there,
            // which is why they are only a fallback.
            if input.key_pressed(egui::Key::Period) || input.key_pressed(egui::Key::CloseBracket) {
                scale_by = Some(MAP_SCALE_STEP);
            }
            if input.key_pressed(egui::Key::Comma) || input.key_pressed(egui::Key::OpenBracket) {
                scale_by = Some(1.0 / MAP_SCALE_STEP);
            }
            if input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals) {
                shift = Some(1);
            }
            if input.key_pressed(egui::Key::Minus) {
                shift = Some(-1);
            }
            // `d`/`D`: the resistance in steps of 0.1 %, the knob for "this feels wrong"
            // while riding. Shift makes it harder. One dial, and it moves the *constant*
            // term — so it works on a flat route, where the difficulty multiplier does
            // nothing at all.
            if input.key_pressed(egui::Key::D) {
                tune = Some(if input.modifiers.shift { 0.1 } else { -0.1 });
            }
            // `v`: the next view. One key for the whole set, because there will be more than three and a
            // key per view is a keyboard nobody can remember. `a` still goes straight to the arcade view,
            // which is the one a rider reaches for mid-climb.
            if input.key_pressed(egui::Key::V) {
                cycle_view = true;
            }
            if input.key_pressed(egui::Key::A) {
                to_arcade = true;
            }
            // `t`: the compact HUD and back. The key exists as well as the HUD's own
            // button, because with `overlay_passthrough` the button is past the mouse.
            if input.key_pressed(egui::Key::T) {
                toggle_overlay = true;
            }
            // `e`: end the ride where it is. A rider who has had enough, or whose session is over,
            // gets the same end as the finish line does — the engine's own finish, so the ride is
            // written out, the summary is computed and the end screen comes up.
            if input.key_pressed(egui::Key::E) {
                end_ride = true;
            }
        });
        if end_ride && matches!(self.engine.state(), RideState::Running | RideState::Paused) {
            self.engine.finish();
            self.note("ride ended by hand - the end screen says what was ridden".into());
        }
        if cycle_view {
            let next = self
                .view
                .next(!self.profile_ride, self.engine.erg().is_some());
            if next == self.view {
                // A workout is drawn as the graph and has no other view, so there is nothing to cycle to.
                // Said rather than swallowed: a key that does nothing looks broken. The rider's *stored*
                // choice is not touched either — the next route gets the view he picked for it.
                self.note(
                    "a workout is drawn as the graph - it has no road for the other views".into(),
                );
            } else {
                self.set_view(next);
            }
        }
        if to_arcade {
            if self.engine.erg().is_some() {
                self.note("a workout is drawn as the graph - it has no road for the arcade".into());
            } else {
                self.set_view(View::Arcade);
            }
        }
        if toggle_overlay {
            self.set_overlay(ctx, !self.overlay);
        }
        if let Some(step) = tune
            && let Some(tuned) = tuned_resistance(self.resistance, step)
        {
            if self.engine.erg().is_some() {
                // The constant is a slope, and a workout asks the trainer for a power instead: turning it
                // would change nothing the rider could feel. Said once, in the note below, rather than
                // silently swallowed.
                self.note(
                    "the surface is not sent on a workout - its trainer is asked for a power"
                        .into(),
                );
            } else {
                self.resistance = tuned;
                self.engine.set_resistance(tuned);
                self.tuned_surface_pct = Some(tuned.surface_pct);
                self.note(format!(
                    "surface {:+.1} % constant (d/D to tune; saved to the config when the ride ends)",
                    tuned.surface_pct
                ));
            }
        }
        if let Some(factor) = scale_by {
            let scale = (self.map.scale * factor).clamp(map::MIN_SCALE, map::MAX_SCALE);
            self.map.scale = scale;
            self.note(format!("map scale {scale:.2}x (press f to fit)"));
        }
        if toggle_history {
            self.toggle_history();
        }
        if rescan {
            // The pucks only advertise once they are tapped, so a rescan is the
            // way to pick them up without restarting the app.
            if let Some(session) = self.session.as_mut() {
                session.rescan();
            }
            self.note("rescanning — tap both pucks now".into());
        }
        // The keyboard and the remote are the same request; only the log line says which one
        // asked, because "the gear changed and I do not know why" is the report this prevents.
        let from_remote = remote_shift.is_some();
        if let Some(direction) = shift.or(remote_shift) {
            let source = if from_remote { "remote" } else { "keyboard" };
            match self.session.as_mut() {
                Some(session) => {
                    if let Some(SessionEvent::Shift { gear, harder, .. }) =
                        session.step_gear(direction)
                    {
                        self.note(format!(
                            "gear {gear}/24 ({})  <- {source}",
                            if harder { "harder" } else { "easier" }
                        ));
                        self.apply_gear_resistance();
                    }
                }
                // Held back rather than silently dropped: without a session there is no gear to
                // change, and a key that does nothing has to say so. A remote whose keys are
                // never mentioned in the log is indistinguishable from one that never sent any —
                // and `--no-ble` is exactly the run in which that difference is the whole test.
                None => self.note(format!(
                    "{source} key seen, but no trainer session - nothing to shift"
                )),
            }
        }
    }
}

impl RustbikeApp {
    /// Send the gear as resistance — the only way a shift can be felt on this trainer.
    ///
    /// **The KICKR CORE 2 does not apply the gear ratios this app sends.** Measured 2026-10-31 from
    /// the recorded rides: metres per crank turn stayed at ~7.1 m while the app's gear went 10 → 18,
    /// in rides with the Click pucks as well as with a handlebar remote (the old "the shifting is
    /// proven" reading was circular — 7.1 m *is* the trainer's constant, and it was read as the gear
    /// the app happened to be in). What the trainer does obey is the slope, verified over whole rides,
    /// so a gear is sent as a constant extra gradient here. That is the same route the third-party
    /// apps take ("shifts the gears and sets the trainer's resistance for each one"), and it is what
    /// makes a shift audible in the legs instead of only in the log.
    ///
    /// The gear the ride started in is neutral, so nothing changes until the rider shifts.
    fn apply_gear_resistance(&mut self) {
        let gear = self
            .session
            .as_ref()
            .map_or(self.gear_neutral, |session| session.gear());
        let step = self.config.shifting.gear_resistance_pct;
        let Some(resistance) = with_gear(self.resistance, gear, self.gear_neutral, step) else {
            return;
        };
        self.resistance = resistance;
        self.engine.set_resistance(self.resistance);
        // Said out loud every time: this is the number the rider actually feels, and it is the only
        // place the two halves can be seen together (which gear, and what it was sent as).
        self.note(format!(
            "gear {gear}/24 is {:+.1} % of gradient ({step:.2} % per gear; gear {}/24 is neutral)",
            self.resistance.gear_pct, self.gear_neutral
        ));
    }

    /// Enter or leave the compact HUD.
    ///
    /// Logged, because that is where the window's internals live — and the log line is the
    /// only place that can say what the desktop has to do about it (`winit`'s Wayland
    /// window level is an empty body, so "above other windows" is a window rule matched by
    /// the title).
    fn set_overlay(&mut self, ctx: &egui::Context, on: bool) {
        if self.overlay == on {
            return;
        }
        // A box is never answered in the HUD — it is small, borderless, and with `overlay_passthrough` it
        // does not take the mouse at all, so a question asked there could neither be read nor clicked. The
        // rule holds in both directions: `screens` gives the window back when a box goes up in the HUD, and
        // the HUD is not entered while one is up.
        if on && self.dialog.is_some() {
            self.note(
                "overlay: not the HUD - a box is up, and a box is not answered in the HUD".into(),
            );
            return;
        }
        if !on {
            // Leaving: keep the size the rider gave the HUD, then give the window back the size it
            // had before the HUD took it.
            self.save_overlay_size();
        }
        self.overlay = on;
        if on {
            // A fresh session in the HUD: whatever size was detected last time belongs to the
            // config now, not to this one.
            self.overlay_size = None;
        }
        self.sync_window(ctx);
        if on {
            self.note(format!(
                "overlay: compact HUD on, {}x{} - resize the window as you like (it is remembered), the title is \"{WINDOW_TITLE_OVERLAY}\" so a window rule can keep it above other windows, and t or the button goes back to the full view",
                self.config.ui.overlay_width, self.config.ui.overlay_height
            ));
        } else {
            let was = Self::window_size_now(ctx)
                .map(|size| format!("{:.0}x{:.0}", size.x, size.y))
                .unwrap_or_else(|| "?".to_owned());
            let wants = self
                .window_size
                .map(|size| format!("{:.0}x{:.0}", size.x, size.y))
                .unwrap_or_else(|| "?".to_owned());
            self.note(format!(
                "overlay: full view - the window was {was}, the mode wants {wants}"
            ));
        }
    }

    /// Put the window into the mode the ride is in.
    ///
    /// The window is created transparency-capable once ([`crate::main`]), so only what the
    /// rider sees changes here: the size, the decorations, the level and the title. On
    /// Wayland the level is a no-op in `winit` and the decorations are the compositor's
    /// business — the README says which of the two the rider has to set up.
    /// The smallest the window may be in the mode it is in: the full view is not allowed to be small,
    /// the HUD has to be allowed to be.
    fn mode_min_size(&self) -> egui::Vec2 {
        if self.overlay {
            egui::vec2(crate::ui::overlay::MIN_W, crate::ui::overlay::MIN_H)
        } else {
            MIN_WINDOW
        }
    }

    /// The size of the window egui is drawing into, in points.
    ///
    /// Deliberately **not** `ViewportInfo::inner_rect`: that is what the compositor reports and eframe
    /// leaves it empty on Wayland — the rider's log said exactly that, `the window was ?`, so the app
    /// never learned his size and invented 1920x1080 on the way out of the HUD. The area egui draws
    /// into is always there, and `ViewportCommand::InnerSize` takes the same unit.
    fn window_size_now(ctx: &egui::Context) -> Option<egui::Vec2> {
        let size = ctx.input(|input| input.viewport_rect().size());
        (size.x > 1.0 && size.y > 1.0).then_some(size)
    }

    /// What the compositor reports about the window: maximized and fullscreen.
    ///
    /// Not a guess and not a flag of our own: `egui-winit` fills both from the window's own report on every
    /// platform-output pass, and on Wayland `winit` takes them from the compositor's last `xdg_toplevel`
    /// configure — `is_maximized` *and* `fullscreen` are read from that same configure, so a **fullscreen the
    /// rider made in the desktop is readable** (and only that makes it possible to give it back). They have to
    /// be the compositor's state, because these are the states a size request cannot win against.
    ///
    /// Both are `Option<bool>`: a backend that does not report one leaves it `None`, which reads as "not in
    /// that state" — the safe reading, since it only stops the app from asking.
    fn window_state_now(ctx: &egui::Context) -> (bool, bool) {
        ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.maximized.unwrap_or(false),
                viewport.fullscreen.unwrap_or(false),
            )
        })
    }

    /// The state the mode wants: neither maximized nor fullscreen in the HUD (it cannot be small otherwise),
    /// and whatever the rider had in the full view.
    fn window_state_wanted(&self) -> (bool, bool) {
        if self.overlay {
            (false, false)
        } else {
            (self.full_maximized, self.full_fullscreen)
        }
    }

    /// Ask for whichever half of the state is not the mode's own. Both are requests, and the retry loop
    /// repeats them for the same reason it repeats the size.
    fn ask_window_state(&self, ctx: &egui::Context) {
        let (wants_maximized, wants_fullscreen) = self.window_state_wanted();
        let (maximized, fullscreen) = Self::window_state_now(ctx);
        if maximized != wants_maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(wants_maximized));
        }
        if fullscreen != wants_fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(wants_fullscreen));
        }
    }

    fn sync_window(&mut self, ctx: &egui::Context) {
        if self.window_mode == Some(self.overlay) {
            return;
        }
        // The first call is not a switch: `main` created the window in the mode this ride starts in
        // (`--overlay` included), so there is no size to change — and without this the app would ask
        // for a size it invented (1920x1080) at the start of every ride.
        if self.window_mode.is_none() {
            self.window_mode = Some(self.overlay);
            return;
        }
        let overlay = self.overlay;
        let size = if overlay {
            // Remember what to come back to: the rider's own window size, not a default — and whether he
            // had it maximized, because that is the state the HUD has to leave before it can be small.
            self.full_size = Self::window_size_now(ctx).or(self.full_size);
            let (maximized, fullscreen) = Self::window_state_now(ctx);
            self.full_maximized = maximized;
            self.full_fullscreen = fullscreen;
            Some(egui::vec2(
                self.config.ui.overlay_width.max(crate::ui::overlay::MIN_W),
                self.config.ui.overlay_height.max(crate::ui::overlay::MIN_H),
            ))
        } else {
            // The size the rider had before the HUD. If it is not known, nothing is asked for — the
            // window is already his, and a made-up size is a resize he did not ask for.
            self.full_size
        };
        // The minimum has to travel with the mode: the full view is not allowed to be small, the
        // HUD has to be allowed to be — and the minimum applies to the window, so it has to be
        // lowered *before* the size is asked for. The ceiling goes with it: whatever a trip into the
        // HUD left behind must not keep the window small after the switch back.
        self.release_window_constraints(ctx);
        // A maximized window cannot be resized by asking: the maximized state wins and the compositor
        // ignores the size, so the mode that needs a *smaller* window has to leave the state first. The
        // report was exactly that — "wenn ich mein hauptfenster in den Full-Screen mode bringe ... und dann
        // in den HUD mit 't' wechsle, wird diese Größe auch für das HUD verwendet" — and the way back asks
        // for the state the rider had, so a HUD trip does not cost him his window.
        if overlay {
            // Both states are left, **unconditionally**: a window the desktop holds at the size of the work
            // area (or of the whole screen) cannot become a HUD, and a client size request does not move it.
            // Asking to leave a state the window is not in costs nothing, and a stale report is exactly the
            // case where being polite first would leave the rider with a HUD across the whole screen.
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        } else {
            self.ask_window_state(ctx);
        }
        // The size itself is asked for by [`Self::nudge_window_size`], which repeats it and constrains it;
        // asking here as well sent the same `InnerSize` twice in the switch frame, and a compositor that
        // applies a size again is free to re-decide the window's place with it. Only the floor belongs to
        // the switch (`release_window_constraints` above), because it has to be down *before* the size.
        if !overlay && !self.full_maximized && !self.full_fullscreen {
            // And where the full view should sit: a fixed corner, so a window manager that lets the window
            // drift with every switch cannot walk it out of the work area over a few of them. Only when no
            // state of the desktop's owns the geometry — a fullscreen window has no place of its own, and
            // asking for one next to a state request is one more thing in the same batch.
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(FULL_VIEW_CORNER));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!overlay));
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if overlay {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(
            if overlay {
                WINDOW_TITLE_OVERLAY
            } else {
                WINDOW_TITLE
            }
            .to_owned(),
        ));
        ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(
            overlay && self.overlay_passthrough,
        ));
        self.window_mode = Some(overlay);
        self.window_size = size;
        self.window_settle = SETTLE_FRAMES;
    }

    /// Follow the HUD's window: the rider resizes it (the compositor does that, not the app), and
    /// the size they leave it at has to reach the config so the next overlay opens the same way.
    ///
    /// What is *ours* is [`Self::window_size`]; a size that differs from it, and that has stopped
    /// moving, is theirs. Both halves matter: right after a mode change the window still carries
    /// the other mode's size for a frame or two, and a size caught mid-drag is not a decision.
    ///
    /// One request is not enough on Wayland: a compositor can drop or clamp a resize request — KWin
    /// does it for a window the rider has just resized by hand — and then leaving the HUD leaves the
    /// rider in the HUD's window and he has to fix it himself ("muss ich in KDE mein Fenster wieder
    /// vergrößern, da dies die HUD-Größe behalten hat"). So the app repeats its request for a few
    /// frames — in **both** directions: the same report exists the other way round ("wenn ich das
    /// programm im normal-modus starte und anschluesslich 't' druecke bleibt die Fenstergroesse so,
    /// wie das normal-fenster"), and a request is a hint that may be held back whichever way it goes.
    /// The rider cannot have resized the window inside those frames, so a size that is still off is
    /// ours to keep asking for, not his to keep.
    fn nudge_window_size(&mut self, ctx: &egui::Context) {
        if self.window_settle == 0 {
            return;
        }
        self.window_settle -= 1;
        // The state is asked for on its own, **not** tied to the size — a compositor can take the size and
        // keep the state, and then the window is small, not where the mode wants it, unmovable (a maximized
        // window does not answer a move hand-over), and it walks a little with every switch. Tied to the size,
        // the request would stop the moment the numbers happened to fit, which is exactly that window. Both
        // halves count: maximized *and* fullscreen are states a size request cannot win against.
        self.ask_window_state(ctx);
        let (maximized, fullscreen) = Self::window_state_now(ctx);
        let (wants_maximized, wants_fullscreen) = self.window_state_wanted();
        let Some(asked) = self.window_size else {
            return;
        };
        let Some(current) = Self::window_size_now(ctx) else {
            return;
        };
        // Where the mode wants it: let go of both constraints and give the mode's own floor back, so
        // the rider can size the window himself again. The state belongs to it: a window in the wrong state
        // is not the window the mode asked for, even when its numbers happen to fit — and when a state of the
        // desktop's *owns* the geometry (maximized, fullscreen), the size is the desktop's too, so the numbers
        // the app remembers are not what it should look at.
        let size_is_up = (current.x - asked.x).abs() <= 2.0 && (current.y - asked.y).abs() <= 2.0;
        let state_is_up = maximized == wants_maximized && fullscreen == wants_fullscreen;
        if state_is_up && (wants_maximized || wants_fullscreen || size_is_up) {
            self.note(format!(
                "window: {:.0}x{:.0}{}{}, what the mode asked for is up",
                current.x,
                current.y,
                if maximized { ", maximized" } else { "" },
                if fullscreen { ", fullscreen" } else { "" }
            ));
            self.release_window_constraints(ctx);
            self.window_settle = 0;
            return;
        }
        // Not there yet — so ask, and **constrain**. A size request is only a hint: KWin holds it back
        // for a window the rider has just resized by hand and applies it the next time *he* touches the
        // window ("das Fenster bleibt klein, bis ich an der Fenstergröße ein paar Pixel ziehe, dann
        // springt es auf die ca. 1590x688"). A minimum or a maximum is not a hint but a constraint — the
        // window would be invalid outside it — so the compositor has to enforce it. Which of the two it
        // is follows from the direction: a mode that needs a *bigger* window is enforced by a minimum,
        // one that needs a *smaller* window by a maximum.
        //
        // Only what is not already up is asked for. A size that fits is not repeated, because a compositor
        // that applies a size again is free to decide *where* the window goes with it — KWin keeps a window
        // it resizes inside the work area, and a window near an edge walks a little with every re-application
        // ("das HUD wandert wieder beim wechseln"). The **state** above is asked for on its own and is not
        // part of this, so a window that is the right size but in the wrong state is not resized for it.
        // **Never together with a state of the desktop's own.** A client size request on a maximized or
        // fullscreen window is what takes it *out* of that state, so asking for both in one batch means our own
        // size request undoes the state we asked for in the same breath — which is why the rider needed several
        // switches to get his fullscreen window back, and why every switch walked the window a little: the
        // desktop entered the state, our size pulled it out, and it restored a geometry on the way. The state is
        // the request; the size is not.
        if !wants_maximized
            && !wants_fullscreen
            && ((current.x - asked.x).abs() > 2.0 || (current.y - asked.y).abs() > 2.0)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(asked));
            if current.x < asked.x - 1.0 || current.y < asked.y - 1.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(asked));
            }
            if current.x > asked.x + 1.0 || current.y > asked.y + 1.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(asked));
            }
        }
        // And the countdown running out is the second way out: a maximum may not outlive it. A minimum
        // left behind costs the rider nothing he had (the mode's floor was below it anyway), but a
        // maximum left behind would take his freedom to make the window bigger again.
        if self.window_settle == 0 {
            // Out of frames and still not there: say so, instead of leaving the rider with a window he did
            // not ask for and no reason why. A window the compositor holds — tiled, or maximized in a state
            // `winit` cannot see — can only be released by the rider himself.
            if (!wants_maximized
                && !wants_fullscreen
                && ((current.x - asked.x).abs() > 8.0 || (current.y - asked.y).abs() > 8.0))
                || !state_is_up
            {
                let state = |maximized: bool, fullscreen: bool| {
                    format!(
                        "{}{}",
                        if maximized { ", maximized" } else { "" },
                        if fullscreen { ", fullscreen" } else { "" }
                    )
                };
                self.note(format!(
                    "window: the window manager kept it at {:.0}x{:.0}{}, the {} mode wants {:.0}x{:.0}{} - a tiled window, or one it holds at that size or state, has to be released by hand",
                    current.x,
                    current.y,
                    state(maximized, fullscreen),
                    if self.overlay { "HUD" } else { "full view" },
                    asked.x,
                    asked.y,
                    state(wants_maximized, wants_fullscreen)
                ));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(egui::Vec2::INFINITY));
        }
    }

    /// Let go of what a mode switch put on the window's size: the mode's own floor stays, but no
    /// ceiling — a maximum left over from a trip into the HUD would keep the window small for good.
    fn release_window_constraints(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(self.mode_min_size()));
        ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(egui::Vec2::INFINITY));
    }

    fn track_window_size(&mut self, ctx: &egui::Context) {
        if !self.overlay {
            // In the full view the rider's own size is what to remember, so the next trip into the HUD
            // comes back to it — but not while the window is still settling after a switch, or the
            // HUD's size would be remembered as the rider's.
            if self.window_settle == 0
                && self.window_mode == Some(false)
                && let Some(current) = Self::window_size_now(ctx)
            {
                self.full_size = Some(current);
            }
            return;
        }
        if self.window_settle > 0 {
            // Still asking for the mode's own size ([`Self::nudge_window_size`] counts this down).
            return;
        }
        let Some(current) = Self::window_size_now(ctx) else {
            return;
        };
        let last_frame = self.last_size;
        self.last_size = Some(current);
        let Some(asked) = self.window_size else {
            return;
        };
        if crate::ui::overlay::rider_resized(current, asked, last_frame) {
            // …unless it is still the size the rider came *from*. That is the mode's own size never
            // having landed, not a HUD the rider sized: remembering it would open the next HUD as the
            // full window and write that into the config on the way out.
            if self
                .full_size
                .is_none_or(|full| (current - full).length() > 2.0)
            {
                self.overlay_size = Some(current);
                self.window_size = Some(current);
            }
        }
    }

    /// Show the ride in another view, and keep the choice: `v` and `a` are the rider saying what he wants to
    /// look at, and a choice made mid-climb should still be there on the next ride.
    ///
    /// Written straight away, like the HUD's size, and only the one key: a hand-edited file keeps its
    /// comments and its order.
    fn set_view(&mut self, view: View) {
        if self.view == view {
            return;
        }
        self.view = view;
        self.config.ui.view = view;
        self.note(format!("view: {}", view.label()));
        let path = self.config_path.clone();
        let values = [("ui", "view", Setting::Text(view.as_str().to_string()))];
        match Config::set_values(&path, &values) {
            Ok(()) => self.note(format!(
                "saved: view {} in {}",
                view.as_str(),
                path.display()
            )),
            Err(err) => self.note(format!("could not save the view: {err:#}")),
        }
    }

    /// Put the HUD's size where the rider left it into the config — the same rule as the tuned
    /// resistance: only when something actually changed, and only in place, so the template's
    /// comments survive.
    fn save_overlay_size(&mut self) {
        let Some(size) = self.overlay_size.take() else {
            return;
        };
        let width = size.x.clamp(crate::ui::overlay::MIN_W, 4096.0);
        let height = size.y.clamp(crate::ui::overlay::MIN_H, 4096.0);
        if (width - self.config.ui.overlay_width).abs() < 1.0
            && (height - self.config.ui.overlay_height).abs() < 1.0
        {
            return;
        }
        self.config.ui.overlay_width = width;
        self.config.ui.overlay_height = height;
        let path = self.config_path.clone();
        let values = [
            ("ui", "overlay_width", Setting::Num(width as f64)),
            ("ui", "overlay_height", Setting::Num(height as f64)),
        ];
        match Config::set_values(&path, &values) {
            Ok(()) => self.note(format!(
                "saved: the HUD's size {width:.0}x{height:.0} in {}",
                path.display()
            )),
            Err(err) => self.note(format!("could not save the HUD's size: {err:#}")),
        }
    }

    /// The compact HUD and nothing else: no map, no profile, no tile requests. The ride
    /// (and its recording) runs on, and the button in its corner is the way back to the
    /// full view.
    fn hud(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let inputs = self.ride_inputs();
        let hud = crate::ui::overlay::Hud {
            state: self.engine.state(),
            gear: self.session.as_ref().map(|session| session.gear()),
            metres_per_turn: self.current_metres_per_turn(),
            speed_kmh: self.engine.speed_kmh(),
            power_w: inputs.power_w.map(|w| w as u32),
            cadence_rpm: inputs.cadence_rpm.map(|c| c as u32),
            heart_rate_bpm: inputs.heart_rate_bpm.map(|h| h as u32),
            elapsed_s: self.engine.elapsed_s(),
            distance_m: self.engine.position_m(),
            units: Units::from_name(&self.config.ui.units),
        };
        // The progress line under the numbers: the same profile strip the ride view's own panel draws, in the
        // same view (a file is a place, a session is its stretches) — so "how much is left of this climb" is
        // answered in the HUD exactly as it is in the full view, only smaller. A workout ride answers the
        // question it has instead: what the session prescribes, and how the rider is holding it.
        let strip = match self.workout_strip() {
            Some(workout) => crate::ui::overlay::ProgressStrip::Workout(workout),
            None => crate::ui::overlay::ProgressStrip::Route(crate::ui::overlay::ProfileStrip {
                profile: &self.profile,
                steep_max_pct: self.config.profile.steep_max_pct,
                marks: self.profile_marks(),
                view: if self.profile_ride {
                    profile_view::View::Gradient
                } else {
                    profile_view::View::Elevation
                },
            }),
        };
        if crate::ui::overlay::show(ui, &hud, Some(&strip)) {
            self.set_overlay(&ctx, false);
        }
    }
}

impl eframe::App for RustbikeApp {
    /// Called once on shutdown: a ride that is still open (the route never
    /// ended, `space` was never pressed) is written out now — leaving only the
    /// journal behind would mean a file nobody reads back.
    fn on_exit(&mut self) {
        self.finish_recording();
        self.save_tuned();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl RustbikeApp {
    /// One frame of the ride view.
    ///
    /// Split off the trait method because `eframe::Frame` cannot be built outside eframe, and the part
    /// worth testing — the panel layout — needs no window at all: a test hands in a `screen_rect` and
    /// gets the same layout the rider sees.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        // A box over the ride answers its own keys, taken out of the input before the ride reads them: the
        // rider's hands stay free either way, but `escape` should not both dismiss the box and close the
        // ride list behind it.
        let answered = self
            .dialog
            .as_ref()
            .map(|(dialog, _)| dialog.keys(&ctx))
            .unwrap_or(DialogAction::None);

        self.screens(ui);
        // The HUD never answers a box: a box raised while the mode is on has already handed the window back
        // in `screens`, and waiting one frame keeps the box out of the small window it was raised in.
        if !self.overlay {
            self.answer_dialog(&ctx, answered);
        }
    }

    /// The two things a box can be answered with, in the order the frame needs them: what the keys said
    /// before the ride was drawn, and what the mouse said inside the box.
    fn answer_dialog(&mut self, ctx: &egui::Context, from_keys: DialogAction) {
        let scale = self.config.ui.text_scale.clamp(0.6, 4.0);
        let mut answer = from_keys;
        if let Some((dialog, _)) = &mut self.dialog
            && answer == DialogAction::None
        {
            answer = dialog.show(ctx, scale);
        }
        if answer == DialogAction::None {
            return;
        }
        // Taken out first, so that what the answer does can raise the next box (the ride is written, and
        // says where) without it being cleared a line later.
        let Some((_, ask)) = self.dialog.take() else {
            return;
        };
        match (answer, ask) {
            (DialogAction::Yes, Ask::Save) => self.finish_recording(),
            (DialogAction::No, Ask::Save) => {
                // Not kept. The recorder goes without being finalized: no TCX, no sidecar, and what is left
                // of the ride is the journal that was written as it happened.
                self.recorder = None;
                self.note("ride not saved - the journal is kept".to_string());
            }
            _ => {}
        }
    }

    /// The panels of the ride view: the map (or the list, or the end screen) and the three strips around it.
    fn screens(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        self.poll_session();
        self.advance(&ctx);
        self.handle_keys(&ctx);
        self.nudge_window_size(&ctx);
        self.sync_window(&ctx);
        self.track_window_size(&ctx);

        // A box that went up while the HUD was on gets the window back before it is drawn. The case that
        // happens by itself is the ride ending — the finish asks whether the ride is kept — and it is the
        // report: "wenn die Fahrt im HUD-View beendet wird, muss in den Fenstermodus zurückgesprungen werden,
        // damit man den Dialog bedienen kann". So the switch is made here and the frame is left without
        // drawing the HUD; the box is drawn in the next frame, in the window that is on its way back.
        if self.overlay && self.dialog.is_some() {
            self.set_overlay(&ctx, false);
            self.note("overlay: the HUD gave the window back - a box is up".into());
            return;
        }

        // The compact HUD is the whole window while it is up: the point of the mode is a few
        // numbers over something else, and the map's tiles have no business being fetched
        // for a window this size.
        if self.overlay {
            self.hud(ui);
            return;
        }

        egui::Panel::top("telemetry").show(ui, |ui| self.telemetry_bar(ui));

        // The side column is added before the profile panel, so the profile
        // spans the width left of it — as in the canvas mock-up.
        // Both panels get a floor, and that floor is not cosmetic — it is the *configured* size, so a
        // squeezed layout can only ever clamp back up to what the rider asked for in the config.
        // egui remembers the size it laid out: while the compact HUD hands the window back, the first
        // full-view frame is still laid out in the HUD's 130 px tall window, so both panels are
        // squeezed — and that squeezed size is what they come back with once the window has grown.
        // Reported twice: first the strip came back at 15 px ("wo ist das Höhenprofil nach dem
        // Umschalten mit t?"), then, with an arbitrary floor, at 60 px ("das Höhenprofil ist fast nicht
        // zu sehen"). The rider can still drag a panel *bigger*; smaller than the config it cannot go.
        egui::Panel::right("ahead")
            .resizable(true)
            .default_size(self.config.ui.side_panel_width.clamp(200.0, 600.0))
            .min_size(self.config.ui.side_panel_width.clamp(200.0, 600.0))
            .show(ui, |ui| self.side_panel(ui));

        let panel_height = self.config.map.panel_height.clamp(60.0, 600.0);
        egui::Panel::bottom("profile")
            .resizable(true)
            .default_size(panel_height)
            .min_size(panel_height)
            .show(ui, |ui| {
                // A workout ride has no gradient to show. What the same panel answers for it is the question
                // *that* ride asks: what is prescribed, for how long, and how it was held.
                if let Some(strip) = self.workout_strip() {
                    crate::ui::workout::show(ui, &strip);
                    return;
                }
                // A generated profile is defined by its stretches, so the strip answers "what is being
                // asked of me" and draws the gradient on a fixed axis; a route from a file is a place,
                // so it keeps the elevation shape. What it marks on the line — the rider, and the
                // reference ride beside him — comes from the one place both strips read it from.
                let view = if self.profile_ride {
                    profile_view::View::Gradient
                } else {
                    profile_view::View::Elevation
                };
                let _ = profile_view::show(
                    ui,
                    &self.profile,
                    self.config.profile.steep_max_pct,
                    self.profile_marks(),
                    view,
                );
            });

        // The navigation view is driven from the ride's own position.
        let shown = self.reading_at_position();
        if let Some(reading) = shown {
            self.apply_nav(&reading);
        }

        egui::CentralPanel::default().show(ui, |ui| {
            // The ride list takes the place of everything else while it is open
            // (it is what the rider asked for), and the ride behind it keeps
            // running - `h` closes it again.
            if self.history_open {
                // Read, not picked: `enter` during a ride would mean ending the ride the rider is on.
                let action = self.history.show(ui, &self.config, false);
                if action == crate::ui::history::HistoryAction::Close {
                    self.history_open = false;
                }
                return;
            }
            // The ride is over: the end screen takes the map's place (nothing is
            // moving any more, and this is what the rider wants to read).
            if self.engine.state() == RideState::Finished {
                self.end_screen(ui);
                return;
            }
            // Which of the views the rider chose — on the home screen before the ride, or here with `v`.
            // The map falls back to the line on a ride with no place behind it, and a workout falls back to
            // the graph (`View::for_ride`), so this match never has to ask what kind of ride it is showing.
            match self
                .view
                .for_ride(!self.profile_ride, self.engine.erg().is_some())
            {
                View::Arcade => {
                    let (heading_deg, sun_azimuth_deg, course) = self.arcade_camera();
                    crate::ui::arcade::show(
                        ui,
                        &crate::ui::arcade::Arcade {
                            travelled_m: self.engine.position_m(),
                            speed_kmh: self.engine.speed_kmh(),
                            gradient_pct: shown.map(|reading| reading.gradient_pct).unwrap_or(0.0),
                            units: Units::from_name(&self.config.ui.units),
                            paused: self.engine.state() != RideState::Running,
                            horizon_shift: self.arcade_horizon.shift(),
                            course,
                            heading_deg,
                            sun_azimuth_deg,
                            minimap: self.minimap.as_ref(),
                        },
                    );
                    return;
                }
                // The ride as one line: where this ride is, where the kilometres fall, where the finish is,
                // and where the reference ride was at this moment. It works for both kinds of ride — a
                // profile's line is generated, a route's is measured — which is why it is the fallback.
                View::Line => {
                    let bar = crate::ui::distance::Bar {
                        total_m: self.profile.total_distance_m,
                        position_m: self.engine.position_m(),
                        ghost_m: ghost_distance(
                            self.reference.as_ref(),
                            self.engine.state(),
                            self.engine.elapsed_s(),
                        ),
                        units: Units::from_name(&self.config.ui.units),
                        route_color: map::route_color(&self.config.map),
                    };
                    crate::ui::distance::show(ui, &bar, self.minimap.as_ref());
                    return;
                }
                // The glider: the rider's watts are the wing. The flight itself lives beside this screen (it
                // integrates over time, which the drawing cannot), and the view only paints it.
                View::Glider => {
                    let inputs = self.ride_inputs();
                    crate::ui::glider::show(
                        ui,
                        &crate::ui::glider::Glider {
                            travelled_m: self.engine.position_m(),
                            speed_kmh: self.engine.speed_kmh(),
                            power_w: inputs.power_w.map(|watts| watts as f64),
                            cadence_rpm: inputs.cadence_rpm,
                            gradient_pct: shown.map(|reading| reading.gradient_pct).unwrap_or(0.0),
                            units: Units::from_name(&self.config.ui.units),
                            paused: self.engine.state() != RideState::Running,
                        },
                        &self.flight,
                    );
                    return;
                }
                // The graph: the ride's own power, heart rate and cadence over time. Its history is the
                // recorder's, not a second copy of its own — the ride is already being written there, at one
                // hertz, from the moment it starts. A ride whose recorder could not open draws the frame
                // with nothing in it rather than inventing a picture.
                View::Graph => {
                    let samples: &[crate::ride::Sample] = self
                        .recorder
                        .as_ref()
                        .map(|recorder| recorder.samples())
                        .unwrap_or(&[]);
                    crate::ui::graph::show(
                        ui,
                        &crate::ui::graph::Graph {
                            samples,
                            // A workout ride's own answer to "did I hold it": the same picture, with the load
                            // the session asked for drawn over it.
                            target: self.engine.erg(),
                        },
                    );
                    return;
                }
                View::Map => {}
            }
            if self.fit_pending {
                if let Some(bounds) = self.route.bounds() {
                    self.map.fit_bounds(bounds, ui.available_size(), 40.0);
                }
                self.fit_pending = false;
            }
            let marker = shown.map(|reading| PositionMarker {
                latlon: reading.latlon,
                heading_deg: self
                    .profile
                    .heading_at(reading.distance_m, self.config.nav.heading_window_m),
            });
            // The best ride's position in the same moment, drawn under the arrow.
            let ghost = ghost_position(
                self.reference.as_ref(),
                &self.profile,
                self.engine.state(),
                self.engine.elapsed_s(),
            );
            let style = self.config.map.clone();
            let response = map::show(
                ui,
                &mut self.map,
                &mut self.tiles,
                Some(&self.route),
                &style,
                marker,
                ghost,
            );
            if response.panned {
                self.leave_nav();
            }
            if response.zoomed {
                // Zooming *sets* the navigation view's zoom instead of leaving it.
                self.nav_zoom = self.map.zoom;
            }
        });

        // Turn the tile loads that finished this frame into textures. A profile ride draws no map,
        // so it asks for no tiles either.
        if !self.profile_ride {
            self.tiles.poll(&ctx);
        }
    }
}

impl RustbikeApp {
    /// Hand the hardware back to the screen that opened it.
    ///
    /// Called when a ride ends and the home screen takes over again: the session and the remote's reader go
    /// **back** instead of dying with the ride ("nach einer beendeten Fahrt muss die Verbindung zu den
    /// Devices bestehen bleiben, damit man gleich eine andere Strecke fahren kann"). The `Drop` below still
    /// stops a session the app is closed *with* — it has simply been handed on by then and is no longer
    /// there to stop.
    pub(crate) fn take_hardware(&mut self) -> (Option<Session>, Option<crate::input::Remote>) {
        // A workout ride leaves the trainer in **ERG mode**, holding the load its last block asked for.
        // Whoever takes the connection over is not prescribing watts, so it is put back on the slope model
        // first — otherwise the resistance the next ride meets is the one the last workout ended on.
        if let Some(session) = self.session.as_mut() {
            session.clear_target_power();
        }
        (self.session.take(), self.remote.take())
    }
}

impl Drop for RustbikeApp {
    fn drop(&mut self) {
        // Stop the trainer and end the session on the way out.
        if let Some(session) = self.session.as_mut() {
            session.stop();
        }
    }
}

/// The window's two faces: the **start screen** (no route yet) and the **ride**.
///
/// A separate type rather than a flag inside [`RustbikeApp`], because a ride without a
/// route cannot exist: the ride view keeps its invariant (a route is always loaded),
/// and picking one here is what creates it. It also means the radio is left alone until
/// a route is chosen — the scan then runs while the rider is still clipping in, instead
/// of during the time the start screen is on.
pub struct Root {
    options: Options,
    start: crate::ui::start::StartScreen,
    ride: Option<RustbikeApp>,
    /// The MQTT publisher, when the config has it switched on. It lives here and not in the ride view
    /// because Home Assistant is about the *app*: a rider who switched MQTT on wants to see rustbike on the
    /// device card while the app runs and `idle` between two rides — not a device that exists only for the
    /// length of a ride and is unavailable otherwise. `None` when MQTT is off.
    mqtt: Option<crate::mqtt::Publisher>,
    /// The fan the config assigned (`fan` in `[devices.roles]`), driven on its own — **not** a member of
    /// the session: it contributes nothing to the ride, and it has to be switchable off after a ride whose
    /// link is already gone. It lives here and not in the ride view because the rider wants its state
    /// *before* a ride and the row has to survive after one (`[fan]` in the config, [`crate::ble::fan`]).
    fan: Option<crate::ble::fan::Fan>,
    /// The watts→speed rule for that fan — the same watt curve and the same rules as the Home Assistant
    /// automation in [`docs/home-assistant.md`], for the riders who have no Home Assistant to run it (that
    /// automation follows the ridden speed as well; this rule is fed the watts alone).
    fan_rule: crate::fan::FanRule,
    /// The row the connection column shows for it.
    fan_row: Option<crate::ui::connect::FanRow>,
    /// The Strava worker ([`crate::strava`]), started the first time anything is handed to it.
    ///
    /// Here and not in the ride list that asks for an upload, for the same reason the fan is: an upload
    /// outlives the page it was started from — a rider presses the button, closes the list, starts a ride,
    /// and the ride still has to be marked as uploaded when Strava answers.
    strava: Option<crate::strava::Uploader>,
    /// The job in flight, so an answer can be matched to the ride it is about.
    ///
    /// One at a time: the worker takes one job at a time, and the row that was pressed already says
    /// *Uploading*, so a second press is not offered.
    strava_job: Option<crate::strava::Job>,
    /// An upload that was waiting for a connection: the box offered the browser, and the ride goes as soon
    /// as Strava has answered. Held because the rider's intent was the upload, and the missing token was
    /// only in the way.
    strava_queued: Option<crate::strava::Job>,
    /// Whether the window has already been made to fit the screen it opened on.
    ///
    /// Once: a size the rider has is his, and a resize he did not ask for must not come back every frame.
    window_fitted: bool,
}

impl Root {
    /// Make the window fit the screen it opened on, **once**.
    ///
    /// `main` asks for 1920x1080 because that is a good size on a big screen, and eframe clamps that to the
    /// monitor's own size — but a window as tall as the monitor still has its bottom edge under the title bar
    /// and the dock, and the foot of every page is at that edge. So the window gives up what the desktop
    /// takes ([`WINDOW_MARGIN`]), and never goes below the app's own minimum.
    ///
    /// Once, because a size the rider has is his: a resize he did not ask for must not come back every frame.
    /// The HUD needs no case of its own — it is 660x120 and fits every screen this app runs on.
    fn fit_window_to_screen(&mut self, ctx: &egui::Context) {
        if self.window_fitted {
            return;
        }
        // What the compositor reports. On the first frames of a session it can still be empty, so a frame
        // without it is simply tried again.
        let Some(monitor) = ctx.input(|input| input.viewport().monitor_size) else {
            return;
        };
        self.window_fitted = true;
        // The area egui draws into is always there; `ViewportInfo::inner_rect` is not (eframe leaves it empty
        // on Wayland), which is the same reason `window_size_now` reads it this way.
        let current = ctx.input(|input| input.viewport_rect().size());
        if current.x <= 1.0 || current.y <= 1.0 {
            return;
        }
        let Some(wanted) = window_that_fits(monitor, current) else {
            return;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(wanted));
        println!(
            "window: the screen has {:.0}x{:.0} points, so the window was made {:.0}x{:.0} - at {:.0}x{:.0} its foot would have hung off it",
            monitor.x, monitor.y, wanted.x, wanted.y, current.x, current.y
        );
    }

    /// The fan's tick: hear what its worker said, and tell it what the watts ask for.
    ///
    /// The radio work is the worker's own thread, so nothing here waits: what was heard is drained, the
    /// rule ([`crate::fan`], tested without any radio) says what the fan should be doing, and a wish that is
    /// a *change* goes out.
    /// Hand one job to the Strava worker, starting it the first time.
    fn start_strava(&mut self, job: crate::strava::Job) {
        let uploader = self
            .strava
            .get_or_insert_with(crate::strava::Uploader::start);
        if !uploader.ask(job.clone()) {
            self.start
                .fail("the Strava worker is not running".to_string());
            return;
        }
        self.strava_job = Some(job);
    }

    /// The Strava tick: hear what its worker said, and act on it.
    ///
    /// Nothing here waits — the request is the worker's own thread's business. What arrives is a status
    /// line, the news that the browser came back, or the answer about one ride; the answer is the only
    /// thing that changes the archive, and it does so through the ride's own sidecar
    /// ([`crate::history::mark_uploaded`]) so the list and the file cannot disagree.
    fn tick_strava(&mut self) {
        let Some(uploader) = self.strava.as_mut() else {
            return;
        };
        for word in uploader.poll() {
            match word {
                crate::strava::Word::Saying(text) => self.start.report(text, false),
                crate::strava::Word::Authorized => {
                    self.start.report(
                        "Strava is connected - the token stays on this machine".to_string(),
                        false,
                    );
                    if let Some(job) = self.strava_queued.take() {
                        self.start_strava(job);
                    }
                }
                crate::strava::Word::Uploaded {
                    activity_id,
                    duplicate,
                } => {
                    let Some(job) = self.strava_job.take() else {
                        continue;
                    };
                    let crate::strava::Job::Upload { sidecar, name, .. } = job else {
                        continue;
                    };
                    self.start.uploading(&sidecar, false);
                    // The picture of the ride, drawn now that it is on Strava. The API takes no media
                    // (`card`), so this file is what the rider hangs on the activity by hand — and it is
                    // **best effort**: an upload that worked is not undone by a card that did not.
                    let picture = match crate::card::write_for(self.start.config(), &sidecar) {
                        Ok(path) => format!(" - picture: {}", path.display()),
                        Err(err) => {
                            // The rider is told on the line, and the reason goes to the terminal the app
                            // was started from: the upload is what he asked for, and it worked.
                            eprintln!(
                                "the ride is on Strava, but its card could not be drawn: {err:#}"
                            );
                            " - the picture could not be drawn".to_string()
                        }
                    };
                    if duplicate {
                        self.start.report(
                            format!("{name} is already on Strava - nothing was uploaded{picture}"),
                            false,
                        );
                    } else {
                        let text = match activity_id {
                            Some(id) => format!("{name} is on Strava (activity {id})"),
                            None => format!("{name} is on Strava"),
                        };
                        self.start.report(format!("{text}{picture}"), false);
                    }
                    match crate::history::mark_uploaded(
                        &sidecar,
                        activity_id,
                        crate::strava::now_unix() as f64,
                    ) {
                        Ok(()) => self.start.reload_history(),
                        Err(err) => self.start.report(
                            format!(
                                "the ride is on Strava, but the note could not be written: {err:#}"
                            ),
                            true,
                        ),
                    }
                }
                crate::strava::Word::Failed {
                    reason,
                    needs_authorize,
                } => {
                    let job = self.strava_job.take();
                    if let Some(crate::strava::Job::Upload { sidecar, .. }) = &job {
                        self.start.uploading(sidecar, false);
                    }
                    self.start.report(reason.clone(), true);
                    if needs_authorize {
                        // The ride he wanted goes in first, so the yes in the browser is followed by the
                        // upload he asked for instead of leaving him to find the row again.
                        if let Some(job) = job {
                            self.strava_queued = Some(job);
                        }
                        self.start.ask_to_authorize(reason);
                    }
                }
            }
        }
    }

    fn tick_fan(&mut self) {
        if self.fan.is_none() {
            return;
        }
        let (state, power) = match self.ride.as_ref() {
            Some(ride) => ride.fan_inputs(),
            None => (RideState::Idle, None),
        };
        let heard: Vec<crate::ble::fan::Said> = match self.fan.as_mut() {
            Some(fan) => fan.poll(),
            None => Vec::new(),
        };
        for said in heard {
            use crate::ble::fan::Said;
            let line = match said {
                Said::Ready { name, state } => {
                    self.fan_row = Some(crate::ui::connect::FanRow {
                        name: name.clone(),
                        state,
                        note: None,
                    });
                    match state {
                        Some(state) => format!(
                            "fan: {name} is {} at {} %",
                            if state.running { "running" } else { "stopped" },
                            state.speed
                        ),
                        None => format!("fan: {name} linked, but it did not say what it is doing"),
                    }
                }
                Said::Done { wanted, state } => {
                    if let Some(row) = self.fan_row.as_mut() {
                        row.state = state;
                        row.note = None;
                    }
                    match state {
                        Some(state) => format!(
                            "fan: {} - it says {} at {} %",
                            wanted.describe(),
                            if state.running { "running" } else { "stopped" },
                            state.speed
                        ),
                        None => format!("fan: {}", wanted.describe()),
                    }
                }
                Said::Refused { wanted, reason } => {
                    if let Some(row) = self.fan_row.as_mut() {
                        row.note = Some(reason.clone());
                    }
                    format!("fan: {} was refused - {reason}", wanted.describe())
                }
                // A fan switched off at the wall is not a fault: it is a fan that is switched off, and the
                // rule asks again when the watts move.
                Said::Lost(reason) => {
                    if let Some(row) = self.fan_row.as_mut() {
                        row.note = Some(reason.clone());
                    }
                    // The wish that was in flight never arrived, so it has to be asked for again
                    // (`FanRule::forget`): the rule speaks on a change, and this was not one.
                    self.fan_rule.forget();
                    format!("fan: the link went - {reason}")
                }
                Said::Missing(reason) => {
                    if let Some(row) = self.fan_row.as_mut() {
                        row.note = Some(reason.clone());
                    }
                    self.fan_rule.forget();
                    format!("fan: not reachable - {reason}")
                }
            };
            println!("{line}");
        }

        // The picker owns the config, not this screen: the curve a rider sets in the file is read there.
        let wish = self.fan_rule.wish(
            state,
            power,
            &self.start.config().fan,
            std::time::Instant::now(),
        );
        if let Some(wish) = wish
            && let Some(fan) = self.fan.as_ref()
        {
            fan.want(wish);
        }
    }

    /// Hand a finished ride's config to the picker.
    ///
    /// The ride view writes back what the rider tuned while riding (the HUD's size, a resistance set by
    /// feel), so its copy is the newer one. The picker owns the config, so it takes that copy over — and
    /// the next ride in the same run therefore starts from the values the last one ended with. This is
    /// the whole of the hand-over: one owner, nothing that can drift.
    fn adopt_the_rides_config(&mut self) {
        if let Some(ride) = self.ride.as_ref() {
            self.start.adopt_config(ride.config().clone());
        }
    }

    pub fn new(config: Config, options: Options) -> Self {
        let mut start = crate::ui::start::StartScreen::new(
            &config,
            &options.config_path,
            options.difficulty,
            options.surface,
        );
        // The flags the connection needs are the start screen's now: it opens the session, the ride
        // only takes it over.
        start.with_ble(options.sim_speed_kmh, options.scan_seconds);
        // The fan, if the rider assigned one. Not started in a simulated window: `--no-ble` reports
        // synthetic watts, and a real fan that spins up because of numbers nobody pedalled is a surprise
        // an app should not spring on anyone.
        let fan_address = config
            .devices
            .roles
            .get(crate::ble::fan::ROLE)
            .map(|address| address.trim().to_string())
            .unwrap_or_default();
        let fan =
            if config.fan.enabled && !fan_address.is_empty() && options.sim_speed_kmh.is_none() {
                let fan = crate::ble::fan::Fan::start(&crate::ble::fan::FanConfig::new(
                    &config,
                    &fan_address,
                ));
                println!("fan: {fan_address} follows the watts ([fan] in the config)");
                Some(fan)
            } else {
                None
            };
        // Before the struct literal: `config` is moved into it, and the publisher wants the `[mqtt]`
        // section first.
        let mqtt = crate::mqtt::Publisher::start(&config.mqtt);
        let mut root = Self {
            options: options.clone(),
            start,
            ride: None,
            mqtt,
            fan,
            fan_rule: crate::fan::FanRule::new(),
            fan_row: None,
            strava: None,
            strava_job: None,
            strava_queued: None,
            window_fitted: false,
        };
        // A route on the command line: straight into the ride, no start screen — the
        // documented behaviour of `rustbike route.gpx`, and what every script and
        // every note about this app assumes.
        if let Some(path) = options.route.clone() {
            root.begin(path);
        }
        root
    }

    /// Load a route and hand over to the ride view.
    ///
    /// Everything the ride needs is derived here — profile, climbs, resistance — so the
    /// ride view never has to know how it was chosen.
    fn begin(&mut self, path: PathBuf) {
        let launch = self.launch();
        match crate::route::load::load(&path) {
            Ok(route) => {
                println!(
                    "ride: {} ({})",
                    route.name.as_deref().unwrap_or("(unnamed route)"),
                    path.display()
                );
                self.ride_this(route, launch);
            }
            Err(err) => self.start.fail(format!("{err:#}")),
        }
    }

    /// Start a built-in training profile: the same ride as a file gives, with its route generated
    /// from the stretches instead of read from a track.
    fn begin_profile(&mut self, profile: &crate::training::TrainingProfile) {
        println!(
            "ride: {} (training profile, {:.1} km, +{:.0} m)",
            profile.name,
            profile.distance_m() / 1000.0,
            profile.gain_m()
        );
        let mut launch = self.launch();
        launch.profile_ride = true;
        self.ride_this(crate::training::route(profile), launch);
    }

    /// Ride an `.erg` workout: a ride whose trainer is asked for a **load** instead of a slope.
    ///
    /// The line under it is flat and invented — a workout prescribes time and watts and has no distance —
    /// and it is as long as the workout is guessed to cover, so the screens that speak in kilometres are in
    /// the right country. **Nothing ends on that line**: an ERG ride is over when the workout's clock is
    /// (see [`crate::ride::Drive::Erg`]).
    fn begin_erg(&mut self, workout: &crate::erg::ErgWorkout) {
        println!(
            "ride: {} (workout, {:.0} min, ø {:.0} W, peak {:.0} W)",
            workout.name,
            workout.duration_s() / 60.0,
            workout.average_w(),
            workout.peak_w()
        );
        let config = self.start.config().clone();
        let physics = Physics {
            mass_kg: config.rider.weight_kg + config.rider.bike_weight_kg,
            cda_m2: config.rider.cda_m2,
            max_descent_kmh: config.rider.max_descent_kmh,
        };
        let line = crate::training::TrainingProfile {
            name: workout.name.clone(),
            note: format!(
                "erg workout - {:.0} min, ø {:.0} W",
                workout.duration_s() / 60.0,
                workout.average_w()
            ),
            stretches: vec![crate::training::Stretch {
                distance_m: erg_line_m(workout, &physics),
                grade_pct: 0.0,
            }],
        };
        let mut launch = self.launch();
        launch.profile_ride = true;
        launch.erg = Some(workout.clone());
        self.ride_this(crate::training::route(&line), launch);
    }

    /// What every ride starts with: the flags from the command line and the surface the start
    /// screen is showing.
    fn launch(&self) -> Launch {
        Launch {
            resistance: self.start.resistance(),
            surface_crr: self.start.crr_for_trainer(),
            surface_kind: self.start.kind(),
            config_path: self.options.config_path.clone(),
            sim_speed_kmh: self.options.sim_speed_kmh,
            pinned_speed: self.options.pinned_speed,
            // Filled in by the start screen, which holds the connection (see `StartScreen::take_hardware`).
            session: None,
            remote: None,
            devices: Devices::default(),
            overlay: self.options.overlay,
            overlay_passthrough: self.options.overlay_passthrough,
            // A route out of a file has a place, so it gets the map; `begin_profile` says otherwise.
            profile_ride: false,
            // Only `begin_erg` fills this in.
            erg: None,
        }
    }

    /// Build the ride view for a route, wherever it came from — a file of the rider's, or a
    /// training profile's generated line.
    fn ride_this(&mut self, route: Route, launch: Launch) {
        // The picker owns the config (see `StartScreen::config`) and a ride is built from *its* copy:
        // the settings page writes there, and a ride that just ended handed its own newer copy back.
        // There is no second copy in the app that could drift out of step with it.
        let config = self.start.config().clone();
        let profile = ElevationProfile::from_route(&route, &config.profile);
        if profile.is_empty() {
            self.start.fail(format!(
                "{} carries no elevation data",
                route.name.as_deref().unwrap_or("the route")
            ));
            return;
        }
        let climbs = ClimbList::from_profile(&profile, &config.profile);
        // The connection the start screen has been holding goes with the ride: the session is handed
        // over (one owner at a time), and so is what it came to, so the ride's status line starts with
        // the devices it is really talking to and the MQTT battery rows keep a name to publish under.
        let hardware = self.start.take_hardware();
        let (trainer, strap, shifter) = hardware.devices;
        let mut launch = launch;
        launch.session = hardware.session;
        launch.remote = hardware.remote;
        launch.devices = Devices::from_names(trainer, strap, shifter);
        self.ride = Some(RustbikeApp::new(config, route, profile, climbs, launch));
    }
}

impl eframe::App for Root {
    fn on_exit(&mut self) {
        // The same as the ride view's: a ride that is still open gets written out, and a
        // resistance tuned by feel goes back into the config.
        if let Some(ride) = self.ride.as_mut() {
            ride.finish_recording();
            ride.save_tuned();
        }
        // Goodbye to the broker: the will covers a crash, this covers a clean quit.
        if let Some(mut publisher) = self.mqtt.take() {
            publisher.stop();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Before anything is drawn: a window that is taller than the screen has its foot — the row of buttons
        // every page keeps there — under the title bar and the dock.
        self.fit_window_to_screen(ui.ctx());
        // Home Assistant hears from whichever screen is up: the ride's own numbers while there is a ride,
        // and `idle` when there is none. The publisher's own thread decides what is worth a message — the
        // interval, or a change of the ride state at once (`[mqtt]` in the config).
        if let Some(publisher) = self.mqtt.as_ref() {
            let snapshot = match self.ride.as_ref() {
                Some(ride) => ride.mqtt_snapshot(),
                None => crate::mqtt::Snapshot::idle(),
            };
            publisher.offer(snapshot);
        }
        // The fan follows the watts of whichever screen is up: the ride's watts while there is a ride, and
        // "nobody is pedalling" when there is none. Its row goes to the connection column, which is on the
        // start screen — so a rider sees what the fan is doing before he starts and after he stops.
        self.tick_fan();
        self.start.set_fan(self.fan_row.clone());
        // The Strava worker, for the same reason: an upload started from the ride list has to be heard
        // whether or not that list is still on screen.
        self.tick_strava();
        // Swap first, so exactly one of the two screens draws in a frame.
        if self.ride.as_ref().is_some_and(|ride| ride.leave_to_routes) {
            self.adopt_the_rides_config();
            if let Some(mut ride) = self.ride.take() {
                // The ride is over (that is the only way here), but it is written out
                // now rather than left to the drop: the files are the ride.
                ride.finish_recording();
                ride.save_tuned();
                // And the connection goes **back** to the screen that owns it, so the next route starts on
                // the links this ride was already using — the trainer stays awake and the remote never lets
                // go of its keys.
                let devices = ride.devices.names();
                let (session, remote) = ride.take_hardware();
                self.start.adopt_hardware(session, remote, &devices);
            }
            self.start.reload();
        }

        if let Some(ride) = self.ride.as_mut() {
            ride.ui(ui, frame);
            return;
        }

        match self.start.ui(ui) {
            crate::ui::start::StartAction::None => {}
            crate::ui::start::StartAction::Quit => {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            crate::ui::start::StartAction::Ride(path, _resistance) => self.begin(path),
            crate::ui::start::StartAction::Profile(profile, _resistance) => {
                self.begin_profile(&profile)
            }
            crate::ui::start::StartAction::Workout(workout, _resistance) => {
                self.begin_erg(&workout)
            }
            crate::ui::start::StartAction::Strava(job) => self.start_strava(job),
        }
    }
}

/// How long the flat line under an `.erg` ride is, in metres.
///
/// A workout prescribes a clock and a load and has no distance at all, so the distance it will cover has to
/// be **guessed** — and the guess is made with the ride's own physics ([`Physics::steady_speed_mps`]), from
/// the workout's own average load. That keeps the kilometres on the distance bar in the right country; it is
/// still an estimate, and nothing about the ride depends on it, because an ERG ride ends on its clock.
///
/// Clamped: a workout of a minute on a monster load would otherwise build a route of a few hundred metres
/// (too short to be a route at all), and a very long one a line nobody will ever see the end of.
fn erg_line_m(workout: &crate::erg::ErgWorkout, physics: &Physics) -> f64 {
    let speed_mps = physics.steady_speed_mps(workout.average_w(), 0.0);
    (speed_mps * workout.duration_s()).clamp(1_000.0, 300_000.0)
}

/// The default tile cache lives under the user's cache directory.
fn default_tile_cache() -> PathBuf {
    directories::ProjectDirs::from("", "", "rustbike")
        .map(|dirs| dirs.cache_dir().join("tiles"))
        .unwrap_or_else(|| PathBuf::from("tiles"))
}

/// One row of metrics, spread evenly across the full width — the tiles of the
/// canvas mock-up. `true` in the third slot marks the one value that has to
/// catch the eye from the saddle (the gear).
fn metrics_row(ui: &mut egui::Ui, scale: f32, items: &[(&str, String, bool)]) {
    let columns = items.len().max(1);
    ui.columns(columns, |columns| {
        for (column, (label, value, emphasise)) in columns.iter_mut().zip(items) {
            column.vertical_centered(|ui| {
                ui.label(egui::RichText::new(*label).weak().size(13.0 * scale));
                if *emphasise {
                    ui.label(
                        egui::RichText::new(value)
                            .strong()
                            .size(38.0 * scale)
                            .color(crate::ui::style::AMBER),
                    );
                } else {
                    ui.label(egui::RichText::new(value).strong().size(26.0 * scale));
                }
            });
        }
    });
}

/// An arrow drawn with the painter — the default font set has no glyph for
/// either arrow, so typing one would come out as a box.
fn arrow_marker(ui: &mut egui::Ui, size: f32, colour: egui::Color32, up: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size * 0.72, size), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let centre_x = rect.center().x;
    let (tip_y, head_base_y, tail_y) = if up {
        (rect.min.y, rect.min.y + size * 0.42, rect.max.y)
    } else {
        (rect.max.y, rect.max.y - size * 0.42, rect.min.y)
    };
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(centre_x, tip_y),
            egui::pos2(rect.min.x, head_base_y),
            egui::pos2(rect.max.x, head_base_y),
        ],
        colour,
        egui::Stroke::NONE,
    ));
    painter.rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(centre_x - size * 0.11, head_base_y.min(tail_y)),
            egui::pos2(centre_x + size * 0.11, head_base_y.max(tail_y)),
        ),
        0.0,
        colour,
    );
}

/// Neither up nor down: a short bar, so "HOLD" has a marker too.
fn steady_marker(ui: &mut egui::Ui, size: f32, colour: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size * 0.72, size), egui::Sense::hover());
    ui.painter_at(rect).rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(rect.min.x, rect.center().y - size * 0.10),
            egui::pos2(rect.max.x, rect.center().y + size * 0.10),
        ),
        0.0,
        colour,
    );
}

/// The hint's single colour scale: green when what is coming is easy, amber when
/// it is work, red when it hurts. Used for the arrow, the word and the bar, so
/// they can never contradict each other.
fn grade_colour(gradient_pct: f64) -> egui::Color32 {
    let t = ((gradient_pct - SHIFT_BAR_MIN_PCT) / (SHIFT_BAR_MAX_PCT - SHIFT_BAR_MIN_PCT))
        .clamp(0.0, 1.0) as f32;
    if t < 0.5 {
        lerp_colour(HINT_GOOD, HINT_AMBER, t * 2.0)
    } else {
        lerp_colour(HINT_AMBER, HINT_BAD, (t - 0.5) * 2.0)
    }
}

fn lerp_colour(from: egui::Color32, to: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    egui::Color32::from_rgb(
        mix(from.r(), to.r()),
        mix(from.g(), to.g()),
        mix(from.b(), to.b()),
    )
}

/// Green: this device is connected.
const STATUS_ONLINE: egui::Color32 = crate::ui::style::OK;
/// Red: this device is not (or no longer) connected.
const STATUS_OFFLINE: egui::Color32 = crate::ui::style::FAULT;

fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::geo::LatLon;
    use crate::record::splits::BinSplits;

    /// An evenly paced reference ride over `total_m`: one split per 100 m, so the ghost's distance at a
    /// given moment is plain arithmetic and a test can name it.
    fn a_reference(total_m: f64, duration_s: f64) -> crate::compare::RouteReference {
        let count = (total_m / 100.0) as usize + 1;
        crate::compare::RouteReference {
            route_id: "the-profile".into(),
            bins: BinSplits {
                size_m: 100.0,
                count,
                split_s: (0..count)
                    .map(|i| Some(duration_s * i as f64 / (count - 1) as f64))
                    .collect(),
            },
            duration_s,
            distance_m: total_m,
            started_at_unix: 1_700_000_000.0,
        }
    }

    fn hint(now_pct: f64, ahead_pct: f64) -> ShiftHint {
        ShiftHint { now_pct, ahead_pct }
    }

    /// The change a hint stands for, as the hint code computes it.
    fn delta(now_pct: f64, ahead_pct: f64) -> f64 {
        hint(now_pct, ahead_pct).delta_pct()
    }

    fn sample(distance_m: f64, elevation_m: f64, segment: usize) -> ProfileSample {
        ProfileSample {
            distance_m,
            elevation_m,
            gradient_pct: 0.0,
            segment,
            latlon: LatLon::new(48.0, 11.0),
            elapsed_s: None,
        }
    }

    #[test]
    fn the_excerpt_averages_a_spike_away() {
        // One wild GPS sample must not become a spike: the excerpt fits a few
        // dozen metres of height into ~170 px, so a single bad sample would be a
        // mountain. Averaging is what makes the shape readable.
        let mut samples = Vec::new();
        for index in 0..=20 {
            let elevation = if index == 10 { 400.0 } else { 100.0 };
            samples.push(sample(index as f64 * 5.0, elevation, 0));
        }
        // The window around 50 m holds 11 samples (25..75 m), one of them the
        // spike: 100 + 300/11.
        let (elevation, _, segment) = average_around(&samples, 50.0, 25.0).unwrap();
        assert_eq!(segment, 0);
        assert!(
            (elevation - (100.0 + 300.0 / 11.0)).abs() < 1e-9,
            "elevation = {elevation}"
        );
    }

    #[test]
    fn the_excerpt_never_averages_across_a_track_break() {
        // Two segments inside one window: a recording gap. The far side must not
        // leak in — that would draw a wall the route does not have.
        let samples = vec![
            sample(0.0, 100.0, 0),
            sample(10.0, 120.0, 0),
            sample(20.0, 900.0, 1),
            sample(30.0, 920.0, 1),
        ];
        let (elevation, _, segment) = average_around(&samples, 10.0, 25.0).unwrap();
        assert_eq!(segment, 0);
        assert!(
            (elevation - 110.0).abs() < 1e-9,
            "the other segment leaked in: {elevation}"
        );
    }

    /// `--no-ble --speed 60` has to actually **drive at 60** — the app's own line says so ("driving the
    /// route at 60 km/h"), and the demo the flag exists for is a comparison against a planted reference
    /// ride. Without the flag the default stands.
    ///
    /// This test used to call only `fallback_speed`, which is a *helper*: it returned 60, and the ride was
    /// then driven by the demo's own 180 W, because the power sat in the same inputs and the physics branch
    /// of `RideEngine::tick` wins whenever there is power. The number was right and the ride was wrong — so
    /// the ride is what this one runs now.
    #[test]
    fn the_fallback_drive_runs_at_the_requested_simulation_speed() {
        assert_eq!(fallback_speed(Some(60.0)), 60.0);
        assert_eq!(fallback_speed(None), SYNTHETIC_SPEED_KMH);

        let mut root = Root::new(
            test_config("speed-flag"),
            Options {
                sim_speed_kmh: Some(60.0),
                pinned_speed: true,
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        app.engine.start();

        let inputs = app.ride_inputs();
        assert_eq!(inputs.speed_kmh, 60.0);
        assert_eq!(
            inputs.power_w, None,
            "a ride asked for at a speed invents no power for itself"
        );

        // One second at 60 km/h is 16.7 m — and it is the same 16.7 m up the profile's own gradient, which
        // is what "driven at a speed" means: the watts are not there to be spent.
        let before = app.engine.position_m();
        app.engine.tick(1.0, inputs);
        let moved = app.engine.position_m() - before;
        assert!(
            (moved - 60.0 / 3.6).abs() < 0.05,
            "one second at 60 km/h moves the ride 16.67 m: {moved:.2} m"
        );
        assert!((app.engine.speed_kmh() - 60.0).abs() < 0.05);
        assert!(app.engine.elapsed_s() > 0.0, "and the clock ran with it");
    }

    /// The frame that **drives** the ride asks for those same inputs. The fix that made `--speed` real came
    /// out of two copies of the same fallback — one in the frame that advances the ride, one behind the HUD
    /// and MQTT — so a ride could be advanced by one number and drawn from another. Drawing a frame *is*
    /// driving it (`screens` calls `advance`), which is what this runs.
    #[test]
    fn a_drawn_frame_drives_the_ride_at_the_named_speed() {
        let ctx = crate::ui::style::headless_context();
        let window = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1_280.0, 800.0));
        let mut root = Root::new(
            test_config("speed-frames"),
            Options {
                sim_speed_kmh: Some(60.0),
                pinned_speed: true,
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        app.engine.start();

        for _ in 0..3 {
            let _ = ride_frame(&ctx, window, &mut app);
        }
        assert!(
            (app.engine.speed_kmh() - 60.0).abs() < 0.5,
            "the frames drive the ride at the speed the flag named: {:.1} km/h",
            app.engine.speed_kmh()
        );
        assert!(
            app.engine.position_m() > 0.0,
            "and the ride moved with it: {:.3} m",
            app.engine.position_m()
        );
    }

    /// Without `--speed` the demo is what it always was: power-driven, so the numbers, the fan's curve and
    /// the glider's wing have something to live on.
    ///
    /// Set up the way the command line sets it up, which is the whole point: `--no-ble` **alone** already
    /// fills `sim_speed_kmh` in with the default, so "a synthetic speed is set" is not the question — that is
    /// exactly the conflation that made `--speed 20` a ride at 180 W.
    #[test]
    fn the_demo_without_a_speed_is_power_driven() {
        let mut root = Root::new(
            test_config("demo-no-speed"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let app = root.ride.take().expect("the ride is up");

        let inputs = app.ride_inputs();
        assert_eq!(inputs.power_w, Some(SYNTHETIC_POWER_W));
        assert_eq!(inputs.speed_kmh, SYNTHETIC_SPEED_KMH);
        assert_eq!(inputs.cadence_rpm, Some(SYNTHETIC_CADENCE_RPM));
    }

    /// The status line as a whole, in the text form the marks stand for: `OK` is
    /// the green tick the window paints, `x` the red cross.
    ///
    /// The simulated ride is the case with no session at all: all three roles have
    /// to read as missing rather than disappearing.
    #[test]
    fn the_status_line_stays_quiet_about_devices_that_are_in() {
        // Nothing in, nothing expected: a rider whose ride needs no strap gets no `strap x` all ride.
        let devices = Devices::default();
        assert_eq!(status_line_text(&status_parts(&devices, false)), "");

        // All three in: the ride view does not repeat what the start screen's column already says. The
        // state has its own place in the side column. What is left here is the rescan — the app hunting
        // for a shifter mid-ride, which is the ride's own hardware talking.
        let mut devices = Devices::default();
        devices.joined(Role::Trainer, "KICKR CORE 4711");
        devices.joined(Role::Strap, "H6M 12345");
        devices.joined(Role::Controller, "Zwift Click");
        assert_eq!(status_line_text(&status_parts(&devices, false)), "");
        assert_eq!(status_line_text(&status_parts(&devices, true)), "scanning");
    }

    /// Ground per pedal stroke: ratio × the trainer's implied wheel, and nothing at all
    /// when the rider has switched the constant off.
    #[test]
    fn a_gear_can_be_read_as_ground_per_pedal_stroke() {
        // The measurement behind the default: gear 13/24 (ratio 2.61) at the trainer's
        // implied wheel of 2.72 m is the 7.1 m per turn his ride showed.
        let at_13 = metres_per_turn(2.61, 2.72).expect("a number");
        assert!((at_13 - 7.1).abs() < 0.05, "{at_13}");
        // A real gravel bike sits near 5.5 m, which is gear 10/24 (ratio 2.04).
        let at_10 = metres_per_turn(2.04, 2.72).expect("a number");
        assert!((at_10 - 5.55).abs() < 0.05, "{at_10}");

        assert_eq!(
            metres_per_turn(2.04, 0.0),
            None,
            "switched off means no line"
        );
        assert_eq!(
            metres_per_turn(0.0, 2.72),
            None,
            "and no gear means no line"
        );

        // The line says what the gear is worth *against the rider's own bike*, because a
        // number on its own cannot be acted on: his "4 km/h too fast" is 1.1 m per turn.
        assert_eq!(
            crank_turn_note(7.10, 5.5),
            "7.1 m per crank turn (your bike: 5.5)"
        );
        assert_eq!(crank_turn_note(7.10, 0.0), "7.1 m per crank turn");
    }

    /// The by-feel knob: one step of 0.1 % on the constant term, clamped, and no change
    /// at all at the ends — so a keypress that does nothing does not claim it saved
    /// something.
    #[test]
    fn the_resistance_knob_steps_and_stops() {
        let gravel = Resistance::of(1.0);
        assert_eq!(gravel.surface_pct, 0.0, "no surface to begin with");

        let up = tuned_resistance(gravel, 0.1).expect("a step up");
        assert!((up.surface_pct - 0.1).abs() < 1e-9);
        assert!(
            (up.difficulty - 1.0).abs() < 1e-9,
            "the route's difficulty is untouched"
        );

        // Down to the floor, and then no further: less than the road makes no sense.
        let down = tuned_resistance(up, -0.1).expect("back to nothing");
        assert_eq!(down.surface_pct, 0.0);
        assert_eq!(tuned_resistance(down, -0.1), None, "the floor is the floor");

        // And up to the ceiling: 8 % is a wall, not a setting.
        let at_top = Resistance {
            difficulty: 1.0,
            surface_pct: TUNE_MAX_PCT,
            gear_pct: 0.0,
        };
        assert_eq!(tuned_resistance(at_top, 0.1), None);
        let below = tuned_resistance(at_top, -0.1).expect("down from the top");
        assert!((below.surface_pct - (TUNE_MAX_PCT - 0.1)).abs() < 1e-9);
    }

    /// A gear becomes a gradient, and nothing else about the ride changes: the surface the rider
    /// tuned and the route's difficulty survive it. This is the number that makes a shift felt on a
    /// trainer that ignores our gear ratios — so it is pinned here, not on the bike.
    #[test]
    fn a_gear_becomes_resistance_and_leaves_the_rest_alone() {
        let base = Resistance {
            difficulty: 1.3,
            surface_pct: 2.0,
            gear_pct: 0.0,
        };
        let harder = with_gear(base, 14, 11, 0.4).expect("14 is not 11");
        assert!((harder.gear_pct - 1.2).abs() < 1e-9);
        assert_eq!(
            harder.difficulty, 1.3,
            "the route's difficulty is untouched"
        );
        assert_eq!(harder.surface_pct, 2.0, "and the surface the rider tuned");
        assert!(
            (harder.sent_pct(5.0) - (5.0 * 1.3 + 2.0 + 1.2)).abs() < 1e-9,
            "the grade sent is the sum of all three terms"
        );

        let easier = with_gear(base, 9, 11, 0.4).expect("9 is not 11");
        assert!((easier.gear_pct + 0.8).abs() < 1e-9, "down is easier");

        // The starting gear changes nothing, and so does a switched-off step.
        assert!(with_gear(base, 11, 11, 0.4).is_none());
        assert!(with_gear(base, 20, 11, 0.0).is_none());
        // Asking twice for the same gear is not a new write.
        assert!(with_gear(harder, 14, 11, 0.4).is_none());
    }

    /// A config whose data directory is in the scratch area: a test must not read or
    /// write the rider's rides, and the screen may not hold the desktop awake.
    fn test_config(name: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("rustbike-root-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let mut config = Config::default();
        config.paths.data_dir = dir.to_string_lossy().to_string();
        config.ui.keep_awake = false;
        config
    }

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// `e` ends the ride where it is. What the rider gets is the finish line's own path — the engine
    /// finishes, so the ride is written out and the end screen comes up — rather than a second way of
    /// leaving a ride that behaves differently.
    #[test]
    fn e_ends_the_ride_by_hand() {
        let mut root = Root::new(
            test_config("end-by-hand"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        assert_eq!(app.engine.state(), RideState::Running);

        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::E,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }],
                ..Default::default()
            },
            |ui| {
                app.handle_keys(ui.ctx());
            },
        );
        output.textures_delta.clear();

        assert_eq!(
            app.engine.state(),
            RideState::Finished,
            "the ride is over, so the end screen is what comes up"
        );
    }

    /// A ride the window had to **drive** — no hardware at all (`--no-ble` with `--speed` or the demo, or a
    /// radio that would not start) is written down as such: the sidecar carries the mark, and the row for
    /// that ride therefore offers no way to Strava. The decision is one line in `start_recording`, made from
    /// `live()`, so this is where it is pinned.
    #[test]
    fn a_ride_without_hardware_is_recorded_as_the_apps_own() {
        let mut root = Root::new(
            test_config("simulated-sidecar"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        assert!(
            !app.live(),
            "a test has no session, so this is the demo path"
        );

        // One frame, because that is what opens the recording (`advance` → `start_recording`); the ride is
        // then written out of its journal, exactly as it is at the end of a real one.
        let ctx = crate::ui::style::headless_context();
        let window = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1_280.0, 800.0));
        let _ = ride_frame(&ctx, window, &mut app);
        app.finish_recording();

        let archive = app.config.rides_dir();
        let sidecars: Vec<PathBuf> = std::fs::read_dir(&archive)
            .expect("the archive the ride was written to")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.to_string_lossy().ends_with(".meta.json"))
            .collect();
        assert_eq!(sidecars.len(), 1, "one ride: {sidecars:?}");
        let written = std::fs::read_to_string(&sidecars[0]).expect("read the sidecar");
        let meta: crate::record::RideMeta =
            serde_json::from_str(&written).expect("parse the sidecar");
        assert!(
            meta.simulated,
            "a ride nobody rode is marked as one, so it cannot go to Strava: {written}"
        );
    }

    /// A built-in training profile starts a ride like any route does: its track is generated from
    /// the stretches, so there is no file to read and nothing that can be unreadable.
    #[test]
    fn a_training_profile_starts_a_ride() {
        for profile in crate::profiles::shipped() {
            let mut root = Root::new(
                test_config(&format!(
                    "training-{}",
                    profile.name.replace([' ', '/'], "-")
                )),
                Options {
                    sim_speed_kmh: Some(25.0),
                    ..Options::default()
                },
            );
            assert!(root.ride.is_none(), "the start screen is up");

            root.begin_profile(&profile);

            let ride = root
                .ride
                .as_ref()
                .unwrap_or_else(|| panic!("{} did not start a ride", profile.name));
            assert_eq!(ride.route_name.as_deref(), Some(profile.name.as_str()));
            assert!(
                ride.profile_ride,
                "{} has no place, so the ride view draws the distance bar",
                profile.name
            );
            assert!(
                (ride.profile.total_distance_m - profile.distance_m()).abs()
                    < profile.distance_m() * 0.01,
                "{}: the ride is {:.0} m, the profile says {:.0} m",
                profile.name,
                ride.profile.total_distance_m,
                profile.distance_m()
            );
        }
    }

    /// The two faces of the window: a route on the command line rides straight away,
    /// without it the start screen is up.
    #[test]
    fn a_route_on_the_command_line_skips_the_start_screen() {
        let options = Options {
            route: Some(fixture("alps.gpx")),
            sim_speed_kmh: Some(25.0),
            ..Options::default()
        };
        let root = Root::new(test_config("with-route"), options);
        let ride = root
            .ride
            .as_ref()
            .expect("the ride is up, no route to pick");
        assert!(!ride.profile_ride, "a file has a place, so it gets the map");

        let root = Root::new(
            test_config("without-route"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        assert!(root.ride.is_none(), "the start screen is up");
    }

    /// A route that cannot be read leaves the start screen in place — the window stays
    /// usable instead of opening a ride over a file that is not there.
    #[test]
    fn a_route_that_cannot_be_read_leaves_the_start_screen_up() {
        let options = Options {
            route: Some(PathBuf::from("/nowhere/nope.gpx")),
            sim_speed_kmh: Some(25.0),
            ..Options::default()
        };
        let root = Root::new(test_config("broken-route"), options);
        assert!(root.ride.is_none());
    }

    /// The ghost ring on the map is the best ride's position at the rider's own
    /// moving time — "where was it when I was this far into the ride?".
    #[test]
    fn the_ghost_stands_where_the_best_ride_was_at_this_moment() {
        // A straight 1000 m route whose coordinate walks with the distance, so the
        // position is checkable without a map or a window.
        let samples: Vec<ProfileSample> = (0..=10)
            .map(|i| {
                let at = i as f64 * 100.0;
                ProfileSample {
                    distance_m: at,
                    elevation_m: 100.0,
                    gradient_pct: 0.0,
                    segment: 0,
                    latlon: LatLon::new(48.0 + at / 100_000.0, 11.0),
                    elapsed_s: None,
                }
            })
            .collect();
        let profile = ElevationProfile {
            samples,
            total_distance_m: 1000.0,
            ..ElevationProfile::default()
        };
        // 1000 m in 100 s, evenly paced: one split per 100 m bin.
        let reference = RouteReference {
            route_id: "route-a".into(),
            bins: BinSplits {
                size_m: 100.0,
                count: 11,
                split_s: (0..=10).map(|i| Some(i as f64 * 10.0)).collect(),
            },
            duration_s: 100.0,
            distance_m: 1000.0,
            started_at_unix: 1_700_000_000.0,
        };
        let at = |distance_m: f64| {
            profile
                .at_distance(distance_m)
                .map(|reading| reading.latlon)
        };

        // Idle: no ghost. At 0 s the best ride is on the start dot, and a ring there
        // is noise rather than information.
        assert_eq!(
            ghost_position(Some(&reference), &profile, RideState::Idle, 0.0),
            None
        );

        // Half its time in, the best ride was halfway along: the ring stands there,
        // not at the rider's position.
        assert_eq!(
            ghost_position(Some(&reference), &profile, RideState::Running, 50.0),
            at(500.0)
        );
        // Past its own finish it waits at the finish instead of disappearing.
        assert_eq!(
            ghost_position(Some(&reference), &profile, RideState::Running, 140.0),
            at(1000.0)
        );
        // A pause freezes the ghost with the rider's clock - the comparison is over
        // moving time on both sides.
        assert_eq!(
            ghost_position(Some(&reference), &profile, RideState::Paused, 50.0),
            ghost_position(Some(&reference), &profile, RideState::Running, 50.0)
        );
        // No reference ride on this route: there is nothing to ghost.
        assert_eq!(
            ghost_position(None, &profile, RideState::Running, 50.0),
            None
        );

        // The distance the two views share - the map's ring and the distance bar's marker are drawn
        // from this one figure, so it is tested where the position is: the same moments, in metres.
        assert_eq!(
            ghost_distance(Some(&reference), RideState::Idle, 0.0),
            None,
            "nothing to show before the ride starts"
        );
        assert_eq!(
            ghost_distance(Some(&reference), RideState::Running, 50.0),
            Some(500.0)
        );
        assert_eq!(
            ghost_distance(Some(&reference), RideState::Running, 140.0),
            Some(1000.0),
            "past the reference's finish it waits at the finish"
        );
        assert_eq!(ghost_distance(None, RideState::Running, 50.0), None);
    }

    /// The line's first word is the ride's state, and every state has its own colour —
    /// that is the point of colouring them: green says riding at a glance, amber says
    /// the ride is stopped.
    #[test]
    fn every_state_gets_its_own_word_and_colour() {
        let devices = Devices::default();

        assert_eq!(state_word(RideState::Running), "riding");
        assert_eq!(state_word(RideState::Paused), "paused");
        assert_eq!(
            status_parts(&devices, false),
            Vec::<StatusPart>::new(),
            "with nothing wrong and nobody scanning, the line is empty"
        );

        // Four states, four colours. Two sharing one would make the colour useless
        // at exactly the glance it is for.
        let states = [
            RideState::Idle,
            RideState::Running,
            RideState::Paused,
            RideState::Finished,
        ];
        for (i, a) in states.iter().enumerate() {
            for b in &states[i + 1..] {
                assert_ne!(
                    state_color(*a),
                    state_color(*b),
                    "{a:?} and {b:?} wear the same colour"
                );
            }
        }

        // And the colour means something: riding is the green, idle the neutral one.
        let riding = state_color(RideState::Running);
        assert!(
            riding.g() > riding.r() && riding.g() > riding.b(),
            "riding should read green: {riding:?}"
        );
        let idle = state_color(RideState::Idle);
        assert_eq!(idle.r(), idle.g(), "idle should read neutral: {idle:?}");
    }

    /// The ride's own state is the side column's headline — right-aligned, above everything else, and cut
    /// off by a line — and it is **not** in the status line any more, which is where the app writes its
    /// faults ("zeige 'riding' (status) recht im Panel oberhalb von BEST TIME").
    #[test]
    fn the_state_is_the_side_columns_headline() {
        let mut root = Root::new(
            test_config("state-section"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let app = root.ride.take().expect("the ride is up");
        let state_now = app.engine.state();
        let word = state_word(state_now).to_string();

        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.side_panel(ui),
        );
        output.textures_delta.clear();

        let state = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == word => Some((
                    text.pos.x,
                    text.pos.y,
                    text.galley.job.sections[0].format.color,
                )),
                _ => None,
            })
            .expect("the column says what the ride is doing");

        // In the state's own colour, and at the **left** edge of the column — the same x the section under it
        // starts at, which is what makes it read as the column's own headline.
        assert_eq!(
            state.2,
            state_color(state_now),
            "the state's own colour, so a glance is enough"
        );
        let left_of = |wanted: &str| -> Option<f32> {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == wanted => Some(text.pos.x),
                    _ => None,
                })
        };
        let beneath = left_of("AHEAD").expect("the rest of the column is still drawn");
        assert!(
            (state.0 - beneath).abs() < 1.5,
            "the state starts where the column does: {:.1} against {beneath:.1}",
            state.0
        );

        // And it is a **row**, not a claim on the rest of the panel: everything that used to be in the
        // column is still there, below it. (A `with_layout` without the row around it took all the space
        // that was left — the state stood alone and the panel was empty.)
        let line_of = |wanted: &str| -> Option<f32> {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == wanted => Some(text.pos.y),
                    _ => None,
                })
        };
        for wanted in ["AHEAD", "BEST TIME"] {
            let y = line_of(wanted)
                .unwrap_or_else(|| panic!("'{wanted}' is missing: the state took the panel"));
            assert!(
                y > state.1,
                "'{wanted}' has to stand *below* the state ({y:.1} against {:.1})",
                state.1
            );
        }
    }

    /// One role dropping leaves the other two alone — the Click shell drops and
    /// reconnects every few minutes on a real ride, and that is the moment the line
    /// has to be legible.
    #[test]
    fn a_lost_device_goes_red_without_taking_the_others_with_it() {
        let mut devices = Devices::default();
        devices.joined(Role::Trainer, "KICKR CORE 4711");
        devices.joined(Role::Strap, "H6M 12345");
        devices.joined(Role::Controller, "Zwift Click v2 (right shell)");
        devices.lost(Role::Strap);
        assert_eq!(
            status_line_text(&status_parts(&devices, false)),
            "strap x",
            "the one that went away is named; the two that are fine are not"
        );

        // A session that goes down takes all three with it — and all three stay expected, so the line
        // says so instead of going quiet.
        devices.clear();
        assert_eq!(
            status_line_text(&status_parts(&devices, false)),
            "trainer x · strap x · shifter x"
        );
    }

    #[test]
    fn a_steepening_road_asks_for_an_easier_gear() {
        assert_eq!(trend_of(delta(3.0, 5.5)), ShiftTrend::Steepens);
        // 2.5 % of change, in gears worth the 0.4 % this trainer is sent: six of them, not two. The
        // count used to come from a constant of its own (1.5 %), which is the defect this test holds
        // shut: a hint that promises two taps for a road that needs six.
        assert_eq!(gears_of(delta(3.0, 5.5), 0.4), 6);
        assert_eq!(trend_of(delta(3.0, 1.0)), ShiftTrend::Eases);
        assert_eq!(gears_of(delta(3.0, 1.0), 0.4), 5);
        // A gear worth a whole percent — the config a rider can set — asks for a third of the taps.
        assert_eq!(gears_of(delta(3.0, 5.5), 1.0), 3);
        // Switched off: nothing to count.
        assert_eq!(gears_of(delta(3.0, 5.5), 0.0), 0);
    }

    /// The line the rider reads: it counts in the gears he has in his hands, and when the gears change
    /// nothing it says what the road does instead of inventing a number.
    #[test]
    fn the_advice_counts_the_gears_this_ride_sends() {
        assert_eq!(
            shift_advice(ShiftTrend::Steepens, 2.5, 0.4),
            "about 6 gears easier"
        );
        assert_eq!(
            shift_advice(ShiftTrend::Steepens, 2.5, 1.0),
            "about 3 gears easier"
        );
        assert_eq!(
            shift_advice(ShiftTrend::Eases, 0.4, 0.4),
            "about 1 gear harder"
        );
        assert_eq!(
            shift_advice(ShiftTrend::Steady, 3.0, 0.4),
            "no change needed"
        );
        assert_eq!(
            shift_advice(ShiftTrend::Steepens, 2.5, 0.0),
            "about 2.5 % steeper",
            "gears that change nothing are not counted"
        );
        assert_eq!(
            shift_advice(ShiftTrend::Eases, 2.0, 0.0),
            "about 2.0 % flatter"
        );
    }

    #[test]
    fn small_waves_are_ridden_over_rather_than_shifted_for() {
        // The complaint that led here: the hint used to call every little wave,
        // several times in a few seconds. Under the dead band it stays quiet -
        // the rider rides over it.
        assert_eq!(trend_of(delta(1.0, 1.6)), ShiftTrend::Steady);
        assert_eq!(trend_of(delta(1.0, 0.4)), ShiftTrend::Steady);
        // A change worth a gear still gets its call.
        assert_eq!(trend_of(delta(1.0, 2.5)), ShiftTrend::Steepens);
    }

    #[test]
    fn a_steady_road_asks_for_nothing() {
        assert_eq!(trend_of(delta(2.0, 2.2)), ShiftTrend::Steady);
        assert_eq!(trend_of(delta(2.0, 1.8)), ShiftTrend::Steady);
        // Beyond the dead band it counts, in both directions.
        assert_eq!(trend_of(delta(2.0, 3.5)), ShiftTrend::Steepens);
        assert_eq!(trend_of(delta(2.0, 0.5)), ShiftTrend::Eases);
    }

    #[test]
    fn a_verdict_holds_until_it_has_stood_for_a_while() {
        // The core of the fix: a change of mind too soon is refused.
        assert_eq!(
            held_trend(ShiftTrend::Steepens, ShiftTrend::Eases, -1.5, 1.0),
            ShiftTrend::Steepens,
            "one second in, the call must stand"
        );
        // ... but not forever.
        assert_eq!(
            held_trend(
                ShiftTrend::Steepens,
                ShiftTrend::Eases,
                -1.5,
                SHIFT_HOLD_S + 0.1
            ),
            ShiftTrend::Eases
        );
        // A big change cuts the hold short: a ramp starting is worth interrupting
        // for.
        assert_eq!(
            held_trend(
                ShiftTrend::Steepens,
                ShiftTrend::Eases,
                -SHIFT_ESCAPE_PCT,
                0.5
            ),
            ShiftTrend::Eases
        );
        // And a verdict that still agrees with the road is never disturbed.
        assert_eq!(
            held_trend(ShiftTrend::Steady, ShiftTrend::Steady, 0.2, 0.1),
            ShiftTrend::Steady
        );
    }

    #[test]
    fn the_hint_cannot_change_its_mind_three_times_in_three_seconds() {
        // Three seconds of a signal that flips across the dead band every frame.
        // This is the report that started it: 3-5 recommendations in 3 s is not a
        // hint, it is noise.
        let dt = 1.0 / 30.0;
        let mut memory = ShiftMemory::new(0.0);
        let mut changes = 0;
        let mut t = 0.0;
        while t < 3.0 {
            let delta = if ((t * 30.0) as i32) % 2 == 0 {
                1.4
            } else {
                -1.4
            };
            let before = memory.trend;
            memory.update(delta, dt, t);
            if memory.trend != before {
                changes += 1;
            }
            t += dt;
        }
        assert!(changes <= 1, "the hint changed {changes} times in 3 s");
    }

    /// Drive a profile at 30 km/h and count how often the shown verdict moves —
    /// with the hold, and what it would have done without it. Returns
    /// `(held changes, raw changes, seconds)`.
    fn verdict_changes(profile: &ElevationProfile) -> (i32, i32, f64) {
        let dt = 1.0 / 30.0;
        let speed_mps = 30_000.0 / 3600.0; // 30 km/h
        let mut position = 0.0;
        let mut t = 0.0;
        let mut memory = ShiftMemory::new(0.0);
        let mut changes = 0;
        let mut raw_trend = ShiftTrend::Steady;
        let mut raw_changes = 0;
        while position < profile.total_distance_m {
            let now_pct =
                mean_gradient_between(profile, (position - SHIFT_LOOKBACK_M).max(0.0), position)
                    .expect("a gradient behind the wheels");
            let near = (position + SHIFT_LOOKAHEAD_NEAR_M).min(profile.total_distance_m);
            let far = (position + SHIFT_LOOKAHEAD_FAR_M).min(profile.total_distance_m);
            let ahead_pct = if far > near {
                mean_gradient_between(profile, near, far).expect("a gradient ahead")
            } else {
                now_pct
            };
            let delta = ahead_pct - now_pct;
            let raw = trend_of(delta);
            if raw != raw_trend {
                raw_changes += 1;
                raw_trend = raw;
            }
            let before = memory.trend;
            memory.update(delta, dt, t);
            if memory.trend != before {
                changes += 1;
            }
            t += dt;
            position += speed_mps * dt;
        }
        (changes, raw_changes, t)
    }

    /// How often the verdict moved as the window computed it *before* this change:
    /// "now" read at a single point, "ahead" the mean over the next 150 m, a 0.4 %
    /// dead band and no holding at all.
    ///
    /// Kept here so the improvement can be counted instead of asserted.
    fn legacy_verdict_changes(profile: &ElevationProfile) -> i32 {
        const LEGACY_LOOKAHEAD_M: f64 = 150.0;
        const LEGACY_DEADBAND_PCT: f64 = 0.4;
        let dt = 1.0 / 30.0;
        let speed_mps = 30_000.0 / 3600.0;
        let mut position = 0.0;
        let mut trend = ShiftTrend::Steady;
        let mut changes = 0;
        while position < profile.total_distance_m {
            let Some(now) = profile.at_distance(position) else {
                break;
            };
            let mut sum = 0.0;
            let mut counted = 0.0;
            for step in 1..=6 {
                let distance = position + LEGACY_LOOKAHEAD_M * step as f64 / 6.0;
                if let Some(reading) = profile.at_distance(distance) {
                    sum += reading.gradient_pct;
                    counted += 1.0;
                }
            }
            if counted == 0.0 {
                break;
            }
            let delta = sum / counted - now.gradient_pct;
            let wanted = if delta >= LEGACY_DEADBAND_PCT {
                ShiftTrend::Steepens
            } else if delta <= -LEGACY_DEADBAND_PCT {
                ShiftTrend::Eases
            } else {
                ShiftTrend::Steady
            };
            if wanted != trend {
                changes += 1;
                trend = wanted;
            }
            position += speed_mps * dt;
        }
        changes
    }

    #[test]
    fn the_verdict_keeps_its_promise_on_a_real_route() {
        // The report came from a real ride, so the check runs on a real route:
        // drive the alpine fixture and count how often the shown verdict moves.
        // It may never move more often than the hold allows — that is the whole
        // promise, and this is where it is measured rather than claimed.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/alps.gpx");
        let route = crate::route::load::load(&path).expect("loading the fixture");
        let profile = ElevationProfile::from_route(&route, &crate::config::Profile::default());
        assert!(
            profile.total_distance_m > 2000.0,
            "the fixture is too short to say anything"
        );

        let (changes, raw_changes, t) = verdict_changes(&profile);
        let allowed = (t / SHIFT_HOLD_S).floor() as i32 + 1;
        println!(
            "clean: {changes} verdict changes in {t:.0} s ({:.0} m); \
             {raw_changes} without the hold",
            profile.total_distance_m
        );
        assert!(
            changes <= allowed,
            "{changes} changes in {t:.0} s of riding (allowed {allowed})"
        );
        // ... and not silence either: the road does change under the wheels.
        assert!(changes >= 1, "the hint said nothing on a whole route");

        // The fixture is synthetic and therefore clean — which is exactly why it
        // does not reproduce the flapping by itself. A recorded ride is not clean:
        // a metre of wobble on the height (about what a barometric trace carries)
        // and the gradient noise that comes with it is the signal the complaint was
        // about, so the promise has to hold on *that* too.
        let mut noisy = profile.clone();
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        for sample in &mut noisy.samples {
            // xorshift: deterministic, so these numbers never move.
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let unit = (seed % 2001) as f64 / 1000.0 - 1.0; // -1.0 ..= 1.0
            sample.elevation_m += unit;
            sample.gradient_pct += unit * 1.2;
        }
        let (noisy_changes, noisy_raw, noisy_t) = verdict_changes(&noisy);
        let noisy_allowed = (noisy_t / SHIFT_HOLD_S).floor() as i32 + 1;
        let legacy = legacy_verdict_changes(&noisy);
        println!(
            "noisy: {noisy_changes} verdict changes in {noisy_t:.0} s now, \
             {legacy} as it was ({noisy_raw} raw)"
        );
        assert!(
            noisy_changes <= noisy_allowed,
            "{noisy_changes} changes in {noisy_t:.0} s of riding (allowed {noisy_allowed})"
        );
        // This is the actual complaint, counted: the old reading followed the
        // noise, the new one follows the road.
        assert!(
            legacy > noisy_changes * 3,
            "the hint has to be much calmer than it was: {legacy} against {noisy_changes}"
        );
    }

    #[test]
    fn the_colour_runs_from_green_at_the_bottom_to_red_at_the_top() {
        let easy = grade_colour(SHIFT_BAR_MIN_PCT);
        let hard = grade_colour(SHIFT_BAR_MAX_PCT);
        assert!(easy.g() > easy.r(), "a descent should read green: {easy:?}");
        assert!(hard.r() > hard.g(), "a wall should read red: {hard:?}");

        // Green only ever falls along the scale, so the bar cannot read
        // "easier" further up than it does lower down.
        let mut last = 255;
        for step in 0..=20 {
            let pct =
                SHIFT_BAR_MIN_PCT + (SHIFT_BAR_MAX_PCT - SHIFT_BAR_MIN_PCT) * step as f64 / 20.0;
            let green = grade_colour(pct).g();
            assert!(green <= last, "green rose again at {pct:.1} %");
            last = green;
        }

        // Off the ends it clamps instead of wrapping round.
        assert_eq!(grade_colour(99.0), hard);
        assert_eq!(grade_colour(-99.0), easy);
    }

    /// The finish line: what the ride came to, and nothing that pretends to be a
    /// measurement. A ride without a strap or without a power meter gets a
    /// shorter line, not zeroes.
    #[test]
    fn the_finish_line_leaves_out_what_the_ride_never_had() {
        let full = RideSummary {
            samples: 1200,
            avg_power_w: Some(199.6),
            max_power_w: Some(310),
            avg_cadence_rpm: Some(85.0),
            avg_heart_rate_bpm: Some(142.4),
            max_heart_rate_bpm: Some(158),
            ascent_m: 120.4,
        };
        assert_eq!(
            summary_line(Units::Metric, &full),
            "avg 200 W · max 310 W · avg 142 bpm · max 158 bpm · 120 m up"
        );
        assert_eq!(
            summary_line(Units::Imperial, &full),
            "avg 200 W · max 310 W · avg 142 bpm · max 158 bpm · 395 ft up"
        );

        let no_strap = RideSummary {
            avg_heart_rate_bpm: None,
            max_heart_rate_bpm: None,
            ..full.clone()
        };
        assert_eq!(
            summary_line(Units::Metric, &no_strap),
            "avg 200 W · max 310 W · 120 m up"
        );

        let nothing = RideSummary::default();
        assert_eq!(summary_line(Units::Metric, &nothing), "");
    }
    /// The commands that ask a window for a **geometry of its own** — a size or a place. The ones that are not
    /// here matter as much: `MaxInnerSize(INFINITY)` is *letting go* of a ceiling, and a state request is not a
    /// geometry at all. A client size request is what takes a window out of a state of the desktop's, so the
    /// two must never travel in the same batch.
    fn geometry_commands(commands: &[egui::ViewportCommand]) -> Vec<String> {
        commands
            .iter()
            .filter_map(|command| match command {
                egui::ViewportCommand::InnerSize(size) => Some(format!("InnerSize({size:?})")),
                egui::ViewportCommand::MaxInnerSize(size) if size.is_finite() => {
                    Some(format!("MaxInnerSize({size:?})"))
                }
                egui::ViewportCommand::OuterPosition(pos) => {
                    Some(format!("OuterPosition({pos:?})"))
                }
                _ => None,
            })
            .collect()
    }

    /// One frame of the ride view, with the window (and what the app asked the window manager for)
    /// handed back to the test.
    struct Frame {
        rects: Vec<egui::epaint::RectShape>,
        /// Every line the frame drew — a playhead, a road's edge, a table's rule.
        segments: Vec<(egui::Pos2, egui::Pos2, egui::Stroke)>,
        /// Every **stroked** circle, as `(centre, radius, colour)` — the reference ride's ring, which is
        /// the one mark on these views that is drawn as a ring rather than as a line or a filled dot. The
        /// rider's own positions are filled circles and are not in here.
        rings: Vec<(egui::Pos2, f32, egui::Color32)>,
        /// Every piece of writing, as the box it takes up: what a test can hang "this stands under
        /// that" on without guessing at a constant.
        texts: Vec<egui::Rect>,
        commands: Vec<egui::ViewportCommand>,
    }

    fn ride_frame(ctx: &egui::Context, rect: egui::Rect, app: &mut RustbikeApp) -> Frame {
        ride_frame_state(ctx, rect, app, false, |_| {})
    }

    /// One frame of the ride view in a window the compositor reports as **maximized** or not.
    fn ride_frame_state(
        ctx: &egui::Context,
        rect: egui::Rect,
        app: &mut RustbikeApp,
        maximized: bool,
        switch: impl FnOnce(&mut RustbikeApp),
    ) -> Frame {
        ride_frame_window(ctx, rect, app, maximized, false, switch)
    }

    /// One frame of the ride view in a window the compositor reports as maximized and/or fullscreen — the two
    /// states a size request cannot win against, and so the states a mode switch has to leave and to ask back.
    ///
    /// `switch` runs inside the frame, before the drawing: that is where a key press sits, and a mode switch
    /// reads the window's state from the very pass it happens in.
    fn ride_frame_window(
        ctx: &egui::Context,
        rect: egui::Rect,
        app: &mut RustbikeApp,
        maximized: bool,
        fullscreen: bool,
        switch: impl FnOnce(&mut RustbikeApp),
    ) -> Frame {
        // `run_ui`'s closure may be called more than once, so the one-shot `switch` is taken by the first
        // call — which is the one that draws.
        let mut switch = Some(switch);
        let mut output = ctx.run_ui(
            egui::RawInput {
                // Only `screen_rect`, which is what eframe fills: no `inner_rect`, because the
                // compositor does not report one on Wayland (that was the bug). `maximized` is what
                // `egui-winit` fills from the window's own report every pass.
                screen_rect: Some(rect),
                viewports: std::iter::once((
                    egui::ViewportId::ROOT,
                    egui::ViewportInfo {
                        maximized: Some(maximized),
                        fullscreen: Some(fullscreen),
                        ..Default::default()
                    },
                ))
                .collect(),
                ..Default::default()
            },
            |ui| {
                if let Some(switch) = switch.take() {
                    switch(app);
                }
                app.draw(ui);
            },
        );
        output.textures_delta.clear();
        Frame {
            rects: output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(shape) => Some(shape.clone()),
                    _ => None,
                })
                .collect(),
            segments: output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::LineSegment { points, stroke } => {
                        Some((points[0], points[1], *stroke))
                    }
                    _ => None,
                })
                .collect(),
            rings: output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Circle(circle) if circle.stroke.width > 0.0 => {
                        Some((circle.center, circle.radius, circle.stroke.color))
                    }
                    _ => None,
                })
                .collect(),
            texts: output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => {
                        Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                    }
                    _ => None,
                })
                .collect(),
            commands: output
                .viewport_output
                .values()
                .flat_map(|viewport| viewport.commands.iter().cloned())
                .collect(),
        }
    }

    /// The strip paints its own background before deciding whether it has room for anything; its height
    /// is therefore the panel's height, and the tallest one of those is the strip.
    fn strip_height(frame: &Frame) -> f32 {
        frame
            .rects
            .iter()
            .filter(|shape| shape.fill == egui::Color32::from_gray(28))
            .map(|shape| shape.rect.height())
            .fold(0.0f32, f32::max)
    }

    /// The minimum sizes the app asked for: a *constraint* the compositor has to enforce, unlike a
    /// plain size request, which it may hold back.
    fn min_sizes(frame: &Frame) -> Vec<egui::Vec2> {
        frame
            .commands
            .iter()
            .filter_map(|command| match command {
                egui::ViewportCommand::MinInnerSize(size) => Some(*size),
                _ => None,
            })
            .collect()
    }

    fn asked_sizes(frame: &Frame) -> Vec<egui::Vec2> {
        frame
            .commands
            .iter()
            .filter_map(|command| match command {
                egui::ViewportCommand::InnerSize(size) => Some(*size),
                _ => None,
            })
            .collect()
    }

    /// The maximum sizes the app asked for. `INFINITY` is how it lets the ceiling go again.
    fn max_sizes(frame: &Frame) -> Vec<egui::Vec2> {
        frame
            .commands
            .iter()
            .filter_map(|command| match command {
                egui::ViewportCommand::MaxInnerSize(size) => Some(*size),
                _ => None,
            })
            .collect()
    }

    /// Entering the HUD shrinks the window, and that request needs repeating too — it was only ever
    /// re-asked while the window was **smaller** than the mode wanted, so a rider starting in the
    /// normal mode and pressing `t` kept his full window ("bleibt die Fenstergröße so, wie das
    /// normal-fenster"). Both directions are the same hint to the compositor; the direction only
    /// decides which constraint enforces it. And the ceiling has to be let go of again, or the rider
    /// could never make the HUD bigger by hand.
    #[test]
    fn entering_the_hud_keeps_asking_for_the_smaller_window() {
        let mut root = Root::new(
            test_config("hud-shrink"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = crate::ui::style::headless_context();
        let big = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1600.0, 900.0));
        let hud = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(app.config.ui.overlay_width, app.config.ui.overlay_height),
        );

        let _ = ride_frame(&ctx, big, &mut app);
        app.set_overlay(&ctx, true);

        // The window is still the big one: ask for the HUD's size and cap the window at it.
        let first = ride_frame(&ctx, big, &mut app);
        assert!(
            asked_sizes(&first).contains(&hud.size()),
            "entering the HUD asks for its size: {:?}",
            asked_sizes(&first)
        );
        assert_eq!(
            max_sizes(&first).last(),
            Some(&hud.size()),
            "a mode that needs a smaller window constrains with a max: {:?}",
            max_sizes(&first)
        );

        // And one frame is not the end of it: the compositor may hold a size request back.
        let second = ride_frame(&ctx, big, &mut app);
        assert!(
            asked_sizes(&second).contains(&hud.size()),
            "the app keeps asking while the window is still big: {:?}",
            asked_sizes(&second)
        );
        assert_eq!(
            max_sizes(&second).last(),
            Some(&hud.size()),
            "and keeps the ceiling up: {:?}",
            max_sizes(&second)
        );

        // The window is the HUD's size now: nothing is asked for any more, and the ceiling is let go
        // of — otherwise the rider could not size the HUD himself.
        let arrived = ride_frame(&ctx, hud, &mut app);
        assert!(
            asked_sizes(&arrived).is_empty(),
            "no more asking once it is where the mode wants it: {:?}",
            asked_sizes(&arrived)
        );
        assert_eq!(
            max_sizes(&arrived).last(),
            Some(&egui::Vec2::INFINITY),
            "the ceiling is let go: {:?}",
            max_sizes(&arrived)
        );

        // A window that never shrank is not a HUD size, so it is not remembered as one: that would
        // open the next HUD as the full window and write it into the config on the way out.
        let mut root = Root::new(
            test_config("hud-shrink-stuck"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut stuck = root.ride.take().expect("the ride is up");
        let ctx = crate::ui::style::headless_context();
        let _ = ride_frame(&ctx, big, &mut stuck);
        stuck.set_overlay(&ctx, true);
        for _ in 0..40 {
            let _ = ride_frame(&ctx, big, &mut stuck);
        }
        let before = stuck.config.ui.overlay_width;
        stuck.set_overlay(&ctx, false);
        assert_eq!(
            stuck.config.ui.overlay_width, before,
            "the big window is not the HUD's size, so nothing about it is written to the config"
        );
    }

    /// A **maximized** window cannot be resized by asking: the state wins and the compositor ignores the
    /// size — which is why the HUD used to come up in the work area's size ("wenn ich mein hauptfenster in
    /// den Full-Screen mode bringe ... und dann in den HUD mit 't' wechsle, wird diese Größe auch für das HUD
    /// verwendet ... wenn ich stattdessen mein fenster kleiner als die arbeitsfläche habe ... passte es").
    /// So the HUD leaves the state, and the way back asks for the state the rider had.
    #[test]
    fn the_hud_leaves_a_maximized_window_and_the_way_back_asks_for_it_again() {
        let mut root = Root::new(
            test_config("hud-maximized"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = crate::ui::style::headless_context();
        let work_area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1920.0, 1040.0));
        let hud = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(app.config.ui.overlay_width, app.config.ui.overlay_height),
        );

        // He has the window at the whole work area, and presses `t` — the switch happens inside a frame whose
        // window is maximized, which is the state the app has to read.
        let _ = ride_frame_state(&ctx, work_area, &mut app, true, |_| {});
        let switching = ride_frame_state(&ctx, work_area, &mut app, true, |app| {
            app.set_overlay(&ctx, true);
        });
        assert!(
            switching
                .commands
                .contains(&egui::ViewportCommand::Maximized(false)),
            "a maximized window has to be unmaximized before a smaller size can land: {:?}",
            switching.commands
        );
        assert!(
            asked_sizes(&switching).contains(&hud.size()),
            "and the HUD's size is asked for in the same breath: {:?}",
            asked_sizes(&switching)
        );

        // The compositor may hold that back too, so it is asked again as long as the window is maximized.
        let insisting = ride_frame_state(&ctx, work_area, &mut app, true, |_| {});
        assert!(
            insisting
                .commands
                .contains(&egui::ViewportCommand::Maximized(false)),
            "the state is asked for like the size is, while it is still the wrong one: {:?}",
            insisting.commands
        );

        // A window manager may take the *size* and keep the state. Then the window is small, unmovable (a
        // maximized window does not answer a move hand-over — "das HUD lässt sich jetzt aber nicht mehr via
        // Maus verschieben") and walks a little on every switch — so the state is asked for on its own, and
        // the mode has not arrived while it is wrong.
        let small_but_maximized = ride_frame_state(&ctx, hud, &mut app, true, |_| {});
        assert!(
            small_but_maximized
                .commands
                .contains(&egui::ViewportCommand::Maximized(false)),
            "a HUD the size of the HUD but still maximized is asked to leave the state: {:?}",
            small_but_maximized.commands
        );
        assert!(
            !small_but_maximized.commands.iter().any(|command| matches!(
                command,
                egui::ViewportCommand::InnerSize(_) | egui::ViewportCommand::MaxInnerSize(_)
            )),
            "a window that is the size the mode wants is not resized again just for the state: {:?}",
            small_but_maximized.commands
        );

        // It gives in: the window is small and no longer maximized, and nothing about the state is asked for.
        let settled = ride_frame_state(&ctx, hud, &mut app, false, |_| {});
        assert!(
            !settled
                .commands
                .contains(&egui::ViewportCommand::Maximized(false)),
            "nothing left to leave: {:?}",
            settled.commands
        );

        // Going back asks for the size *and* the state he had: a trip into the HUD does not cost him his
        // window.
        let _ = ride_frame_state(&ctx, hud, &mut app, false, |_| {});
        let back = ride_frame_state(&ctx, hud, &mut app, false, |app| {
            app.set_overlay(&ctx, false);
        });
        assert!(
            back.commands
                .contains(&egui::ViewportCommand::Maximized(true)),
            "the way back asks for the state the rider had: {:?}",
            back.commands
        );
        assert!(
            geometry_commands(&back.commands).is_empty(),
            "and no geometry with it: a client size request is what takes a window out of the state: {:?}",
            geometry_commands(&back.commands)
        );
        assert!(
            !back
                .commands
                .contains(&egui::ViewportCommand::OuterPosition(egui::pos2(
                    50.0, 50.0
                ))),
            "and *not* for a place: the maximized state owns the geometry on this way back: {:?}",
            back.commands
        );
        // A window that was never maximized is never maximized by the app: that state is the rider's.
        let mut root = Root::new(
            test_config("hud-not-maximized"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut plain = root.ride.take().expect("the ride is up");
        let ctx = crate::ui::style::headless_context();
        let plain_rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0));
        let _ = ride_frame_state(&ctx, plain_rect, &mut plain, false, |_| {});
        plain.set_overlay(&ctx, true);
        let _ = ride_frame_state(&ctx, plain_rect, &mut plain, false, |_| {});
        let out = ride_frame_state(&ctx, hud, &mut plain, false, |plain| {
            plain.set_overlay(&ctx, false);
        });
        assert!(
            !out.commands
                .contains(&egui::ViewportCommand::Maximized(true)),
            "a window that was not maximized is not maximized by us: {:?}",
            out.commands
        );
        assert!(
            !out.commands
                .contains(&egui::ViewportCommand::Fullscreen(true)),
            "and a window that was not fullscreen is not made fullscreen by us: {:?}",
            out.commands
        );
    }

    /// The gear stands at the **right end** of the telemetry row: it is the one value the rider changes while
    /// riding, and he asked for it there ("die Ganganzeige nach ganz rechts verschieben").
    #[test]
    fn the_gear_stands_at_the_right_end_of_the_telemetry_row() {
        let mut root = Root::new(
            test_config("telemetry-gear-right"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let app = root.ride.take().expect("the ride is up");
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 300.0),
                )),
                ..Default::default()
            },
            |ui| app.telemetry_bar(ui),
        );
        output.textures_delta.clear();

        let left_of = |wanted: &str| -> Option<f32> {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == wanted => Some(text.pos.x),
                    _ => None,
                })
        };
        let gear = left_of("Gear").expect("the row names the gear");
        for other in [
            "Time", "Distance", "Speed", "Power", "Cadence", "HR", "Grade",
        ] {
            let x = left_of(other).unwrap_or_else(|| panic!("'{other}' is missing from the row"));
            assert!(
                x < gear,
                "'{other}' stands at {x:.1}, the gear at {gear:.1}: the gear has to be the rightmost"
            );
        }
        // And the gear keeps the one value that catches the eye: the amber, drawn beside its own name.
        let emphasised = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text)
                    if text.galley.job.sections[0].format.color == crate::ui::style::AMBER
                        && !text.galley.text().trim().is_empty()
                        && text.pos.x > 1.0 =>
                {
                    Some(text.pos.x)
                }
                _ => None,
            })
            .collect::<Vec<f32>>();
        assert_eq!(
            emphasised.len(),
            1,
            "one value is written in the amber: {emphasised:?}"
        );
        // It stands in the gear's own column — the last one, which starts at the label.
        assert!(
            emphasised[0] + 1.0 >= gear,
            "and it is the gear's, in the rightmost column: {} against {gear}",
            emphasised[0]
        );
    }

    /// A window taller than the screen loses its foot — and with it the row of buttons every page keeps
    /// there. His finding on a Mac with a small monitor: the controls in the foot were not visible any more,
    /// because the window was as big as the screen and the title bar pushed its bottom edge under the desktop.
    #[test]
    fn a_window_bigger_than_the_screen_is_made_to_fit() {
        // A 1440x900 screen: the desktop's own room comes off, and 1920x1080 becomes 1392x804.
        assert_eq!(
            window_that_fits(egui::vec2(1440.0, 900.0), egui::vec2(1920.0, 1080.0)),
            Some(egui::vec2(1392.0, 804.0))
        );
        // A screen that is exactly the window's size still costs the title bar and the dock — this is the
        // case that eframe's own clamp to the monitor leaves broken.
        assert_eq!(
            window_that_fits(egui::vec2(1920.0, 1080.0), egui::vec2(1920.0, 1080.0)),
            Some(egui::vec2(1872.0, 984.0))
        );
        // A big screen: nothing to do, and a window that already fits is the rider's.
        assert_eq!(
            window_that_fits(egui::vec2(2560.0, 1440.0), egui::vec2(1920.0, 1080.0)),
            None
        );
        assert_eq!(
            window_that_fits(egui::vec2(1440.0, 900.0), egui::vec2(1280.0, 720.0)),
            None
        );
        // A screen below the app's minimum: the floor is that minimum, and the compositor clamps the rest.
        assert_eq!(
            window_that_fits(egui::vec2(1024.0, 600.0), egui::vec2(1920.0, 1080.0)),
            Some(MIN_WINDOW)
        );
    }

    /// The same for the **other** state that holds a window at a size of its own: fullscreen, which the rider
    /// makes in the desktop (so the app never asked for it — but `winit` reports it from the compositor's own
    /// configure, so it can be read, left, and given back). His report: "wandert bei fullscreen jedesmal weiter
    /// raus, bis es weg ist".
    #[test]
    fn the_hud_leaves_a_fullscreen_window_and_the_way_back_asks_for_it_again() {
        let mut root = Root::new(
            test_config("hud-fullscreen"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = crate::ui::style::headless_context();
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(2560.0, 1412.0));
        let hud = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(app.config.ui.overlay_width, app.config.ui.overlay_height),
        );

        // He puts the window fullscreen in the desktop, then presses `t`.
        let _ = ride_frame_window(&ctx, screen, &mut app, false, true, |_| {});
        let switching = ride_frame_window(&ctx, screen, &mut app, false, true, |app| {
            app.set_overlay(&ctx, true);
        });
        assert!(
            switching
                .commands
                .contains(&egui::ViewportCommand::Fullscreen(false)),
            "the HUD has to leave the fullscreen state to be small at all: {:?}",
            switching.commands
        );
        assert!(
            asked_sizes(&switching).contains(&hud.size()),
            "and asks for its size in the same breath: {:?}",
            asked_sizes(&switching)
        );

        // The desktop may take the size and keep the state: then the state is what is asked for, on its own,
        // and the window is not resized for it.
        let small_but_fullscreen = ride_frame_window(&ctx, hud, &mut app, false, true, |_| {});
        assert!(
            small_but_fullscreen
                .commands
                .contains(&egui::ViewportCommand::Fullscreen(false)),
            "a HUD of the HUD's size but still fullscreen is asked to leave it: {:?}",
            small_but_fullscreen.commands
        );
        assert!(
            !small_but_fullscreen.commands.iter().any(|command| matches!(
                command,
                egui::ViewportCommand::InnerSize(_) | egui::ViewportCommand::MaxInnerSize(_)
            )),
            "and a window that is the right size is not resized again for the state: {:?}",
            small_but_fullscreen.commands
        );

        // Out of it, small, and nothing asked for any more.
        let settled = ride_frame_window(&ctx, hud, &mut app, false, false, |_| {});
        assert!(
            !settled
                .commands
                .contains(&egui::ViewportCommand::Fullscreen(false)),
            "nothing left to leave: {:?}",
            settled.commands
        );

        // And the way back gives him his fullscreen window back, because the state could be *read* when the HUD
        // took the window over. A state the app cannot read could not be given back.
        let _ = ride_frame_window(&ctx, hud, &mut app, false, false, |_| {});
        let back = ride_frame_window(&ctx, hud, &mut app, false, false, |app| {
            app.set_overlay(&ctx, false);
        });
        assert!(
            back.commands
                .contains(&egui::ViewportCommand::Fullscreen(true)),
            "the way back asks for the fullscreen he had: {:?}",
            back.commands
        );
        // This is the bug his report named ("dann sind mehrere t's notwendig, bis ich wieder ein fullscreen
        // window bekomme"): the same batch carried our own size request, which is what takes a window *out* of
        // a state of the desktop's — so the fullscreen was undone in the breath that asked for it, and the
        // desktop restored a geometry on the way, which is the walking.
        assert!(
            geometry_commands(&back.commands).is_empty(),
            "and no size and no corner with it: {:?}",
            geometry_commands(&back.commands)
        );
    }

    /// A mode switch asks for its floor, its state, its frame state, its title and its size — and nothing
    /// else, **once**. Two things this pins, both learned from a real report:
    ///
    /// * the same `InnerSize` was sent twice in the switch frame (once by the switch, once by the loop that
    ///   repeats and constrains it), and a compositor that applies a size again is free to re-decide where
    ///   the window goes with it — the rider's window walked a little with every switch;
    /// * once the window *is* where the mode wants it, the app asks for **nothing at all** while riding: no
    ///   size, no constraint, no state. Anything asked for here is a chance for the compositor to move the
    ///   window, and the app cannot even see the position on Wayland to notice.
    #[test]
    fn a_mode_switch_asks_once_and_a_settled_mode_asks_for_nothing() {
        let mut root = Root::new(
            test_config("settled-asks-nothing"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        let ctx = crate::ui::style::headless_context();
        let big = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1272.0, 688.0));
        let hud = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(app.config.ui.overlay_width, app.config.ui.overlay_height),
        );

        // Every command that is about the window, as opposed to egui's own housekeeping (a `SetTheme` on the
        // first frame, and the like).
        let window_commands = |commands: &[egui::ViewportCommand]| -> Vec<String> {
            commands
                .iter()
                .filter(|command| {
                    matches!(
                        command,
                        egui::ViewportCommand::InnerSize(_)
                            | egui::ViewportCommand::MinInnerSize(_)
                            | egui::ViewportCommand::MaxInnerSize(_)
                            | egui::ViewportCommand::OuterPosition(_)
                            | egui::ViewportCommand::Maximized(_)
                            | egui::ViewportCommand::Decorations(_)
                            | egui::ViewportCommand::WindowLevel(_)
                            | egui::ViewportCommand::Title(_)
                            | egui::ViewportCommand::MousePassthrough(_)
                            | egui::ViewportCommand::StartDrag
                    )
                })
                .map(|command| format!("{command:?}"))
                .collect()
        };

        // The ride itself asks for nothing.
        let idle = ride_frame(&ctx, big, &mut app);
        assert!(
            window_commands(&idle.commands).is_empty(),
            "an idle frame: {:?}",
            window_commands(&idle.commands)
        );

        app.set_overlay(&ctx, true);
        let switching = ride_frame(&ctx, big, &mut app);
        assert_eq!(
            switching
                .commands
                .iter()
                .filter(|command| matches!(command, egui::ViewportCommand::InnerSize(_)))
                .count(),
            1,
            "the switch frame asks for its size once, not twice: {:?}",
            switching.commands
        );

        // The HUD has its size: the app has nothing left to ask for, and says nothing about the window
        // while the rider rides.
        let _ = ride_frame(&ctx, hud, &mut app);
        let settled = ride_frame(&ctx, hud, &mut app);
        assert!(
            window_commands(&settled.commands).is_empty(),
            "a settled HUD asks for nothing about the window: {:?}",
            window_commands(&settled.commands)
        );

        // And the way back asks for its size once as well — and for the fixed corner, because this window is
        // in no state of the desktop's own, so the geometry is the app's to ask for.
        app.set_overlay(&ctx, false);
        let back = ride_frame(&ctx, hud, &mut app);
        assert_eq!(
            back.commands
                .iter()
                .filter(|command| matches!(command, egui::ViewportCommand::InnerSize(_)))
                .count(),
            1,
            "the way back asks for its size once: {:?}",
            back.commands
        );
        assert!(
            back.commands
                .contains(&egui::ViewportCommand::OuterPosition(egui::pos2(
                    50.0, 50.0
                ))),
            "and for the fixed corner, so a drifting window manager cannot walk it out: {:?}",
            back.commands
        );
    }

    /// A ride that ends in the HUD **gives the window back**: the finish asks whether the ride is kept, and a
    /// box is not answered in the HUD — it is small, borderless, and with `overlay_passthrough` it does not take
    /// the mouse at all. The rider's report: "wenn die Fahrt im HUD-View beendet wird, muss in den Fenstermodus
    /// zurückgesprungen werden, damit man den Dialog bedienen kann".
    #[test]
    fn the_ride_ending_in_the_hud_gives_the_window_back() {
        let mut root = Root::new(
            test_config("hud-ride-ends"),
            Options {
                sim_speed_kmh: Some(25.0),
                overlay: true,
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        assert!(app.overlay, "the ride starts in the HUD");

        let ctx = crate::ui::style::headless_context();
        let full = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1600.0, 900.0));
        let hud = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(app.config.ui.overlay_width, app.config.ui.overlay_height),
        );
        // The HUD is up, the window is the HUD's, and nothing is asked of it.
        let _ = ride_frame(&ctx, hud, &mut app);
        assert!(app.overlay);

        // The ride ends — by hand (`e`), or because the route ran out. The engine says so at once; the question
        // whether the ride is kept comes with the next frame.
        app.engine.finish();
        let back = ride_frame(&ctx, full, &mut app);
        assert!(
            app.dialog.is_some(),
            "the finish asks whether the ride is kept"
        );
        assert!(!app.overlay, "the HUD gives the window back for the box");
        assert!(
            back.commands
                .contains(&egui::ViewportCommand::Decorations(true)),
            "and the window is decorated again, the way the full view wears it: {:?}",
            back.commands
        );
        assert!(
            !back
                .commands
                .iter()
                .any(|command| matches!(command, egui::ViewportCommand::MousePassthrough(true))),
            "with the mouse back: a box in a click-through window cannot be pressed: {:?}",
            back.commands
        );
    }

    /// And the other direction of the same rule: the HUD is **not** entered while a box is up. `t` is the key
    /// the rider would press, and it must not put a question into a window that cannot answer it.
    #[test]
    fn the_hud_is_not_entered_while_a_box_is_up() {
        let mut root = Root::new(
            test_config("hud-box-up"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        assert!(!app.overlay);

        let ctx = crate::ui::style::headless_context();
        let full = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1600.0, 900.0));

        // A box is standing: the same one the end of a ride raises.
        app.dialog = Some((
            crate::ui::dialog::Dialog::question("Save ride?", "5.05 km in 1:41", "OK", "Discard"),
            Ask::Save,
        ));
        let asked = ride_frame(&ctx, full, &mut app);
        assert!(
            app.dialog.is_some(),
            "the box is up: {:?}",
            asked.commands.len()
        );

        // `t`, and the HUD stays away.
        app.set_overlay(&ctx, true);
        assert!(
            !app.overlay,
            "a box is not answered in the HUD, so the HUD is not entered while one is up"
        );
    }

    /// A ride does **not** announce itself: whether now is the time is asked on the page the route was
    /// picked on. What a finished ride does ask is whether it should be kept — "save ride?" — with the
    /// numbers the rider is deciding about, and only the affirmative answer writes it out.
    #[test]
    fn a_finished_ride_asks_whether_it_should_be_kept() {
        let mut root = Root::new(
            test_config("ride-save-ask"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        assert!(app.dialog.is_none(), "a ride that is running is not news");

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let frame = |app: &mut RustbikeApp, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| app.draw(ui),
            );
            output.textures_delta.clear();
            output
        };
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };

        // `e` ends the ride; the question is raised by the frame after the engine says it is over, and the
        // box is filled in the frame after that. Nothing is written on the way.
        let _ = frame(&mut app, key(egui::Key::E));
        assert_eq!(app.engine.state(), RideState::Finished);
        let _ = frame(&mut app, vec![]);
        assert!(
            app.dialog.is_some(),
            "the ride asks whether it should be kept"
        );
        let _ = frame(&mut app, vec![]);
        let output = frame(&mut app, vec![]);
        assert!(says(&output, "Save ride?"), "the question is drawn");
        assert!(says(&output, "km in"), "with the numbers it is about");
        assert!(
            !says(&output, "Ride saved"),
            "and nothing has been written yet"
        );

        // OK writes it out and says where.
        let _ = frame(&mut app, key(egui::Key::Enter));
        let _ = frame(&mut app, vec![]);
        let output = frame(&mut app, vec![]);
        assert!(
            says(&output, "Ride saved") && says(&output, ".tcx"),
            "the file is named in the box, over the end screen"
        );
    }

    /// The other answer to that question: a ride that is not kept leaves its journal behind — the samples
    /// are already on disk — but no TCX and no sidecar, so it is not in the history either.
    /// A ride writes back what the rider tuned while riding, and the next ride in the same run has to
    /// start from it: the picker takes the finished ride's config over. One owner — the alternative was a
    /// second copy, which is exactly what once made a settings switch need a restart.
    #[test]
    fn a_ride_that_comes_back_hands_its_config_to_the_picker() {
        let config = test_config("config-handover");
        let mut root = Root::new(
            config,
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        // The project's own default, and it is the *one row* of seven cells: a narrower start would
        // wrap the seventh to a second row.
        assert_eq!(
            root.start.config().ui.overlay_width,
            780.0,
            "the size it starts on"
        );

        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut ride = root.ride.take().expect("the ride is up");
        // The rider resizes the HUD while riding: the ride view writes that into *its* copy.
        ride.config.ui.overlay_width = 700.0;
        root.ride = Some(ride);

        root.adopt_the_rides_config();
        assert_eq!(
            root.start.config().ui.overlay_width,
            700.0,
            "the picker has the ride's newer copy, so the next ride starts from it"
        );
    }

    #[test]
    fn a_ride_that_is_not_kept_leaves_only_its_journal() {
        let config = test_config("ride-discard");
        let rides = config.rides_dir();
        let mut root = Root::new(
            config,
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = crate::ui::style::headless_context();
        let frame = |app: &mut RustbikeApp, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1400.0, 900.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| app.draw(ui),
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(&mut app, key_of(egui::Key::E));
        let _ = frame(&mut app, vec![]);
        // `escape` is the other answer.
        let _ = frame(&mut app, key_of(egui::Key::Escape));
        assert!(app.dialog.is_none(), "the question is answered");
        assert_eq!(app.engine.state(), RideState::Finished, "the ride is over");
        assert!(app.recorder.is_none(), "and the recorder is gone with it");

        let written: Vec<String> = std::fs::read_dir(&rides)
            .expect("the ride directory")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        assert!(
            written.iter().any(|name| name.ends_with(".jsonl")),
            "the journal of what was ridden is kept: {written:?}"
        );
        assert!(
            !written.iter().any(|name| name.ends_with(".tcx")),
            "but no ride was written: {written:?}"
        );
    }

    /// `a` puts the **arcade view** in the map's place, and `a` again gives the map back. It is a view and
    /// not a mode: nothing about the ride changes — the same route, the same engineer, the same recording —
    /// and the ride keeps running underneath while the floor slides by.
    #[test]
    fn the_arcade_view_stands_in_the_maps_place_until_it_is_asked_to_leave() {
        let mut root = Root::new(
            test_config("ride-arcade"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let frame = |app: &mut RustbikeApp, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| app.draw(ui),
            );
            output.textures_delta.clear();
            output
        };
        // Only this view draws the road's two cyan edges — one polyline each now, so they can bend with the
        // road — and the amber sign's plate.
        let arcade_marks = |output: &egui::FullOutput| -> (usize, usize) {
            let mut edges = 0;
            let mut plates = 0;
            for clipped in &output.shapes {
                match &clipped.shape {
                    // An edge is a line, not a shape: the cyan is shared with the roadside outlines, and
                    // those have four corners at most.
                    egui::Shape::Path(path)
                        if path.points.len() > 4
                            && matches!(path.stroke.color,
                                egui::epaint::ColorMode::Solid(colour)
                                    if colour == crate::ui::arcade::EDGE) =>
                    {
                        edges += 1;
                    }
                    egui::Shape::LineSegment { stroke, .. }
                        if stroke.color == crate::ui::arcade::EDGE =>
                    {
                        edges += 1;
                    }
                    egui::Shape::Rect(rect) if rect.fill == crate::ui::arcade::SIGN_PLATE => {
                        plates += 1;
                    }
                    _ => {}
                }
            }
            (edges, plates)
        };

        assert_eq!(
            app.view,
            View::Line,
            "a built-in session has no place behind it, so the ride opens on the line"
        );
        let _ = frame(&mut app, vec![]);
        let _ = frame(&mut app, key_of(egui::Key::A));
        assert_eq!(
            app.view,
            View::Arcade,
            "`a` goes straight to the arcade view"
        );
        let shown = frame(&mut app, vec![]);
        let (edges, _) = arcade_marks(&shown);
        assert_eq!(edges, 2, "the road has its two bright edges: {edges}");
        // The sign itself is five kilometres away at the start of a ride (the first mark is the five, not
        // the zero), so it is not on the screen yet — the arcade module's own test covers its approach.
        assert_eq!(
            app.engine.state(),
            RideState::Running,
            "a view does not pause the ride"
        );

        let _ = frame(&mut app, key_of(egui::Key::V));
        assert_eq!(app.view, View::Glider, "`v` takes the next view");
        let back = frame(&mut app, vec![]);
        assert_eq!(
            arcade_marks(&back),
            (0, 0),
            "and nothing of the cabinet is left on the screen"
        );
        // …and on through the graph to the line: on a session without a place the map is not in the ring.
        let _ = frame(&mut app, key_of(egui::Key::V));
        assert_eq!(app.view, View::Graph, "`v` walks on to the graph");
        let _ = frame(&mut app, key_of(egui::Key::V));
        assert_eq!(app.view, View::Line);
        let _ = frame(&mut app, key_of(egui::Key::V));
        assert_eq!(app.view, View::Arcade, "and round again");
    }

    /// The graph view draws the **ride's own samples**: what the recorder has written reaches the
    /// picture, so the view is wired to the ride rather than to a drawing of its own. The watts line —
    /// the one the rider asked to stand out — is the heaviest thing on it.
    #[test]
    fn the_graph_view_draws_the_rides_own_samples() {
        let mut root = Root::new(
            test_config("ride-graph"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");

        // The ride's own history: the recorder is opened the way a real ride opens it, and a minute of
        // samples is written in — the same shape a ridden minute has.
        app.start_recording();
        let recorder = app.recorder.as_mut().expect("the recorder is open");
        for s in 0..=60i16 {
            let t = f64::from(s);
            recorder
                .record(crate::ride::Sample {
                    wall_s: t,
                    elapsed_s: t,
                    distance_m: t * 8.0,
                    lat: None,
                    lon: None,
                    elevation_m: None,
                    gradient_real_pct: 0.0,
                    gradient_ridden_pct: 0.0,
                    speed_kmh: 28.8,
                    trainer_speed_kmh: 28.8,
                    power_w: Some(200 + s % 30),
                    cadence_rpm: Some(88.0),
                    heart_rate_bpm: Some(150),
                    paused: false,
                })
                .expect("the journal takes the sample");
        }
        app.view = View::Graph;

        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.draw(ui),
        );
        output.textures_delta.clear();

        let widths = |colour: egui::Color32| -> Vec<f32> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Path(path)
                        if matches!(path.stroke.color, egui::epaint::ColorMode::Solid(k) if k == colour) =>
                    {
                        Some(path.stroke.width)
                    }
                    _ => None,
                })
                .collect()
        };
        // The watts — the app's amber — are on the picture: the raw line and the average over it, and it is
        // the average that stands out.
        let power = widths(crate::ui::style::AMBER);
        assert_eq!(power.len(), 2, "the raw watts and their average: {power:?}");
        assert!(
            power.iter().any(|width| *width > 2.5),
            "one of the two amber lines is the heavy average: {power:?}"
        );
        assert!(
            widths(crate::ui::style::FAULT).iter().all(|w| *w < 2.0),
            "the heart's line stays one of the thin ones"
        );
        // …and the axis reads the ride's own clock, which only the samples could tell it.
        let captions: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            captions.iter().any(|t| t == "1:00"),
            "a minute of samples puts a minute on the axis: {captions:?}"
        );
    }

    /// A **workout** ride's screens show the workout itself: the strip along the bottom is the session's own
    /// prescription (the engine's copy, not a second one), the telemetry asks for a *Target* where a route
    /// ride has a gradient, and the graph draws the load as dashes over the ridden watts — so the `.erg` the
    /// rider dropped in reaches every picture the app draws.
    #[test]
    fn a_workout_ride_shows_the_workout_on_its_screens() {
        let mut root = Root::new(
            test_config("ride-workout"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        let workout = crate::erg::parse(
            "[COURSE HEADER]\nDESCRIPTION = STEPS\nMINUTES WATTS\n[END COURSE HEADER]\n\
             [COURSE DATA]\n0.0 150\n2.0 150\n2.0 250\n10.0 250\n[END COURSE DATA]\n",
            None,
            None,
        )
        .expect("the workout parses");
        root.begin_erg(&workout);
        let mut app = root.ride.take().expect("the ride is up");

        // The engine holds **this** workout, and the panel's strip is a window onto it rather than a copy of
        // the numbers.
        assert_eq!(app.engine.target_w(), Some(150.0), "the load it starts on");
        let strip = app
            .workout_strip()
            .expect("a workout ride draws the workout");
        assert_eq!(strip.workout.name, workout.name);
        assert_eq!(strip.workout.duration_s(), 600.0);

        app.start_recording();
        let recorder = app.recorder.as_mut().expect("the recorder is open");
        for s in 0..=120i16 {
            let t = f64::from(s);
            recorder
                .record(crate::ride::Sample {
                    wall_s: t,
                    elapsed_s: t,
                    distance_m: t * 8.0,
                    lat: None,
                    lon: None,
                    elevation_m: None,
                    gradient_real_pct: 0.0,
                    gradient_ridden_pct: 0.0,
                    speed_kmh: 28.8,
                    trainer_speed_kmh: 28.8,
                    power_w: Some(240),
                    cadence_rpm: Some(88.0),
                    heart_rate_bpm: Some(150),
                    paused: false,
                })
                .expect("the journal takes the sample");
        }
        app.view = View::Graph;

        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.draw(ui),
        );
        output.textures_delta.clear();

        // The prescription is on the graph: the dashes are amber segments, and the legend names the load the
        // session asks for at the end of the ride.
        let dashes = output
            .shapes
            .iter()
            .filter(|clipped| {
                matches!(
                    &clipped.shape,
                    egui::Shape::LineSegment { stroke, .. }
                        if stroke.color == crate::ui::style::AMBER
                )
            })
            .count();
        assert!(dashes >= 10, "the target is drawn as dashes: {dashes}");
        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|text| text == "Target 250 W"),
            "the legend names the prescription: {texts:?}"
        );
    }

    /// A workout ride is drawn as the graph and **nothing else**: `v` has no other view to go to and `a` does
    /// not reach the arcade, whichever view the rider had chosen for routes — and the resistance constant, the
    /// one knob a road has, is left alone too.
    #[test]
    fn a_workout_ride_keeps_the_graph_and_nowhere_else_to_go() {
        // The rider's own choice, made for routes: the arcade. The launch reads it and a workout overrides
        // it — so this is a real test of the fallback, not of the default.
        let mut config = test_config("ride-workout-views");
        config.ui.view = View::Arcade;
        let mut root = Root::new(
            config,
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        let workout = crate::erg::parse(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n\
             0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
            None,
            None,
        )
        .expect("the workout parses");
        root.begin_erg(&workout);
        let mut app = root.ride.take().expect("the ride is up");
        assert_eq!(
            app.view,
            View::Graph,
            "a workout is drawn as the graph whatever was chosen for routes"
        );

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let frame = |app: &mut RustbikeApp, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| app.draw(ui),
            );
            output.textures_delta.clear();
            output
        };

        for pressed in [egui::Key::V, egui::Key::V, egui::Key::A] {
            let _ = frame(&mut app, key_of(pressed));
            assert_eq!(
                app.view,
                View::Graph,
                "{pressed:?} took a workout ride off the graph"
            );
        }
        // The graph is drawn, and only the graph: the arcade's own neon floor is not on the frame.
        let shown = frame(&mut app, vec![]);
        let arcade_edges = shown
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                egui::Shape::Path(path) if path.points.len() > 4 => matches!(
                    path.stroke.color,
                    egui::epaint::ColorMode::Solid(colour)
                        if colour == crate::ui::arcade::EDGE
                ),
                _ => false,
            })
            .count();
        assert_eq!(arcade_edges, 0, "a workout ride drew the arcade");
        // The tape the graph draws by: the ride's own clock, with the target over it.
        let texts: Vec<String> = shown
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|text| text.starts_with("Target ")),
            "the graph is the view it is drawn in: {texts:?}"
        );

        // And `d`/`D`, the resistance knob: a workout's trainer is asked for a power, not a slope, so the
        // constant has nothing to act on and is left alone.
        let before = app.resistance;
        let _ = frame(&mut app, key_of(egui::Key::D));
        assert_eq!(
            app.resistance, before,
            "the surface constant moved on a workout"
        );

        // A **route** ride is untouched by all of this: `a` still goes to the arcade.
        drop(app);
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut other = root.ride.take().expect("the route ride is up");
        let _ = frame(&mut other, key_of(egui::Key::A));
        assert_eq!(other.view, View::Arcade, "`a` still reaches the arcade");
    }

    /// The ride's own history: the recorder is opened the way a real ride opens it, and the two flags the
    /// archive needs are decided there — a workout ride is written down as a workout, so the ride list can
    /// mark it afterwards.
    #[test]
    fn a_workout_ride_is_recorded_as_one() {
        let mut root = Root::new(
            test_config("ride-workout-meta"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        let workout = crate::erg::parse(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n\
             0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
            None,
            None,
        )
        .expect("the workout parses");
        root.begin_erg(&workout);
        let mut app = root.ride.take().expect("the ride is up");
        app.start_recording();
        let meta = app
            .recorder
            .as_ref()
            .expect("the recorder is open")
            .meta()
            .clone();
        assert!(meta.workout, "a workout ride says so in its own record");
        assert_eq!(meta.route_name.as_deref(), Some(workout.name.as_str()));
        // …and the ride's own record keeps the **prescription**, not just the fact that it was one: the row in
        // the ride list draws what this ride was ridden to, and the `.erg` may be edited or deleted by then.
        let kept = meta
            .prescription
            .as_ref()
            .expect("the ride keeps the workout it was ridden against");
        assert_eq!(kept.marks, workout.marks, "the file's own marks");
        assert_eq!(kept.name, workout.name);
        assert_eq!(kept.peak_w(), workout.peak_w());

        // And a ride on a route is not one: the same field, read the other way.
        drop(app);
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut other = root.ride.take().expect("the route ride is up");
        other.start_recording();
        let meta = other
            .recorder
            .as_ref()
            .expect("the recorder is open")
            .meta()
            .clone();
        assert!(!meta.workout, "a route ride is not a workout");
        assert!(
            meta.prescription.is_none(),
            "and it has no prescription to keep"
        );
    }

    /// The cabinet is shown the road the ride is really on: the course it hands the view comes off the
    /// route's own coordinates, so a route that bends bends in the picture, and the sun begins the ride
    /// straight ahead. (A built-in session's generated line runs dead straight, which is the case the arcade
    /// view's own tests cover.)
    #[test]
    fn the_cabinet_is_shown_the_road_it_is_riding() {
        let mut root = Root::new(test_config("ride-arcade-road"), Options::default());
        root.begin(fixture("route.gpx"));
        let mut app = root.ride.take().expect("the ride is up");

        assert!(
            !app.profile_ride,
            "a route from a file has a place behind it"
        );
        // The azimuth belongs to the ride, not to the view: it is pinned while the ride is still being shown
        // on the map, so entering the cabinet mid-ride does not put the sun back in the middle of the sky.
        assert_eq!(app.view, View::Map, "a route from a file opens on the map");
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.draw(ui),
        );
        output.textures_delta.clear();
        assert!(
            app.arcade_sun_deg.is_some(),
            "the ride's own heading pins the sun, whichever view is up"
        );
        assert!(
            app.minimap.is_some(),
            "a route from a file has a shape, so the cabinet gets a corner map"
        );
        let (heading_deg, sun_azimuth_deg, course) = app.arcade_camera();
        assert!(
            course.iter().any(|lateral| lateral.abs() > 1.0),
            "the fixture's route bends, so the road ahead does too: {course:?}"
        );
        assert!(
            crate::ui::arcade::sun_offset_deg(heading_deg, sun_azimuth_deg).abs() < 1e-9,
            "and the sun stands where the ride began, straight ahead:              heading {heading_deg} against azimuth {sun_azimuth_deg}"
        );

        // A route that runs straight ahead needs no bend drawn, and a built-in session's generated line is
        // exactly that: every datum stays on the centre line.
        let mut root = Root::new(test_config("ride-arcade-straight"), Options::default());
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut straight_ride = root.ride.take().expect("the ride is up");
        let (_, _, course) = straight_ride.arcade_camera();
        assert!(
            course.iter().all(|lateral| lateral.abs() < 0.5),
            "a profile's line runs straight: {course:?}"
        );
        assert!(
            straight_ride.minimap.is_none(),
            "and a generated line has no shape, so no corner map either"
        );
    }

    /// The compact HUD carries the ride's progress: the profile strip under the numbers, with a marker where
    /// the rider is — the one thing a HUD of numbers alone could not say.
    #[test]
    fn the_compact_hud_shows_the_ride_along_its_route() {
        let mut root = Root::new(
            test_config("hud-strip"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = crate::ui::style::headless_context();
        let hud = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(
                app.config.ui.overlay_width.max(crate::ui::overlay::MIN_W),
                app.config.ui.overlay_height.max(crate::ui::overlay::MIN_H),
            ),
        );
        let _ = ride_frame(&ctx, hud, &mut app);
        app.set_overlay(&ctx, true);
        let shown = ride_frame(&ctx, hud, &mut app);

        let plate = shown
            .rects
            .iter()
            .find(|rect| rect.fill == profile_view::PLATE)
            .map(|rect| rect.rect)
            .expect("the HUD draws the ride's profile");
        // The strip stands **under** the numbers: every line the HUD wrote ends above its top edge.
        // The assertion used to be "in the lower half of the window", which is a proxy — with seven
        // big cells the numbers fill more of a one-row HUD, and half the window is no longer the
        // line between them and the strip.
        let numbers_bottom = shown
            .texts
            .iter()
            .map(|text| text.max.y)
            .filter(|bottom| *bottom <= plate.min.y + 0.5)
            .fold(0.0f32, f32::max);
        assert!(
            numbers_bottom > 0.0 && plate.min.y >= numbers_bottom,
            "under the numbers, not over them: {plate:?} in {hud:?} (numbers end at {numbers_bottom:.1})"
        );
        assert!(
            plate.width() >= hud.width() * 0.8,
            "and across the HUD: {plate:?} in {hud:?}"
        );
        assert!(
            shown
                .segments
                .iter()
                .any(|(_, _, stroke)| stroke.color == profile_view::PLAYHEAD_COLOR),
            "with the rider's marker on it"
        );
    }

    /// The reference ride is on the **profile** too — in both places the strip is drawn, the ride view's
    /// panel and the compact HUD — and it is the same mark the map's ring and the distance bar's marker
    /// come from: one figure (`ghost_distance`), one shape (`ui::ghost::ring`), one colour (`[map]
    /// route_color`). A rider can therefore read "how do I stand against that ride" off the profile
    /// without the distance bar being on screen at all.
    #[test]
    fn the_profile_strip_rings_the_reference_ride() {
        let ctx = crate::ui::style::headless_context();
        let window = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1_280.0, 800.0));
        let route_color = |app: &RustbikeApp| map::route_color(&app.config.map);

        // The full view: no reference on this profile yet, so the strip shows the rider and nothing
        // beside him.
        let mut root = Root::new(
            test_config("profile-ghost"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        let total_m = app.profile.total_distance_m;
        let color = route_color(&app);

        let alone = ride_frame(&ctx, window, &mut app);
        assert!(
            !alone.rings.iter().any(|(_, _, ring)| *ring == color),
            "no reference ride, no ring: {:?}",
            alone.rings
        );

        // With one, the strip draws it — and at the place the one figure the three views share says.
        app.reference = Some(a_reference(total_m, 1_000.0));
        let with = ride_frame(&ctx, window, &mut app);
        let ring = with
            .rings
            .iter()
            .find(|(_, _, ring)| *ring == color)
            .copied()
            .expect("the reference ride is ringed on the profile");
        let expected_m = ghost_distance(
            app.reference.as_ref(),
            app.engine.state(),
            app.engine.elapsed_s(),
        )
        .expect("the same figure the distance bar draws");

        // The ring stands on the profile's own line, inside the strip: its centre is on the plate, and its
        // x is where the reference ride was — the strip's left edge at the very start of the ride.
        let plate = with
            .rects
            .iter()
            .find(|rect| rect.fill == profile_view::PLATE)
            .map(|rect| rect.rect)
            .expect("the profile panel");
        assert!(
            plate.contains(ring.0) || (ring.0.y - plate.center().y).abs() < plate.height(),
            "the ring is drawn on the profile panel: {ring:?} in {plate:?}"
        );
        let fraction = (expected_m / total_m) as f32;
        let expected_x = plate.min.x + 8.0 + (plate.width() - 16.0) * fraction;
        assert!(
            (ring.0.x - expected_x).abs() < 30.0,
            "the ring is where {expected_m:.0} m of {total_m:.0} m is: {:.1} px vs {expected_x:.1} px",
            ring.0.x
        );

        // And in the HUD, over the same figures: the small strip carries the same two marks.
        let hud = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(
                app.config.ui.overlay_width.max(crate::ui::overlay::MIN_W),
                app.config.ui.overlay_height.max(crate::ui::overlay::MIN_H),
            ),
        );
        let _ = ride_frame(&ctx, hud, &mut app);
        app.set_overlay(&ctx, true);
        let shown = ride_frame(&ctx, hud, &mut app);
        assert!(
            shown.rings.iter().any(|(_, _, ring)| *ring == color),
            "the compact HUD rings it too: {:?}",
            shown.rings
        );
        assert!(
            shown
                .segments
                .iter()
                .any(|(_, _, stroke)| stroke.color == profile_view::PLAYHEAD_COLOR),
            "and the rider is still marked beside it"
        );
    }

    /// Every screen shows the speed the **engine** computed, not the one the trainer claims — the same values
    /// the HUD draws are what MQTT publishes, and the ride's own inputs are no longer read for it.
    ///
    /// The trainer is told 15 km/h while the rider pushes 200 W: only one of the two can be the truth, and the
    /// screens have to show the one the ride is actually ridden at.
    #[test]
    fn the_screens_show_the_computed_speed_and_not_the_trainers_claim() {
        let mut root = Root::new(
            test_config("physics-on-screen"),
            Options {
                sim_speed_kmh: Some(15.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        app.engine.tick(
            1.0,
            Inputs {
                speed_kmh: 15.0,
                power_w: Some(200),
                cadence_rpm: Some(85.0),
                heart_rate_bpm: Some(140),
            },
        );
        assert_eq!(
            app.ride_inputs().speed_kmh,
            15.0,
            "what the trainer says is still there, and still says 15"
        );
        let shown = app.mqtt_snapshot().speed_kmh;
        assert_eq!(
            shown,
            app.engine.speed_kmh(),
            "the screens read the engine, not the radio"
        );
        assert!(
            (shown - 15.0).abs() > 1.0,
            "and 200 W on this profile is not the 15 km/h the trainer claims: {shown:.1}"
        );

        // With no power to compute from, the reported speed is the one there is — the demo path stays as it is.
        app.engine.tick(
            1.0,
            Inputs {
                speed_kmh: 24.0,
                power_w: None,
                cadence_rpm: None,
                heart_rate_bpm: None,
            },
        );
        assert_eq!(app.mqtt_snapshot().speed_kmh, 24.0);
    }

    /// The keys of a box, spelled out once for the tests above.
    fn key_of(key: egui::Key) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }]
    }

    /// A box over a ride leaves the ride's own keys alone: the rider's hands are on the bike, so a notice
    /// can never take the shifting away mid-ride.
    #[test]
    fn a_box_over_a_ride_leaves_the_ride_keys_alone() {
        let mut root = Root::new(
            test_config("ride-keys"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        app.dialog = Some((Dialog::notice("Something to read", ""), Ask::Nothing));

        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                events: key_of(egui::Key::Space),
                ..Default::default()
            },
            |ui| app.draw(ui),
        );
        output.textures_delta.clear();
        assert_eq!(
            app.engine.state(),
            RideState::Paused,
            "space still pauses: the box does not own the ride's keys"
        );
        assert!(app.dialog.is_some(), "and space is not the box's key");

        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                events: key_of(egui::Key::Escape),
                ..Default::default()
            },
            |ui| app.draw(ui),
        );
        output.textures_delta.clear();
        assert!(app.dialog.is_none(), "escape reads the box");
    }

    /// The end screen's buttons carry the same shape as everywhere else — the export in amber, history
    /// and the way back to the routes in the quieter two. Rendered on its own, which is possible
    /// without a finished ride: the screen is written to cope with `finished` being `None`.
    #[test]
    fn the_end_screen_buttons_carry_the_bootstrap_shape() {
        use crate::ui::style::AMBER;

        let mut root = Root::new(
            test_config("end-buttons"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.end_screen(ui),
        );
        output.textures_delta.clear();

        let plates: Vec<egui::epaint::RectShape> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.corner_radius == egui::CornerRadius::same(6) => {
                    Some(rect.clone())
                }
                _ => None,
            })
            .collect();
        // The export button is the *disabled* one in this frame — no ride was written — and a button
        // that may not be pressed keeps its own colours faded to half opacity. That is egui's way of
        // saying "not now", and the same idea as Bootstrap's `.btn:disabled { opacity: .65 }`; what
        // matters here is that it is still the amber one.
        let faded_amber = |plate: &egui::epaint::RectShape| {
            let [r, g, b, a] = plate.fill.to_srgba_unmultiplied();
            let [ar, ag, ab, _] = AMBER.to_srgba_unmultiplied();
            a < 255
                && (i32::from(r) - i32::from(ar)).abs() <= 4
                && (i32::from(g) - i32::from(ag)).abs() <= 4
                && (i32::from(b) - i32::from(ab)).abs() <= 4
        };
        assert!(
            plates.iter().any(faded_amber),
            "the export button is the amber plate: {plates:?}"
        );
        assert!(
            plates
                .iter()
                .any(|plate| plate.fill == crate::ui::style::INK),
            "history is the filled neutral one: {plates:?}"
        );
        assert!(
            plates
                .iter()
                .any(|plate| plate.fill == egui::Color32::TRANSPARENT && plate.stroke.width >= 1.0),
            "the routes button is outlined: {plates:?}"
        );
        assert!(
            plates.len() >= 3,
            "the export, history and routes buttons are all shaped: {plates:?}"
        );
    }

    /// A round trip through the compact HUD must not squeeze the profile strip away, and it must come
    /// back at the height the config asks for when the window has grown again. The first frame of the
    /// full view is still laid out in the HUD's window — egui remembers the size it laid out — so
    /// without a floor on the panel the strip comes back as a sliver (reported: "wo ist das Höhenprofil
    /// nach dem Umschalten mit t?"), and with a floor that is *not* the configured height it comes back
    /// too small to read (reported: "das Höhenprofil ist fast nicht zu sehen").
    #[test]
    fn a_hud_round_trip_leaves_the_profile_strip_at_its_height() {
        let mut root = Root::new(
            test_config("hud-round-trip"),
            Options {
                sim_speed_kmh: Some(25.0),
                ..Options::default()
            },
        );
        root.begin_profile(&crate::profiles::shipped()[0]);
        let mut app = root.ride.take().expect("the ride is up");
        let configured = app.config.map.panel_height;

        let ctx = crate::ui::style::headless_context();
        let big = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let hud = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(crate::ui::overlay::MIN_W, crate::ui::overlay::MIN_H),
        );

        let first = ride_frame(&ctx, big, &mut app);
        assert!(
            asked_sizes(&first).is_empty(),
            "starting a ride does not resize the rider's window: {:?}",
            asked_sizes(&first)
        );
        assert!(
            strip_height(&first) >= configured - 40.0,
            "the strip has its configured height ({configured:.0} px): {}",
            strip_height(&first)
        );

        app.set_overlay(&ctx, true);
        let _ = ride_frame(&ctx, hud, &mut app);
        app.set_overlay(&ctx, false);

        // The frame where the window has not grown back yet: the strip cannot be drawn at its height,
        // and the app is asking for the size the rider left behind.
        let squeezed = ride_frame(&ctx, hud, &mut app);
        assert!(
            asked_sizes(&squeezed).contains(&big.size()),
            "leaving the HUD keeps asking for the rider's own size: {:?}",
            asked_sizes(&squeezed)
        );

        // And it goes on asking on the frames after that, because one request is not enough: a
        // compositor may drop or clamp it — and KWin holds a size *request* back entirely for a window
        // the rider has resized by hand, applying it only the next time the rider touches the window
        // ("das Fenster bleibt klein, bis ich an der Fenstergröße ein paar Pixel ziehe, dann springt es
        // auf die ca. 1590x688").
        let again = ride_frame(&ctx, hud, &mut app);
        assert!(
            asked_sizes(&again).contains(&big.size()),
            "the app asks again while the window is still the HUD's: {:?}",
            asked_sizes(&again)
        );
        // Asking is not enough, so the app also **constrains**: the same size as a minimum, which the
        // compositor has to enforce, because a window below its own minimum is invalid.
        assert!(
            min_sizes(&again).contains(&big.size()),
            "the app constrains the window to the rider's size while it is still small: {:?}",
            min_sizes(&again)
        );

        // And the frame the rider is looking at: the strip is back where it was, nothing is asked for,
        // and the constraint is let go of again (so the window can be resized down as usual).
        let arrived = ride_frame(&ctx, big, &mut app);
        assert!(
            asked_sizes(&arrived).is_empty(),
            "the window is where the mode wants it: {:?}",
            asked_sizes(&arrived)
        );
        assert!(
            !min_sizes(&arrived).contains(&big.size()),
            "and the constraint is let go of once the window is there: {:?}",
            min_sizes(&arrived)
        );
        assert!(
            strip_height(&arrived) >= configured - 40.0,
            "the strip comes back at its configured height ({configured:.0} px): {}",
            strip_height(&arrived)
        );
    }
}
