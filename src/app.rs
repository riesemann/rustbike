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
use crate::config::{Config, Setting};
use crate::record::{Recorder, RideMeta, RideSummary};
use crate::ride::{Inputs, Resistance, RideEngine, RideState};
use crate::route::Route;
use crate::route::climb::ClimbList;
use crate::route::profile::{ElevationProfile, ProfileReading, ProfileSample};
use crate::training::TrainingProfile;
use crate::ui::map::{self, MapState, PositionMarker};
use crate::ui::profile as profile_view;
use crate::ui::tiles::TileStore;
use crate::units::Units;

/// Where the map sits before a route is loaded.
const FALLBACK_CENTER: crate::geo::LatLon = crate::geo::LatLon::new(48.1374, 11.5755);
const FALLBACK_ZOOM: u8 = 12;

/// Speed of the fallback drive when no trainer is connected.
const SYNTHETIC_SPEED_KMH: f64 = 25.0;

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

/// What one gear step is worth in gradient, so the hint can say how far to move.
/// The Cog's steps change the ratio by about a tenth, which on the road is worth
/// a bit over a percent — a rough guide, not a promise.
const SHIFT_PCT_PER_GEAR: f64 = 1.5;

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
const HINT_AMBER: egui::Color32 = egui::Color32::from_rgb(240, 205, 70);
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

/// How many gear steps a change is worth.
fn gears_of(delta_pct: f64) -> i32 {
    (delta_pct.abs() / SHIFT_PCT_PER_GEAR).round() as i32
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

/// Speed of the fallback drive: whatever `--no-ble` asked for, else the default.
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
struct Devices {
    trainer: Option<String>,
    strap: Option<String>,
    shifter: Option<String>,
}

impl Devices {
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
    }

    /// A role dropped (or never arrived).
    fn lost(&mut self, role: Role) {
        *self.slot(role) = None;
    }

    /// The whole session is down, so all three are.
    fn clear(&mut self) {
        *self = Self::default();
    }

    /// The three roles in the order the status line shows them.
    fn roles(&self) -> [(&'static str, &Option<String>); 3] {
        [
            ("trainer", &self.trainer),
            ("strap", &self.strap),
            ("shifter", &self.shifter),
        ]
    }
}

/// One piece of the status line.
#[derive(Debug, PartialEq)]
enum StatusPart {
    /// Text as it stands, separators included.
    Text(String),
    /// The ride's state — the line's first word. It carries the state itself rather
    /// than a word plus a flag, so the word (`state_word`) and the colour
    /// (`state_color`) cannot drift apart.
    State(RideState),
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

/// The status line in parts: the ride's state, then what each of the three BLE roles
/// is connected to, then `scanning` while it is.
///
/// Built here rather than in the draw code because it is a line with a shape worth
/// pinning in a test — a status line that quietly loses a role is worse than none.
///
/// Nothing else belongs here. The gear is in the telemetry tiles, the tile count is
/// the map's own business (it changes with every pan, and a tile that fails to load
/// shows on the map — `r` retries it), and the climbs are what the AHEAD column is
/// for; the terminal log has the detail (firmware, battery, rescan counters).
fn status_parts(state: RideState, devices: &Devices, scanning: bool) -> Vec<StatusPart> {
    let mut parts = vec![StatusPart::State(state)];
    for (role, device) in devices.roles() {
        parts.push(StatusPart::Text(" · ".to_string()));
        parts.push(StatusPart::Role {
            role,
            device: device.clone(),
        });
    }
    if scanning {
        parts.push(StatusPart::Text(" · scanning".to_string()));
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
            StatusPart::State(state) => state_word(*state).to_string(),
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
fn tuned_resistance(current: Resistance, step: f64) -> Option<Resistance> {
    let pct = (current.surface_pct + step).clamp(0.0, TUNE_MAX_PCT);
    if (pct - current.surface_pct).abs() < 1e-9 {
        return None;
    }
    Some(Resistance {
        difficulty: current.difficulty,
        surface_pct: pct,
    })
}

/// How long a ticked step stays visible while it fades out.
const STEP_FADE_S: f32 = 5.0;

/// How long the "ready" banner shows before it fades.
const READY_FADE_S: f32 = 10.0;

/// One line of the start-up checklist.
struct Step {
    label: &'static str,
    done: Option<Instant>,
}

const STEP_TRAINER: usize = 0;
const STEP_STRAP: usize = 1;
const STEP_PUCKS: usize = 2;
const STEP_SLOPE: usize = 3;

pub struct RustbikeApp {
    config: Config,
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
    /// `Some(speed)` when `--no-ble` asked for a synthetic drive, so the window
    /// can be tested without hardware.
    sim_speed_kmh: Option<f64>,
    /// The shifting hint's committed verdict and the running average behind it.
    shift: ShiftMemory,
    /// The last failure, kept visible in red — the informational log is hidden
    /// once the ride is running, but a fault must never be.
    last_error: Option<String>,
    /// Start-up steps, ticked off as they happen and faded out afterwards.
    checklist: Vec<Step>,
    /// When the ride became ready (the slope was accepted).
    ready_at: Option<Instant>,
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
    /// The ride list, loaded when it is opened (a directory scan, newest first).
    history: Option<crate::history::History>,
    /// Whether the history is in the place of the map / end screen right now.
    history_open: bool,
    /// The best complete ride on **this** route, if there is one: what the ride
    /// view compares against. Reloaded when a ride is written, so a new best is
    /// the reference straight away.
    reference: Option<crate::compare::RouteReference>,
    /// The best ride of every route in the archive, for the history list (route id
    /// -> fastest complete ride). Filled when the list is opened.
    references: std::collections::HashMap<String, crate::compare::RouteReference>,
    /// The history as the table draws it: one row per ride, its cells already formatted — built when the
    /// list is opened rather than once a frame, and empty while it is closed.
    history_rows: Vec<HistoryRow>,
    /// How wide every history column but the name has to be, measured from the rows themselves when the
    /// list is first laid out (see [`history_column_widths`]). Cleared when the list is opened.
    history_fixed: Vec<f32>,
    /// The built-in sessions' route ids, so that a ride in the list can be recognised as one of them: a
    /// sidecar carries the route's id and nothing else about its shape.
    profile_ids: Vec<(String, &'static TrainingProfile)>,
    /// The picture of a ride on a **file**, keyed by its TCX. A sidecar carries the ride's distance and
    /// its climb but not the shape of it, so the file has to be read back — once per ride, ever, and only
    /// the first time a list shows it.
    history_pictures: std::collections::HashMap<PathBuf, Vec<f64>>,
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
#[derive(Debug, Clone)]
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
    /// `--scan`: how long the first scan for devices may take.
    pub scan_seconds: Option<u64>,
    /// `--overlay`: start the ride in the compact HUD (small, borderless, transparent).
    pub overlay: bool,
    /// `--overlay-passthrough`: may the HUD take no mouse at all? `None` = `[ui]` decides.
    pub overlay_passthrough: Option<bool>,
    /// The route is a built-in training profile: a generated straight line with no place behind it,
    /// so the ride view draws the distance bar where a route ride gets the map.
    pub profile_ride: bool,
}

/// What the command line decided, before any route is known: the two overrides the
/// start screen offers, the headless flags, and whether a route was given at all.
#[derive(Debug, Clone, Default)]
pub struct Options {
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

/// One ride as the history table draws it: the cells, already formatted, and the picture of the ride.
///
/// The cells are in the order of [`HISTORY_COLUMNS`] and are formatted once, when the list is opened, so
/// that a list of a thousand rides costs what it costs once and not once a frame.
struct HistoryRow {
    cells: [String; HISTORY_COLUMNS.len()],
    /// The colour the standing is written in — the ride's own standing against the best of its route, so
    /// `best` is gold and a gap is green or orange.
    gap_colour: Option<egui::Color32>,
    /// The route's gradients over its distance, one per column of the picture — empty where there is no
    /// shape to draw: a file that has gone, or one that cannot be read back.
    picture: Vec<f64>,
}

/// The history table's columns, in the order they are drawn: the heading, and whether the values in the
/// column are read **right-aligned**. The numbers are, so that a column can be compared down its length;
/// when and where are read as words.
const HISTORY_COLUMNS: [(&str, bool); 9] = [
    ("when", false),
    ("route", false),
    ("distance", true),
    ("time", true),
    ("avg W", true),
    ("max W", true),
    ("bpm", true),
    ("up", true),
    ("gap", true),
];

/// The column that takes what the other columns leave. A row is looked up by name, but a name can be cut
/// short and a number cannot, so the name is the one column that gives way.
const HISTORY_NAME: usize = 1;
/// The column the standing is written in — the one cell that carries a colour of its own.
const HISTORY_GAP: usize = 8;
/// The colours the standing is written in: gold for the best ride on that route, green for one that beat
/// it, orange for one that did not.
const HISTORY_BEST_COLOUR: egui::Color32 = egui::Color32::from_rgb(240, 205, 70);
const HISTORY_AHEAD_COLOUR: egui::Color32 = egui::Color32::from_rgb(120, 230, 140);
const HISTORY_BEHIND_COLOUR: egui::Color32 = egui::Color32::from_rgb(235, 140, 70);
/// The air above and below a row's content, and the strip the floating scroll bar is given instead of
/// taking it off the last column.
const HISTORY_ROW_PAD_Y: f32 = 3.0;
const HISTORY_SCROLLBAR_ROOM: f32 = 12.0;
/// The air between two columns, between the picture and the name, and between two rows.
const HISTORY_COLUMN_GAP: f32 = 10.0;
const HISTORY_PICTURE_GAP: f32 = 9.0;
const HISTORY_ROW_SPACE: f32 = 5.0;
/// How much of the name column has to be left before the picture is worth keeping — in characters of the
/// row's own text, because that is what is being traded away.
const HISTORY_MIN_NAME_CHARS: f32 = 10.0;

/// How wide each column of the history table has to be: the widest thing in it — its heading or any
/// ride's value — plus the air that separates it from the next one.
///
/// Measured rather than guessed from a number of characters, because "2026-10-25 14:03" is sixteen narrow
/// characters and "1:23:45" is seven wide ones, and a table whose columns line up is the whole point of
/// it. egui keeps the laid-out text of a string around, so measuring the same ride twice is a lookup.
fn history_column_widths(ui: &egui::Ui, rows: &[HistoryRow], font: &egui::FontId) -> Vec<f32> {
    let width_of = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::PLACEHOLDER)
            .size()
            .x
    };
    HISTORY_COLUMNS
        .iter()
        .enumerate()
        .map(|(index, (heading, _))| {
            if index == HISTORY_NAME {
                return 0.0;
            }
            let widest = rows
                .iter()
                .map(|row| width_of(&row.cells[index]))
                .fold(width_of(heading), f32::max);
            widest + HISTORY_COLUMN_GAP
        })
        .collect()
}

/// One row of the table: the picture in its column, then the cells, each in its own column and each
/// aligned the way its column says.
#[allow(clippy::too_many_arguments)]
fn draw_history_row(
    painter: &egui::Painter,
    rect: egui::Rect,
    row: &HistoryRow,
    widths: &[f32],
    picture: bool,
    font: &egui::FontId,
    colour: egui::Color32,
    steep_max_pct: f64,
) {
    let mut x = rect.left();
    if picture {
        // The column is reserved whether or not this ride has a picture, so that the heading row and the
        // rides are laid out to the same widths — a table whose heading sits 73 px to the left of its
        // values is worse than no heading at all.
        if !row.picture.is_empty() {
            let plate = egui::Rect::from_min_size(
                egui::pos2(x, rect.center().y - crate::ui::profile::PREVIEW.y / 2.0),
                crate::ui::profile::PREVIEW,
            );
            crate::ui::profile::preview(painter, plate, &row.picture, steep_max_pct);
        }
        x += crate::ui::profile::PREVIEW.x + HISTORY_PICTURE_GAP;
    }
    for (index, (_, right_aligned)) in HISTORY_COLUMNS.iter().enumerate() {
        let width = widths[index];
        let colour = match index {
            HISTORY_GAP => row.gap_colour.unwrap_or(colour),
            _ => colour,
        };
        let galley = if index == HISTORY_NAME {
            // The one cell that is cut: a name longer than its column ends in an ellipsis instead of
            // pushing the numbers out of the window.
            painter.layout_job(egui::text::LayoutJob::simple(
                row.cells[index].clone(),
                font.clone(),
                colour,
                width,
            ))
        } else {
            painter.layout_no_wrap(row.cells[index].clone(), font.clone(), colour)
        };
        let y = rect.center().y - galley.size().y / 2.0;
        let pos = if *right_aligned {
            egui::pos2(x + width - galley.size().x, y)
        } else {
            egui::pos2(x, y)
        };
        painter.galley(pos, galley, colour);
        x += width;
    }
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
            scan_seconds,
            overlay,
            overlay_passthrough,
            profile_ride,
        } = launch;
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
        let mut engine = RideEngine::new(
            profile.clone(),
            &config.ride,
            resistance,
            config.record.record_gps,
        );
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
        let mut session = match sim_speed_kmh {
            Some(_) => None,
            None => match Session::start(&config, scan_seconds) {
                Ok(session) => {
                    // The window's checklist covers the start-up; the conversation
                    // itself belongs in the terminal, next to everything else the
                    // session logs.
                    println!(
                        "[00:00] scanning for \"{}\" ({} s) ...",
                        config.trainer.name_match, session.scan_seconds
                    );
                    Some(session)
                }
                Err(err) => {
                    println!("[00:00] Bluetooth unavailable: {err:#}");
                    None
                }
            },
        };

        // The surface rides in the frame the trainer's resistance comes from, so it is
        // set before the first grade goes out.
        if let Some(session) = session.as_mut() {
            session.set_sim_crr(surface_crr);
        }

        let keep_awake = config.ui.keep_awake;
        // Taking the mouse away from the HUD is opt-in: with it on, the way back is a key
        // rather than the button the rider can see.
        let overlay_passthrough = overlay_passthrough.unwrap_or(config.ui.overlay_passthrough);
        let mut app = Self {
            config,
            route,
            profile,
            climbs,
            map,
            tiles,
            engine,
            session,
            devices: Devices::default(),
            last_error: None,
            checklist: vec![
                Step {
                    label: "Trainer connected",
                    done: None,
                },
                Step {
                    label: "Heart-rate strap",
                    done: None,
                },
                Step {
                    label: "Shifter pucks (tap them if they are missing)",
                    done: None,
                },
                Step {
                    label: "Slope sent to the trainer",
                    done: None,
                },
            ],
            ready_at: None,
            slope_held_noted: false,
            finish_noted: false,
            leave_to_routes: false,
            resistance,
            surface_kind,
            config_path,
            profile_ride,
            overlay,
            overlay_passthrough,
            window_mode: None,
            full_size: None,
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
            history: None,
            history_open: false,
            reference: None,
            references: std::collections::HashMap::new(),
            history_rows: Vec::new(),
            history_fixed: Vec::new(),
            profile_ids: Vec::new(),
            history_pictures: std::collections::HashMap::new(),
            finish_vs_best: None,
            record_failed: false,
            nav_enabled,
            nav_zoom,
            fit_pending: true,
            last_frame: None,
            sim_speed_kmh,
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
        let mut mark: Vec<usize> = Vec::new();
        for event in session.poll() {
            match event {
                SessionEvent::Adapter(text) => notes.push(format!("adapter {text}")),
                SessionEvent::Device(_) | SessionEvent::ScanFinished { .. } => {}
                SessionEvent::Connected(info) => {
                    mark.push(STEP_TRAINER);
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
                    match role {
                        Role::Strap => mark.push(STEP_STRAP),
                        Role::Controller => mark.push(STEP_PUCKS),
                        Role::Trainer => {}
                    }
                    self.devices.joined(role, &name);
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
        for step in mark {
            self.mark_done(step);
        }
    }

    /// Tick a start-up step off (once).
    fn mark_done(&mut self, index: usize) {
        if let Some(step) = self.checklist.get_mut(index)
            && step.done.is_none()
        {
            step.done = Some(Instant::now());
        }
    }

    /// Whether a fade is running, so the window keeps repainting through it.
    fn animating(&self) -> bool {
        let now = Instant::now();
        self.checklist.iter().any(|step| {
            step.done
                .is_some_and(|at| now.duration_since(at).as_secs_f32() < STEP_FADE_S)
        }) || self
            .ready_at
            .is_some_and(|at| now.duration_since(at).as_secs_f32() < READY_FADE_S)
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

        if self.engine.state() == RideState::Running {
            // Live: whatever the trainer reports — 0 while nobody pedals, so the
            // marker stops when the rider stops. Fallback: a constant speed.
            let inputs = match self.session.as_ref() {
                Some(session) => session.inputs(),
                None => Inputs {
                    speed_kmh: self.fallback_speed_kmh(),
                    power_w: Some(180),
                    cadence_rpm: Some(85.0),
                    heart_rate_bpm: None,
                },
            };
            let tick = self.engine.tick(dt, inputs);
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
                    if self.ready_at.is_none() {
                        self.ready_at = Some(now);
                        self.mark_done(STEP_SLOPE);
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
            self.finish_recording();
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
        if self.engine.state() == RideState::Running || self.animating() {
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

    /// What the ride is reporting this moment: the session's inputs, or — with `--no-ble` —
    /// representative numbers so the window can be exercised end to end without hardware.
    fn ride_inputs(&self) -> Inputs {
        self.session
            .as_ref()
            .map(|session| session.inputs())
            .unwrap_or(Inputs {
                speed_kmh: self.fallback_speed_kmh(),
                power_w: Some(180),
                cadence_rpm: Some(85.0),
                heart_rate_bpm: None,
            })
    }

    fn telemetry_bar(&self, ui: &mut egui::Ui) {
        let units = Units::from_name(&self.config.ui.units);
        let scale = self.config.ui.text_scale.clamp(0.6, 4.0);
        let inputs = self.ride_inputs();
        // A grid, so the values spread across the whole width instead of
        // huddling on the left (the canvas mock-up has them as tiles).
        let metrics: Vec<(&str, String, bool)> = vec![
            (
                "Gear",
                self.session
                    .as_ref()
                    .map(|session| format!("{}/24", session.gear()))
                    .unwrap_or_else(|| "-".into()),
                true,
            ),
            ("Time", format_duration(self.engine.elapsed_s()), false),
            (
                "Distance",
                units.format_distance(self.engine.position_m()),
                false,
            ),
            ("Speed", units.format_speed(inputs.speed_kmh), false),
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
            (
                "Grade",
                format!("{:+.1} %", self.engine.grade_sent_pct()),
                false,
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
        let parts = status_parts(self.engine.state(), &self.devices, scanning);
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
                    StatusPart::State(state) => {
                        ui.label(
                            egui::RichText::new(state_word(*state))
                                .size(15.0 * scale)
                                .color(state_color(*state)),
                        );
                    }
                    StatusPart::Role { role, device } => match device {
                        Some(name) => {
                            ui.label(
                                egui::RichText::new(format!("{role} {name} ")).size(15.0 * scale),
                            );
                            tick_marker(ui, 15.0 * scale, STATUS_ONLINE);
                        }
                        None => {
                            ui.label(egui::RichText::new(format!("{role} ")).size(15.0 * scale));
                            cross_marker(ui, 15.0 * scale, STATUS_OFFLINE);
                        }
                    },
                }
            }
        });
        self.checklist_ui(ui, scale);
        self.finish_ui(ui, scale);
        // The running commentary lives in the terminal, where it can be piped and
        // searched; the window would only repeat it. A fault is the exception and
        // stays visible for good.
        if let Some(error) = &self.last_error {
            ui.label(
                egui::RichText::new(error)
                    .size(14.0 * scale)
                    .color(egui::Color32::from_rgb(235, 110, 100)),
            );
        }
    }

    /// The right-hand column: what is ahead on the route. The best-time
    /// comparison joins it once rides are archived.
    fn side_panel(&self, ui: &mut egui::Ui) {
        let scale = self.config.ui.text_scale.clamp(0.6, 4.0);
        let units = Units::from_name(&self.config.ui.units);
        self.shift_hint_ui(ui, scale);
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(egui::RichText::new("AHEAD").weak().size(13.0 * scale));
        ui.add_space(6.0);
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

        let advice = match trend {
            ShiftTrend::Steady => "no change needed".to_string(),
            ShiftTrend::Steepens | ShiftTrend::Eases => {
                let gears = gears_of(self.shift.delta_ema).max(1);
                format!(
                    "about {gears} {} {}",
                    if gears == 1 { "gear" } else { "gears" },
                    if trend == ShiftTrend::Steepens {
                        "easier"
                    } else {
                        "harder"
                    }
                )
            }
        };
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

    /// The start-up steps: pending ones listed, finished ones ticked and faded
    /// out, and the banner once the ride is ready to go.
    ///
    /// The markers are **painted**, not typed: egui's default font set has no
    /// `✓` (U+2713), so a glyph would come out as a box.
    fn checklist_ui(&self, ui: &mut egui::Ui, scale: f32) {
        // In a simulated run there is no trainer to wait for, so the start-up
        // checklist would sit there forever un-ticked and look broken.
        if let Some(speed) = self.sim_speed_kmh {
            ui.label(
                egui::RichText::new(format!(
                    "SIMULATION - no Bluetooth, driving the route at {speed:.0} km/h"
                ))
                .size(17.0 * scale)
                .color(egui::Color32::from_rgb(240, 205, 70)),
            );
            return;
        }
        let now = Instant::now();
        for step in &self.checklist {
            let marker = 17.0 * scale;
            match step.done {
                None => {
                    ui.horizontal(|ui| {
                        pending_marker(ui, marker, egui::Color32::from_gray(150));
                        ui.label(
                            egui::RichText::new(step.label)
                                .size(17.0 * scale)
                                .color(egui::Color32::from_gray(185)),
                        );
                    });
                }
                Some(at) => {
                    let age = now.duration_since(at).as_secs_f32();
                    if age >= STEP_FADE_S {
                        continue;
                    }
                    let alpha = (1.0 - age / STEP_FADE_S).clamp(0.0, 1.0);
                    let green = egui::Color32::from_rgb(90, 210, 110).gamma_multiply(alpha);
                    ui.horizontal(|ui| {
                        tick_marker(ui, marker, green);
                        ui.label(
                            egui::RichText::new(step.label)
                                .size(17.0 * scale)
                                .color(green),
                        );
                    });
                }
            }
        }
        if let Some(at) = self.ready_at {
            let age = now.duration_since(at).as_secs_f32();
            if age < READY_FADE_S {
                let alpha = if age < 6.0 {
                    1.0
                } else {
                    (1.0 - (age - 6.0) / (READY_FADE_S - 6.0)).clamp(0.0, 1.0)
                };
                ui.label(
                    egui::RichText::new("READY - GO!")
                        .size(46.0 * scale)
                        .strong()
                        .color(egui::Color32::from_rgb(120, 230, 140).gamma_multiply(alpha)),
                );
            }
        }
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
                .color(egui::Color32::from_rgb(240, 205, 70)),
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
                    egui::Color32::from_rgb(240, 205, 70),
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
            // Same three-step row as the start screen: the one that acts in amber, history one step
            // down, and the way to the next route as an outline.
            if crate::ui::style::button_enabled(
                ui,
                can_export,
                crate::ui::style::Variant::Primary,
                egui::RichText::new("Export ride (TCX + sidecar)").size(17.0 * scale),
            )
            .clicked()
            {
                self.export_ride();
            }
            if crate::ui::style::button(
                ui,
                crate::ui::style::Variant::Secondary,
                egui::RichText::new("History (h)").size(17.0 * scale),
            )
            .clicked()
            {
                self.toggle_history();
            }
            // The ride is over: the next thing a rider wants is the next route.
            if crate::ui::style::button(
                ui,
                crate::ui::style::Variant::Outline,
                egui::RichText::new("Routes (b)").size(17.0 * scale),
            )
            .clicked()
            {
                self.leave_to_routes = true;
            }
            if let Some(line) = &self.exported {
                ui.label(egui::RichText::new(line).size(15.0 * scale).weak());
            }
        });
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
        let dir = self.config.data_dir().join("rides");
        let meta = RideMeta::new(
            self.route_id.clone(),
            self.route_name.clone(),
            now_unix(),
            self.resistance.difficulty,
            self.config.record.record_gps,
            self.profile.total_distance_m,
            self.config.profile.bin_size_m,
        );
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
        let samples = recorder.samples().len();
        let journal = recorder.journal_path().to_path_buf();
        match recorder.finalize() {
            Ok(done) => {
                let units = Units::from_name(&self.config.ui.units);
                self.note(format!(
                    "ride written: {} ({samples} samples, {} in {})",
                    done.tcx.display(),
                    units.format_distance(done.meta.distance_m),
                    Units::format_duration(done.meta.duration_s)
                ));
                let summary = summary_line(units, &done.meta.summary);
                if !summary.is_empty() {
                    self.note(summary);
                }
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
        let dir = self.config.data_dir().join("rides");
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
        let dir = self.config.data_dir().join("rides");
        match crate::history::list_rides(&dir) {
            Ok(history) => {
                let broken = history.unreadable.len();
                self.note(format!(
                    "history: {} ride(s) in {}{}",
                    history.rides.len(),
                    dir.display(),
                    if broken > 0 {
                        format!(", {broken} unreadable")
                    } else {
                        String::new()
                    }
                ));
                // One reference per route, for the "best"/"+0:12" marks in the list.
                self.references = crate::compare::fastest_per_route(&history.rides);
                self.history = Some(history);
                self.build_history();
            }
            Err(err) => {
                let text = format!("cannot read the history: {err:#}");
                self.note(format!("error: {text}"));
                self.last_error = Some(text);
                self.history = None;
            }
        }
    }

    /// Everything the history table needs, worked out when the list is opened: the rows as their cells,
    /// and the picture of every ride.
    ///
    /// The built-in sessions are looked up by the **route id their shape produces**, because that is what
    /// a ride's sidecar carries: the id and nothing else about the route. The pictures of rides on files
    /// are kept in `history_pictures` across openings, so a file is read back once ever.
    fn build_history(&mut self) {
        self.profile_ids = crate::training::profiles_by_route_id(&self.config.profile);
        self.history_fixed.clear();

        let Some(history) = self.history.take() else {
            self.history_rows.clear();
            return;
        };
        let units = Units::from_name(&self.config.ui.units);
        let offset = crate::history::local_offset();
        let mut rows = Vec::with_capacity(history.rides.len());
        for ride in &history.rides {
            let meta = &ride.meta;
            let summary = &meta.summary;

            // Against the best of the same route: the best ride says so, a complete ride gets its gap,
            // and a ride that stopped early gets nothing - a shorter ride is not a faster one.
            let mut gap = String::new();
            let mut gap_colour = None;
            if let Some(reference) = self.references.get(&meta.route_id) {
                match crate::compare::standing(ride, reference) {
                    Some(crate::compare::Standing::Best) => {
                        gap = "best".to_string();
                        gap_colour = Some(HISTORY_BEST_COLOUR);
                    }
                    Some(crate::compare::Standing::Gap(delta)) => {
                        gap = Units::format_delta(delta);
                        gap_colour = Some(if delta <= 0.0 {
                            HISTORY_AHEAD_COLOUR
                        } else {
                            HISTORY_BEHIND_COLOUR
                        });
                    }
                    None => {}
                }
            }

            let picture = self.ride_picture(ride);
            rows.push(HistoryRow {
                cells: [
                    crate::history::format_started(meta.started_at_unix, offset),
                    meta.route_name
                        .clone()
                        .unwrap_or_else(|| "(unnamed route)".to_string()),
                    units.format_distance(meta.distance_m),
                    Units::format_duration(meta.duration_s),
                    summary
                        .avg_power_w
                        .map(|watts| format!("{watts:.0}"))
                        .unwrap_or_default(),
                    summary
                        .max_power_w
                        .map(|watts| format!("{watts}"))
                        .unwrap_or_default(),
                    summary
                        .avg_heart_rate_bpm
                        .map(|beats| format!("{beats:.0}"))
                        .unwrap_or_default(),
                    if summary.ascent_m > 0.5 {
                        units.format_elevation(summary.ascent_m)
                    } else {
                        String::new()
                    },
                    gap,
                ],
                gap_colour,
                picture,
            });
        }
        self.history_rows = rows;
        self.history = Some(history);
    }

    /// The shape of one ride, as its picture draws it: one gradient per column.
    ///
    /// A ride on a built-in session is drawn from the **definition** — the same numbers the start screen's
    /// route list draws, so a session looks the same in both lists — while a ride on a file has no
    /// definition and no shape in its sidecar, and its own TCX has to be read back. That read is why the
    /// file pictures are kept: a directory of rides costs what it costs once, not once per opening.
    fn ride_picture(&mut self, ride: &crate::history::RideEntry) -> Vec<f64> {
        if let Some((_, profile)) = self
            .profile_ids
            .iter()
            .find(|(id, _)| *id == ride.meta.route_id)
        {
            return crate::ui::profile::preview_grades(profile.distance_m(), |distance| {
                profile.grade_at(distance)
            });
        }
        if let Some(picture) = self.history_pictures.get(&ride.tcx) {
            return picture.clone();
        }
        let picture = crate::route::load::load(&ride.tcx)
            .map(|route| {
                let elevation = crate::route::profile::ElevationProfile::from_route(
                    &route,
                    &self.config.profile,
                );
                crate::ui::profile::preview_grades(elevation.total_distance_m, |distance| {
                    elevation
                        .at_distance(distance)
                        .map(|reading| reading.gradient_pct)
                        .unwrap_or(0.0)
                })
            })
            .unwrap_or_default();
        self.history_pictures
            .insert(ride.tcx.clone(), picture.clone());
        picture
    }

    /// The ride list, as a **table**: one row per archived ride, newest first — the picture of the ride,
    /// when it was, where, and what it cost.
    ///
    /// It takes the whole width of the drawing area the map would have, because a table that stops halfway
    /// across the window is a table the eye has to hunt through. Every column but the name is as wide as
    /// the widest value in it; the name takes what is left over, and gives way — its picture first, then
    /// its own width — when the window is narrow or the text is large. The heading row is outside the
    /// scrolling so that a reader can see what a number is without guessing.
    fn history_screen(&mut self, ui: &mut egui::Ui) {
        let scale = self.config.ui.text_scale.clamp(0.6, 4.0);
        let units = Units::from_name(&self.config.ui.units);
        let font = egui::FontId::proportional(crate::ui::style::ROW_PT * scale);
        let row_colour = ui.visuals().text_color();
        let head_colour = ui.visuals().weak_text_color();

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("History").size(30.0 * scale).strong());
            match &self.history {
                Some(history) => {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} rides - {} in total",
                            history.rides.len(),
                            units.format_distance(history.total_distance_m())
                        ))
                        .size(16.0 * scale)
                        .weak(),
                    );
                }
                None => {
                    ui.label(
                        egui::RichText::new("the ride directory could not be read")
                            .size(crate::ui::style::ROW_PT * scale)
                            .color(egui::Color32::from_rgb(235, 110, 100)),
                    );
                }
            }
        });
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);
        if self.history.is_none() {
            return;
        }
        if self.history_rows.is_empty() {
            ui.label(
                egui::RichText::new("no rides yet - a finished ride lands here")
                    .size(crate::ui::style::ROW_PT * scale)
                    .weak(),
            );
        }

        // The row: as tall as the picture or the text, whichever is taller, with air around it — the same
        // row the start screen's route list draws, because it is the same kind of line.
        let text_height = ui
            .painter()
            .layout_no_wrap("0".to_owned(), font.clone(), egui::Color32::PLACEHOLDER)
            .size()
            .y;
        let row_height = crate::ui::profile::PREVIEW.y.max(text_height) + 2.0 * HISTORY_ROW_PAD_Y;

        // The columns: what the numbers need, measured once for this opening, and what is left for the
        // name. The scroll bar floats over the content in egui, so the room it needs is held back here
        // rather than taken off the rows — the heading row and the rides have to add up to the same thing.
        if self.history_fixed.len() != HISTORY_COLUMNS.len() {
            self.history_fixed = history_column_widths(ui, &self.history_rows, &font);
        }
        let table = ui.available_width() - HISTORY_SCROLLBAR_ROOM;
        let numbers: f32 = self.history_fixed.iter().sum();
        let character = ui
            .painter()
            .layout_no_wrap(
                "0123456789".to_owned(),
                font.clone(),
                egui::Color32::PLACEHOLDER,
            )
            .size()
            .x
            / 10.0;
        let picture_width = crate::ui::profile::PREVIEW.x + HISTORY_PICTURE_GAP;
        let picture = table - numbers - picture_width >= HISTORY_MIN_NAME_CHARS * character;
        let mut widths = self.history_fixed.clone();
        widths[HISTORY_NAME] =
            (table - numbers - if picture { picture_width } else { 0.0 }).max(0.0);

        let heading = HistoryRow {
            cells: HISTORY_COLUMNS.map(|(heading, _)| heading.to_string()),
            gap_colour: None,
            picture: Vec::new(),
        };
        let (head_rect, _) =
            ui.allocate_exact_size(egui::vec2(table, row_height), egui::Sense::hover());
        draw_history_row(
            ui.painter(),
            head_rect,
            &heading,
            &widths,
            picture,
            &font,
            head_colour,
            self.config.profile.steep_max_pct,
        );

        // The width fills the drawing area (a table has to), the height shrinks to the rides there are —
        // so a full list runs off the bottom as it should, and a short one leaves the foot of the screen
        // to what is left to say.
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show_rows(ui, row_height, self.history_rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = HISTORY_ROW_SPACE;
                for index in range {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(table, row_height), egui::Sense::hover());
                    draw_history_row(
                        ui.painter(),
                        rect,
                        &self.history_rows[index],
                        &widths,
                        picture,
                        &font,
                        row_colour,
                        self.config.profile.steep_max_pct,
                    );
                }
            });

        // A ride that cannot be read is named, not hidden: the file is on disk, so a rider who sees the
        // count and not the ride would ask.
        for broken in self
            .history
            .as_ref()
            .map(|history| history.unreadable.as_slice())
            .unwrap_or(&[])
        {
            ui.label(
                egui::RichText::new(format!("unreadable: {broken}"))
                    .size(crate::ui::style::ROW_PT * scale)
                    .color(egui::Color32::from_rgb(235, 110, 100)),
            );
        }
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(format!(
                "h closes this - the files live in {}",
                self.config.data_dir().join("rides").display()
            ))
            .size(crate::ui::style::ROW_PT * scale)
            .weak(),
        );
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let mut shift: Option<i32> = None;
        let mut tune: Option<f64> = None;
        let mut rescan = false;
        let mut scale_by: Option<f32> = None;
        let mut toggle_history = false;
        let mut toggle_overlay = false;
        let mut end_ride = false;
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
        if toggle_overlay {
            self.set_overlay(ctx, !self.overlay);
        }
        if let Some(step) = tune
            && let Some(tuned) = tuned_resistance(self.resistance, step)
        {
            self.resistance = tuned;
            self.engine.set_resistance(tuned);
            self.tuned_surface_pct = Some(tuned.surface_pct);
            self.note(format!(
                "surface {:+.1} % constant (d/D to tune; saved to the config when the ride ends)",
                tuned.surface_pct
            ));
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
        if let Some(direction) = shift
            && let Some(session) = self.session.as_mut()
            && let Some(SessionEvent::Shift { gear, harder, .. }) = session.step_gear(direction)
        {
            self.note(format!(
                "gear {gear}/24 ({})  <- keyboard",
                if harder { "harder" } else { "easier" }
            ));
        }
    }
}

impl RustbikeApp {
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
            egui::vec2(1280.0, 720.0)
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
            // Remember what to come back to: the rider's own window size, not a default.
            self.full_size = Self::window_size_now(ctx).or(self.full_size);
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
        if let Some(size) = size {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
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
        let Some(asked) = self.window_size else {
            return;
        };
        let Some(current) = Self::window_size_now(ctx) else {
            return;
        };
        // Where the mode wants it: let go of both constraints and give the mode's own floor back, so
        // the rider can size the window himself again.
        if (current.x - asked.x).abs() <= 2.0 && (current.y - asked.y).abs() <= 2.0 {
            self.note(format!(
                "window: {:.0}x{:.0}, what the mode asked for is up",
                current.x, current.y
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
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(asked));
        if current.x < asked.x - 1.0 || current.y < asked.y - 1.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(asked));
        }
        if current.x > asked.x + 1.0 || current.y > asked.y + 1.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(asked));
        }
        // And the countdown running out is the second way out: a maximum may not outlive it. A minimum
        // left behind costs the rider nothing he had (the mode's floor was below it anyway), but a
        // maximum left behind would take his freedom to make the window bigger again.
        if self.window_settle == 0 {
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
            speed_kmh: inputs.speed_kmh,
            power_w: inputs.power_w.map(|w| w as u32),
            cadence_rpm: inputs.cadence_rpm.map(|c| c as u32),
            heart_rate_bpm: inputs.heart_rate_bpm.map(|h| h as u32),
            elapsed_s: self.engine.elapsed_s(),
            distance_m: self.engine.position_m(),
            units: Units::from_name(&self.config.ui.units),
        };
        if crate::ui::overlay::show(ui, &hud) {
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

        self.poll_session();
        self.advance(&ctx);
        self.handle_keys(&ctx);
        self.nudge_window_size(&ctx);
        self.sync_window(&ctx);
        self.track_window_size(&ctx);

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
                let playhead = Some(self.engine.position_m());
                // A generated profile is defined by its stretches, so the strip answers "what is being
                // asked of me" and draws the gradient on a fixed axis; a route from a file is a place,
                // so it keeps the elevation shape.
                let view = if self.profile_ride {
                    profile_view::View::Gradient
                } else {
                    profile_view::View::Elevation
                };
                let _ = profile_view::show(
                    ui,
                    &self.profile,
                    self.config.profile.steep_max_pct,
                    playhead,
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
                self.history_screen(ui);
                return;
            }
            // The ride is over: the end screen takes the map's place (nothing is
            // moving any more, and this is what the rider wants to read).
            if self.engine.state() == RideState::Finished {
                self.end_screen(ui);
                return;
            }
            // A training profile has no place, so a map of it would be a picture of nothing: what is
            // drawn instead is the session as a line — where this ride is, where the kilometres fall,
            // where the finish is, and where the reference ride was at this moment.
            if self.profile_ride {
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
                crate::ui::distance::show(ui, &bar);
                return;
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
    config: Config,
    options: Options,
    start: crate::ui::start::StartScreen,
    ride: Option<RustbikeApp>,
}

impl Root {
    pub fn new(config: Config, options: Options) -> Self {
        let start = crate::ui::start::StartScreen::new(
            &config,
            &options.config_path,
            options.difficulty,
            options.surface,
        );
        let mut root = Self {
            config,
            options: options.clone(),
            start,
            ride: None,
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
    fn begin_profile(&mut self, profile: &'static crate::training::TrainingProfile) {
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

    /// What every ride starts with: the flags from the command line and the surface the start
    /// screen is showing.
    fn launch(&self) -> Launch {
        Launch {
            resistance: self.start.resistance(),
            surface_crr: self.start.crr_for_trainer(),
            surface_kind: self.start.kind(),
            config_path: self.options.config_path.clone(),
            sim_speed_kmh: self.options.sim_speed_kmh,
            scan_seconds: self.options.scan_seconds,
            overlay: self.options.overlay,
            overlay_passthrough: self.options.overlay_passthrough,
            // A route out of a file has a place, so it gets the map; `begin_profile` says otherwise.
            profile_ride: false,
        }
    }

    /// Build the ride view for a route, wherever it came from — a file of the rider's, or a
    /// training profile's generated line.
    fn ride_this(&mut self, route: Route, launch: Launch) {
        let profile = ElevationProfile::from_route(&route, &self.config.profile);
        if profile.is_empty() {
            self.start.fail(format!(
                "{} carries no elevation data",
                route.name.as_deref().unwrap_or("the route")
            ));
            return;
        }
        let climbs = ClimbList::from_profile(&profile, &self.config.profile);
        self.ride = Some(RustbikeApp::new(
            self.config.clone(),
            route,
            profile,
            climbs,
            launch,
        ));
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
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Swap first, so exactly one of the two screens draws in a frame.
        if self.ride.as_ref().is_some_and(|ride| ride.leave_to_routes) {
            if let Some(mut ride) = self.ride.take() {
                // The ride is over (that is the only way here), but it is written out
                // now rather than left to the drop: the files are the ride.
                ride.finish_recording();
                ride.save_tuned();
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
                self.begin_profile(profile)
            }
        }
    }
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
                            .color(egui::Color32::from_rgb(255, 205, 80)),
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
const STATUS_ONLINE: egui::Color32 = egui::Color32::from_rgb(90, 210, 110);
/// Red: this device is not (or no longer) connected.
const STATUS_OFFLINE: egui::Color32 = egui::Color32::from_rgb(235, 110, 100);

/// A cross drawn with two strokes: the status line's mark for a device that is not
/// there. Painted for the same reason as the tick below.
fn cross_marker(ui: &mut egui::Ui, size: f32, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let stroke = egui::Stroke::new((size * 0.16).max(1.5), color);
    let pad = size * 0.18;
    let painter = ui.painter();
    painter.line_segment(
        [
            egui::pos2(rect.min.x + pad, rect.min.y + pad),
            egui::pos2(rect.max.x - pad, rect.max.y - pad),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(rect.max.x - pad, rect.min.y + pad),
            egui::pos2(rect.min.x + pad, rect.max.y - pad),
        ],
        stroke,
    );
}

/// A tick drawn with two strokes — see [`RustbikeApp::checklist_ui`] for why it
/// is not a font glyph.
fn tick_marker(ui: &mut egui::Ui, size: f32, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    let a = egui::pos2(rect.min.x + size * 0.10, rect.min.y + size * 0.52);
    let b = egui::pos2(rect.min.x + size * 0.38, rect.min.y + size * 0.80);
    let c = egui::pos2(rect.min.x + size * 0.90, rect.min.y + size * 0.16);
    let stroke = egui::Stroke::new((size * 0.16).max(1.5), color);
    painter.line_segment([a, b], stroke);
    painter.line_segment([b, c], stroke);
}

/// The marker for a step that is still pending: a small hollow ring.
fn pending_marker(ui: &mut egui::Ui, size: f32, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter().circle_stroke(
        rect.center(),
        size * 0.26,
        egui::Stroke::new((size * 0.10).max(1.0), color),
    );
}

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

    #[test]
    fn the_fallback_drive_runs_at_the_requested_simulation_speed() {
        // `--no-ble --speed 60` has to actually drive at 60; without the flag the
        // default stands. (That a constant speed moves the ride is pinned in
        // `ride`; this is the wiring the window does on top of it.)
        assert_eq!(fallback_speed(Some(60.0)), 60.0);
        assert_eq!(fallback_speed(None), SYNTHETIC_SPEED_KMH);
    }

    /// The status line as a whole, in the text form the marks stand for: `OK` is
    /// the green tick the window paints, `x` the red cross.
    ///
    /// The simulated ride is the case with no session at all: all three roles have
    /// to read as missing rather than disappearing.
    #[test]
    fn the_status_line_names_the_devices_of_the_session() {
        let mut devices = Devices::default();
        assert_eq!(
            status_line_text(&status_parts(RideState::Running, &devices, false)),
            "riding · trainer x · strap x · shifter x"
        );

        devices.joined(Role::Trainer, "KICKR CORE 3684");
        devices.joined(Role::Strap, "H6M 23038");
        devices.joined(Role::Controller, "Zwift Click");
        assert_eq!(
            status_line_text(&status_parts(RideState::Running, &devices, true)),
            "riding · trainer KICKR CORE 3684 OK · strap H6M 23038 OK · shifter Zwift Click OK · scanning"
        );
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
        };
        assert_eq!(tuned_resistance(at_top, 0.1), None);
        let below = tuned_resistance(at_top, -0.1).expect("down from the top");
        assert!((below.surface_pct - (TUNE_MAX_PCT - 0.1)).abs() < 1e-9);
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
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut app = root.ride.take().expect("the ride is up");
        assert_eq!(app.engine.state(), RideState::Running);

        let ctx = egui::Context::default();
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

    /// A built-in training profile starts a ride like any route does: its track is generated from
    /// the stretches, so there is no file to read and nothing that can be unreadable.
    #[test]
    fn a_training_profile_starts_a_ride() {
        for profile in crate::training::PROFILES {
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

            root.begin_profile(profile);

            let ride = root
                .ride
                .as_ref()
                .unwrap_or_else(|| panic!("{} did not start a ride", profile.name));
            assert_eq!(ride.route_name.as_deref(), Some(profile.name));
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
            status_parts(RideState::Running, &devices, false)[0],
            StatusPart::State(RideState::Running),
            "the line must open with the state"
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

    /// One role dropping leaves the other two alone — the Click shell drops and
    /// reconnects every few minutes on a real ride, and that is the moment the line
    /// has to be legible.
    #[test]
    fn a_lost_device_goes_red_without_taking_the_others_with_it() {
        let mut devices = Devices::default();
        devices.joined(Role::Trainer, "KICKR CORE 3684");
        devices.joined(Role::Strap, "H6M 23038");
        devices.joined(Role::Controller, "Zwift Click v2 (right shell)");
        devices.lost(Role::Strap);
        assert_eq!(
            status_line_text(&status_parts(RideState::Running, &devices, false)),
            "riding · trainer KICKR CORE 3684 OK · strap x · shifter Zwift Click v2 (right shell) OK"
        );

        // A session that goes down takes all three with it.
        devices.clear();
        assert_eq!(
            status_line_text(&status_parts(RideState::Running, &devices, false)),
            "riding · trainer x · strap x · shifter x"
        );
    }

    #[test]
    fn a_steepening_road_asks_for_an_easier_gear() {
        assert_eq!(trend_of(delta(3.0, 5.5)), ShiftTrend::Steepens);
        // 2.5 % of change, at 1.5 % per gear step.
        assert_eq!(gears_of(delta(3.0, 5.5)), 2);
        assert_eq!(trend_of(delta(3.0, 1.0)), ShiftTrend::Eases);
        assert_eq!(gears_of(delta(3.0, 1.0)), 1);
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
    /// One frame of the ride view, with the window (and what the app asked the window manager for)
    /// handed back to the test.
    struct Frame {
        rects: Vec<egui::epaint::RectShape>,
        commands: Vec<egui::ViewportCommand>,
    }

    fn ride_frame(ctx: &egui::Context, rect: egui::Rect, app: &mut RustbikeApp) -> Frame {
        let mut output = ctx.run_ui(
            egui::RawInput {
                // Only `screen_rect`, which is what eframe fills: no `inner_rect`, because the
                // compositor does not report one on Wayland (that was the bug).
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| app.draw(ui),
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
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = egui::Context::default();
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
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut stuck = root.ride.take().expect("the ride is up");
        let ctx = egui::Context::default();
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

    /// A ride in the history is a line in a list, exactly like a route on the start screen — "die
    /// Einträge der History genau so groß darstellen, wie jetzt bei der Streckenauswahl". Both take the
    /// size from one constant precisely so that this stays true; this reads what the history really
    /// draws, so a number typed in by hand again fails here.
    #[test]
    fn a_history_row_is_as_big_as_a_route_row() {
        let config = test_config("history-row-size");
        let rides = config.data_dir().join("rides");
        std::fs::create_dir_all(&rides).expect("the rides directory");
        let mut meta = crate::record::RideMeta::new(
            "route".into(),
            Some("Flat Loop".into()),
            1_700_000_000.0,
            1.0,
            true,
            1200.0,
            100.0,
        );
        meta.distance_m = 12_000.0;
        meta.summary = crate::record::RideSummary {
            samples: 15,
            ..crate::record::RideSummary::default()
        };
        std::fs::write(
            rides.join("ride-1.meta.json"),
            serde_json::to_string(&meta).expect("serialise the sidecar"),
        )
        .expect("write the sidecar");
        std::fs::write(rides.join("ride-1.tcx"), "<TrainingCenterDatabase/>")
            .expect("write a stand-in tcx");

        let mut root = Root::new(config, Options::default());
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut app = root.ride.take().expect("the ride is up");
        app.toggle_history();
        assert!(app.history.is_some(), "the sidecar is read");

        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.history_screen(ui),
        );
        output.textures_delta.clear();

        let row = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().contains("Flat Loop") => Some(text),
                _ => None,
            })
            .expect("the ride's row");
        let drawn = row.galley.job.sections[0].format.font_id.size;
        let scale = app.config.ui.text_scale.clamp(0.6, 4.0);
        assert_eq!(
            drawn,
            crate::ui::style::ROW_PT * scale,
            "the history row is {drawn} px; a route row is ROW_PT * text_scale"
        );
    }

    /// A sidecar in a scratch rides directory, so that a list of rides can be rendered without riding one.
    fn write_ride(
        rides: &std::path::Path,
        stem: &str,
        name: &str,
        route_id: &str,
        started: f64,
        distance_m: f64,
    ) {
        let mut meta = crate::record::RideMeta::new(
            route_id.into(),
            Some(name.into()),
            started,
            1.0,
            true,
            1200.0,
            100.0,
        );
        meta.distance_m = distance_m;
        meta.summary = crate::record::RideSummary {
            samples: 15,
            avg_power_w: Some(187.0),
            max_power_w: Some(412),
            avg_heart_rate_bpm: Some(142.0),
            ascent_m: 300.0,
            ..crate::record::RideSummary::default()
        };
        std::fs::write(
            rides.join(format!("{stem}.meta.json")),
            serde_json::to_string(&meta).expect("serialise the sidecar"),
        )
        .expect("write the sidecar");
        std::fs::copy(fixture("route.gpx"), rides.join(format!("{stem}.tcx")))
            .expect("stand in a route for the ride");
    }

    /// The history is a **table**: the numbers line up so that a column can be read down its length, the
    /// headings say what a column is, the table takes the whole width of the drawing area, and every row
    /// carries the picture of the ride that was ridden.
    #[test]
    fn the_history_table_lines_its_columns_up_and_fills_the_area() {
        let config = test_config("history-table");
        let rides = config.data_dir().join("rides");
        std::fs::create_dir_all(&rides).expect("the rides directory");
        // One ride on a built-in session (recognised by its route id, drawn from the definition) and one
        // on a file (whose shape has to be read back out of its TCX).
        let profile_id = crate::training::profiles_by_route_id(&config.profile)
            .into_iter()
            .find(|(_, profile)| profile.name.starts_with("Flat"))
            .map(|(id, _)| id)
            .expect("the flat session");
        write_ride(
            &rides,
            "ride-flat",
            "Flat 20 km",
            &profile_id,
            1_700_000_000.0,
            20_000.0,
        );
        write_ride(
            &rides,
            "ride-file",
            "Somewhere",
            "not-a-profile",
            1_600_000_000.0,
            5_400.0,
        );

        let mut root = Root::new(config, Options::default());
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut app = root.ride.take().expect("the ride is up");
        app.toggle_history();
        let rows = app.history_rows.len();
        assert_eq!(rows, 2, "both sidecars are read");

        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.history_screen(ui),
        );
        output.textures_delta.clear();

        let texts: Vec<&egui::epaint::TextShape> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        let find = |needle: &str| -> Vec<&egui::epaint::TextShape> {
            texts
                .iter()
                .filter(|text| text.galley.text() == needle)
                .copied()
                .collect()
        };
        let plates: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == crate::ui::profile::PREVIEW_BG
                        && (rect.rect.size() - crate::ui::profile::PREVIEW).length() < 1.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();

        // Every ride has its picture: one from the built-in definition, one read back out of the TCX.
        assert_eq!(plates.len(), rows, "one picture per ride: {plates:?}");

        // The headings say what the columns are ...
        for heading in [
            "when", "route", "distance", "time", "avg W", "max W", "bpm", "up", "gap",
        ] {
            assert_eq!(find(heading).len(), 1, "the heading {heading:?} is missing");
        }
        // ... and the numbers are right-aligned: the two rides' distances end on the same edge, which is
        // the whole reason for a table.
        let distances = find("20.00 km");
        let other = find("5.40 km");
        assert_eq!(
            (distances.len(), other.len()),
            (1, 1),
            "both distances are drawn"
        );
        let right = |text: &egui::epaint::TextShape| text.pos.x + text.galley.size().x;
        assert!(
            (right(distances[0]) - right(other[0])).abs() < 0.5,
            "the distance column is not aligned: {} and {}",
            right(distances[0]),
            right(other[0])
        );
        // The rides are named with the same left edge, and the name column starts to the right of the
        // picture that belongs to it.
        let names = find("Somewhere");
        assert_eq!(names.len(), 1, "the file ride is named");
        assert!(
            names[0].pos.x >= plates[0].right(),
            "the name starts at {}, the picture ends at {}",
            names[0].pos.x,
            plates[0].right()
        );
        // The table runs to the right edge of the drawing area, give or take the strip kept free for the
        // floating scroll bar.
        let widest = texts.iter().map(|text| right(text)).fold(0.0f32, f32::max);
        // The screen is rendered on its own, so its drawing area is the whole window, less the strip kept
        // free for the scroll bar: the table has to reach into it, not stop where its text happens to end.
        let area = 1400.0 - crate::app::HISTORY_SCROLLBAR_ROOM;
        assert!(
            widest > area - 8.0,
            "the table stops at {widest:.1} in {area:.1} of area"
        );
    }

    /// What the list says when there is nothing in it, or when a ride cannot be read, is the **same size
    /// as the rows around it** — they are lines of the same list, and a message twice the size of the list
    /// it interrupts is a message that shouts.
    #[test]
    fn the_history_list_speaks_at_the_size_of_its_rows() {
        let config = test_config("history-messages");
        let rides = config.data_dir().join("rides");
        std::fs::create_dir_all(&rides).expect("the rides directory");
        // One ride that can be read and one sidecar that cannot: both messages have to be in the list.
        write_ride(
            &rides,
            "ride-good",
            "Somewhere",
            "not-a-profile",
            1_700_000_000.0,
            12_400.0,
        );
        std::fs::write(rides.join("ride-broken.meta.json"), "{ not a sidecar")
            .expect("write a sidecar that cannot be read");

        let mut root = Root::new(config, Options::default());
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut app = root.ride.take().expect("the ride is up");
        app.toggle_history();

        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.history_screen(ui),
        );
        output.textures_delta.clear();

        let scale = app.config.ui.text_scale.clamp(0.6, 4.0);
        let size_of = |starts: &str| -> f32 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text().starts_with(starts) => {
                        Some(text.galley.job.sections[0].format.font_id.size)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("nothing in the list starts with {starts:?}"))
        };
        assert_eq!(
            size_of("unreadable:"),
            crate::ui::style::ROW_PT * scale,
            "an unreadable ride is named at the size of the rides around it"
        );
        assert_eq!(
            size_of("Somewhere"),
            crate::ui::style::ROW_PT * scale,
            "and a ride that could be read is the same size"
        );

        // And an empty list says so at the same size, rather than in a headline.
        let empty = test_config("history-empty");
        std::fs::create_dir_all(empty.data_dir().join("rides")).expect("the rides directory");
        let mut root = Root::new(empty, Options::default());
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut app = root.ride.take().expect("the ride is up");
        app.toggle_history();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| app.history_screen(ui),
        );
        output.textures_delta.clear();
        let empty_size = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with("no rides yet") => {
                    Some(text.galley.job.sections[0].format.font_id.size)
                }
                _ => None,
            })
            .expect("the empty list says so");
        assert_eq!(empty_size, crate::ui::style::ROW_PT * scale);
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
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut app = root.ride.take().expect("the ride is up");

        let ctx = egui::Context::default();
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
        root.begin_profile(&crate::training::PROFILES[0]);
        let mut app = root.ride.take().expect("the ride is up");
        let configured = app.config.map.panel_height;

        let ctx = egui::Context::default();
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
