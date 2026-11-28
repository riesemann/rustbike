//! The hardware side of getting ready: what the start screen shows while a ride is prepared.
//!
//! The connection used to happen **inside** the ride: the scan began when the ride did, and the ride
//! view carried the checklist — four start-up rows and a `READY - GO!` banner on the screen the rider
//! then looks at for the next hour. That is the cost this module removes: the rows are about the
//! *hardware*, not about the ride, so they belong where the ride is chosen.
//!
//! The session itself is owned by the start screen now ([`crate::ui::start::StartScreen`]); the ride
//! takes it over when it begins, and gets what this block learned handed to it as a plain value.
//!
//! The rows are a **status display, not a moment**: a device that is in keeps its tick and its name for
//! as long as it is in ("die einzelnen Connections der Liste ... nicht verschwinden, sondern ihren
//! Status wie am Anfang mit Haken (oder X) anzeigen"). That is what the one-line summary they replace
//! could not do — it was a sentence about the past, and a rider standing on the start page wants the
//! picture of now.
//!
//! There are **three** rows, one per device, and none for the handshake: the trainer's tick means "this ride
//! can use it" — it reported in **and** the slope was accepted — so the last leg of the handshake lives in
//! that tick instead of in a line of its own ("Ist das noch notwendig? 'Slope sent to the trainer'"), and the
//! foot says *waiting for the trainer* or *ready* in the same breath.

use std::time::Instant;

use egui::{RichText, Ui};

use crate::ble::Role;
use crate::ble::session::{Session, SessionEvent};

/// How long the `READY - GO!` banner shows once the slope was accepted.
///
/// The only thing on this panel that still fades: the rows are a state, and the banner is a moment.
const READY_FADE_S: f32 = 10.0;

/// The banner's own green — brighter than the tick's, because a banner is a moment and a tick is a
/// state.
const READY: egui::Color32 = egui::Color32::from_rgb(120, 230, 140);

/// One line of the connection: the role it is about, the device it is on, and where it stands.
struct Step {
    /// What the row is about — the role, or the last leg of the handshake for the slope.
    role: String,
    /// The device it is on, once something gave it a name (a configured remote's name comes from the
    /// config, before anything is connected).
    name: Option<String>,
    /// When it went in. The tick **stays**.
    done: Option<Instant>,
    /// A device that was in and went away, so the row shows a cross rather than a ring: "not there yet"
    /// and "gone" are two different things to be looking at.
    lost: bool,
}

/// What the connection column says about the fan.
///
/// A fan is not a device of the ride — nothing it sends belongs in a session, and it has to be switchable
/// off after one. But it *is* a device the rider assigned, and it can fail to answer, so it belongs in the
/// same list as the trainer, the strap and the shifter: one place to look before a ride says what is in.
#[derive(Debug, Clone, PartialEq)]
pub struct FanRow {
    /// The name the fan goes by (its own, as it announces itself; the address when it says nothing).
    pub name: String,
    /// What it says it is doing — `None` while it has not answered.
    pub state: Option<crate::ble::switchbot::State>,
    /// Why it is not there, when it is not.
    pub note: Option<String>,
}

impl FanRow {
    /// The row's text: the name, and what it is doing (or why it is not there).
    fn line(&self) -> String {
        let doing = match (&self.state, &self.note) {
            (Some(state), _) => format!(
                "{} at {} %",
                if state.running { "running" } else { "stopped" },
                state.speed
            ),
            (None, Some(note)) => note.clone(),
            (None, None) => "looking for it …".to_string(),
        };
        format!("{} · {doing}", self.name)
    }
}

/// What the start screen knows about the hardware of the ride that is being prepared.
pub struct Connect {
    steps: Vec<Step>,
    /// When the slope was accepted — the moment the ride became ridable, and where the banner's fade
    /// is measured from.
    ready_at: Option<Instant>,
    /// A synthetic ride has no hardware at all (`--no-ble`), and the block says so instead of waiting
    /// for devices that will never come.
    simulated: Option<f64>,
    /// The last thing worth repeating under the rows (a fault, a hint from the session).
    note: Option<String>,
    /// Why the session ended, when it did while this page was up.
    ///
    /// Read by the screen that owns the session ([`Connect::take_ended`]) so it lets go of it: a
    /// connection that ended must not stand in this column as a full set of ticks, and the next press of
    /// Connect has to be a fresh attempt rather than a resurrection.
    ended: Option<String>,
}

impl Connect {
    /// The block for a ride about to begin: `simulated` is `Some(speed)` for a synthetic ride, and
    /// `remote` names a configured handlebar remote when there is one.
    pub fn new(simulated: Option<f64>, remote: Option<&str>) -> Self {
        Self {
            steps: vec![
                Step {
                    role: "Trainer".into(),
                    name: None,
                    done: None,
                    lost: false,
                },
                Step {
                    role: "Heart-rate strap".into(),
                    name: None,
                    done: None,
                    lost: false,
                },
                Step {
                    // A configured remote is named in its row before anything is connected: the rider
                    // chose it in the config, and seeing which device a row is about is the point of the
                    // row. Whether it is *in* is the tick, not the name.
                    role: "Shifter".into(),
                    name: remote.map(str::to_string),
                    done: None,
                    lost: false,
                },
            ],
            ready_at: None,
            simulated,
            note: None,
            ended: None,
        }
    }

    /// Show the fan in the list, or take its row away when no fan is assigned.
    ///
    /// The row is a *state*, not a step of the connection: a fan is never part of the handshake the other
    /// rows are about, so it is appended after them and never holds anything up.
    pub fn set_fan(&mut self, fan: Option<&FanRow>) {
        let known = self.steps.iter().position(|step| step.role == "Fan");
        match (fan, known) {
            (Some(fan), None) => {
                self.steps.push(Step {
                    role: "Fan".into(),
                    name: Some(fan.line()),
                    done: fan.state.map(|_| Instant::now()),
                    lost: fan.note.is_some(),
                });
            }
            (Some(fan), Some(index)) => {
                let step = &mut self.steps[index];
                step.name = Some(fan.line());
                step.lost = fan.note.is_some();
                // A tick that stays: it said it was there, and the row keeps saying so until it does not.
                if fan.state.is_some() && step.done.is_none() {
                    step.done = Some(Instant::now());
                }
            }
            (None, Some(index)) => {
                self.steps.remove(index);
            }
            (None, None) => {}
        }
    }

    /// Start over: every row back to waiting, so a fresh connection has somewhere to report into.
    ///
    /// The rows are a *memory* of this attempt — a tick that stayed from the last one would claim a
    /// device is in while the new attempt has not heard from it at all.
    ///
    /// `ready` is whether the session this column is now pointed at has **already** been through the
    /// handshake. A fresh attempt passes `false` and starts from an empty column; a connection that was
    /// handed back after a ride passes `true`, because that connection did not change — and without it
    /// the app announced "trainer ready - the ride can start" a second time the moment a ride ended
    /// ([`crate::ui::start::StartScreen::adopt_hardware`]).
    pub fn restart(&mut self, ready: bool) {
        for step in &mut self.steps {
            step.done = None;
            step.lost = false;
            step.name = None;
        }
        self.ready_at = ready.then(Instant::now);
        self.note = None;
    }

    /// Drain the session and follow it: this is what moves the handshake forward, so it has to run
    /// every frame the start screen is up. Returns the lines worth printing to the terminal.
    pub fn poll(&mut self, session: Option<&mut Session>) -> Vec<String> {
        let mut notes = Vec::new();
        let Some(session) = session else {
            return notes;
        };
        // Scanning is the state a rider has to know about: the trainer is *not* connected while it
        // runs, and its gear is whatever the last session left behind.
        if session.is_scanning() {
            notes.push("scanning for the trainer and the strap …".to_string());
        }
        for event in session.poll() {
            match event {
                SessionEvent::Connected(info) => {
                    // The name, but **no tick yet**: the trainer is talking, and whether the ride can use it
                    // is the handshake's answer (`session.is_ready()`, below).
                    if let Some(step) = self.steps.get_mut(0) {
                        step.name = Some(info.name.clone());
                        step.lost = false;
                    }
                    notes.push(format!("trainer: {} ({})", info.name, info.id));
                }
                SessionEvent::Peer {
                    role,
                    name,
                    battery,
                    ..
                } => {
                    match role {
                        Role::Trainer => {}
                        Role::Strap => self.joined(1, &name),
                        Role::Controller => self.joined(2, &name),
                    }
                    notes.push(match battery {
                        Some(percent) => format!("{} {name} ({percent} %)", role.as_str()),
                        None => format!("{} {name}", role.as_str()),
                    });
                }
                SessionEvent::PeerLost { role, name, reason } => {
                    // The row keeps the name and takes the cross: which device went away is the first
                    // thing a rider wants to know when his resistance or his heart rate stops.
                    let index = match role {
                        Role::Trainer => 0,
                        Role::Strap => 1,
                        Role::Controller => 2,
                    };
                    if let Some(step) = self.steps.get_mut(index) {
                        step.name = Some(name.clone());
                        step.lost = true;
                    }
                    notes.push(format!("{} {name} left: {reason}", role.as_str()));
                }
                SessionEvent::ScanFinished { count } => {
                    notes.push(format!("scan finished: {count} device(s)"))
                }
                SessionEvent::Adapter(text) => notes.push(format!("adapter {text}")),
                SessionEvent::Note(text) => notes.push(text),
                SessionEvent::Error(text) => notes.push(format!("error: {text}")),
                SessionEvent::Disconnected { reason, .. } => {
                    self.end(reason.clone());
                    notes.push(format!("connection ended: {reason}"));
                }
                // The ride's own business: the scan's device list, telemetry and gear changes.
                SessionEvent::Device(_)
                | SessionEvent::Telemetry(_)
                | SessionEvent::Shift { .. } => {}
            }
        }
        // The handshake's last step is the slope: the tick on the trainer's row **is** that answer, and a ride
        // is ridable once it is there.
        if session.is_ready() && self.ready_at.is_none() {
            self.ready_at = Some(Instant::now());
            self.mark(0);
            notes.push("trainer ready - the ride can start".into());
        }
        if let Some(note) = notes.iter().rev().find(|line| line.starts_with("error")) {
            self.note = Some(note.clone());
        }
        notes
    }

    /// The session is over: the rows go back to waiting, and the reason is kept.
    ///
    /// The screen that owns the session reads it ([`Connect::take_ended`]) and lets go of it, so the
    /// column cannot go on showing a connection that is not there any more — and a ride cannot be started
    /// on a session that is already over ("trotzdem gestartet ... keine Fahrt möglich").
    fn end(&mut self, reason: String) {
        // A connection that is over is not ready: whatever the column showed, the next attempt starts
        // from an empty one.
        self.restart(false);
        self.note = Some(format!("connection ended: {reason}"));
        self.ended = Some(reason);
    }

    /// Why the session ended — once. The screen that owns the session has to let go of it when this
    /// says something, or the next "start" happens on a session that is already over.
    pub fn take_ended(&mut self) -> Option<String> {
        self.ended.take()
    }

    /// Whether the hardware the ride needs is in: the trainer, with its handshake done.
    ///
    /// Deliberately *not* "everything": the strap is optional and the pucks are the rider's own
    /// business, so a ride with a trainer and no strap starts happily — that is what the tick rows
    /// are for, and they say exactly which one is missing. A trainer that **went away is not ready**,
    /// which is the whole difference the cross makes.
    pub fn ready(&self) -> bool {
        self.simulated.is_some() || self.steps[0].done.is_some() && !self.steps[0].lost
    }

    /// The trainer, strap and shifter the ride starts with — the rows that are in, and only those.
    ///
    /// A row that is still waiting or went away has no name to hand over, and the ride then starts
    /// without that device instead of believing in one.
    pub fn devices(&self) -> super::start::HardwareNames {
        let name = |index: usize| -> Option<String> {
            let step = self.steps.get(index)?;
            (step.done.is_some() && !step.lost)
                .then(|| step.name.clone())
                .flatten()
        };
        (name(0), name(1), name(2))
    }

    /// The devices a connection that is already standing is talking to.
    ///
    /// Used when the home screen takes the connection back from a ride that just ended: the rows are
    /// filled in with what that ride was talking to, instead of standing there as the empty rings of an
    /// attempt that never started.
    pub fn set_devices(&mut self, devices: &crate::ui::start::HardwareNames) {
        for (index, name) in [&devices.0, &devices.1, &devices.2].iter().enumerate() {
            if let Some(name) = name {
                self.joined(index, name);
            }
        }
    }

    /// The handlebar remote's reader is up, and this is what it is called.
    ///
    /// It ticks the shifter row: a configured remote is connected by the *app* rather than found in a
    /// scan, so nothing else would ever report it. `None` (no reader — not configured, missing or
    /// busy) leaves the row as it is, which is the truth.
    pub fn set_remote(&mut self, label: Option<String>) {
        if let Some(label) = label {
            self.joined(2, &label);
        }
    }

    /// Whether the banner is still fading, so the screen keeps repainting through it.
    pub fn animating(&self) -> bool {
        self.ready_at
            .is_some_and(|at| Instant::now().duration_since(at).as_secs_f32() < READY_FADE_S)
    }

    /// Draw the block: the rows, the fault under them, and the banner once everything is in.
    ///
    /// `busy` is "a connection is being set up right now", and it is the one state that has to *move*: a
    /// rider who has just pressed Connect is watching this column, and a screen that says nothing for the
    /// four seconds a scan takes looks like a button that did not work. Hence the spinner.
    pub fn ui(&mut self, ui: &mut Ui, scale: f32, busy: bool) {
        // The same padding every other panel of the app keeps, so the column does not sit against the
        // window's edge ("connection panel mit padding, wie die anderen panels").
        crate::ui::style::padded(ui, |ui| self.body(ui, scale, busy));
    }

    fn body(&mut self, ui: &mut Ui, scale: f32, busy: bool) {
        crate::ui::style::section_label(ui, "CONNECTION", scale);
        if let Some(speed) = self.simulated {
            ui.label(
                RichText::new(format!("simulated ride at {speed:.0} km/h - no Bluetooth"))
                    .size(15.0 * scale),
            );
            return;
        }
        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("connecting …").size(15.0 * scale));
            });
        }
        for index in 0..self.steps.len() {
            // The device's name is part of the row: the summary line that used to stand under the rows is
            // gone, so this is where a rider reads what he is connected to.
            let label = match self.device_of(index) {
                Some(name) => format!("{}: {name}", self.steps[index].role),
                None => self.steps[index].role.clone(),
            };
            let (colour, marker) = if self.steps[index].lost {
                (crate::ui::style::FAULT, Marker::Cross)
            } else if self.steps[index].done.is_some() {
                (crate::ui::style::OK, Marker::Tick)
            } else {
                (crate::ui::style::GREY, Marker::Ring)
            };
            ui.horizontal(|ui| {
                marker.draw(ui, 15.0 * scale, colour);
                ui.label(RichText::new(label).size(15.0 * scale).color(colour));
            });
        }
        // A trainer that is talking but has not handed control over yet: said here, once, in grey — the tick
        // on its row is *that* answer, and a row that stays an empty ring with no word next to it is the one
        // state this panel could not be diagnosed in ("is the trainer in, or is the app stuck?").
        let trainer_waiting = self.simulated.is_none()
            && self.ready_at.is_none()
            && self.steps[0].name.is_some()
            && self.steps[0].done.is_none()
            && !self.steps[0].lost;
        if trainer_waiting {
            ui.label(
                RichText::new("waiting for the trainer to accept the slope")
                    .size(13.0 * scale)
                    .color(crate::ui::style::GREY),
            );
        }
        if let Some(note) = &self.note {
            ui.label(
                RichText::new(note)
                    .size(13.0 * scale)
                    .color(crate::ui::style::FAULT),
            );
        }
        if let Some(at) = self.ready_at {
            let age = Instant::now().duration_since(at).as_secs_f32();
            if age < READY_FADE_S {
                let alpha = if age < 6.0 {
                    1.0
                } else {
                    (1.0 - (age - 6.0) / (READY_FADE_S - 6.0)).clamp(0.0, 1.0)
                };
                ui.add_space(4.0);
                ui.label(
                    RichText::new("READY - GO!")
                        .size(30.0 * scale)
                        .strong()
                        .color(READY.gamma_multiply(alpha)),
                );
            }
        }
    }

    /// The device a row is about, once something named it.
    fn device_of(&self, index: usize) -> Option<&str> {
        self.steps.get(index)?.name.as_deref()
    }

    /// A row's device reported in.
    fn joined(&mut self, index: usize, name: &str) {
        if let Some(step) = self.steps.get_mut(index) {
            step.name = Some(name.to_string());
            step.lost = false;
            if step.done.is_none() {
                step.done = Some(Instant::now());
            }
        }
    }

    /// Tick a row off that has no device of its own (the slope).
    fn mark(&mut self, index: usize) {
        if let Some(step) = self.steps.get_mut(index)
            && step.done.is_none()
        {
            step.done = Some(Instant::now());
        }
    }
}

/// Which mark a row carries.
///
/// All three are **painted**, never typed: egui's default fonts have neither a check mark nor a cross,
/// and a column of boxes is worse than no column at all.
enum Marker {
    /// Still waiting: a small hollow ring.
    Ring,
    /// In: the same green tick the ride's status line paints.
    Tick,
    /// Was in, went away.
    Cross,
}

impl Marker {
    fn draw(self, ui: &mut Ui, size: f32, colour: egui::Color32) {
        match self {
            Self::Ring => pending_marker(ui, size, colour),
            Self::Tick => crate::ui::style::tick_marker(ui, size, colour),
            Self::Cross => crate::ui::style::cross_marker(ui, size, colour),
        }
    }
}

/// The marker for a row that is still waiting: a small hollow ring.
fn pending_marker(ui: &mut Ui, size: f32, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter().circle_stroke(
        rect.center(),
        size * 0.26,
        egui::Stroke::new((size * 0.10).max(1.0), color),
    );
}

/// The row labels as they are drawn, for a test that has no session to fill them with.
#[cfg(test)]
impl Connect {
    fn labels(&self) -> Vec<String> {
        (0..self.steps.len())
            .map(|index| match self.device_of(index) {
                Some(name) => format!("{}: {name}", self.steps[index].role),
                None => self.steps[index].role.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    /// The fan is one more row in the connection list: it appears with what it is doing, it goes red with a
    /// reason when it cannot be reached, and it disappears again when no fan is assigned. It is **not** part
    /// of the handshake the other rows are about — a fan never holds a ride up.
    #[test]
    fn the_fan_gets_its_own_row_and_never_holds_anything_up() {
        let mut connect = Connect::new(None, None);
        assert_eq!(connect.steps.len(), 3, "trainer, strap, shifter");

        let running = FanRow {
            name: "WoFan2".into(),
            state: Some(crate::ble::switchbot::State {
                sequence: 1,
                running: true,
                mode: 1,
                night_light: 0,
                sideways: false,
                up_and_down: false,
                battery: 60,
                charging: false,
                speed: 40,
            }),
            note: None,
        };
        connect.set_fan(Some(&running));
        assert_eq!(connect.steps.len(), 4, "and the fan");
        let row = connect
            .steps
            .iter()
            .find(|step| step.role == "Fan")
            .expect("the fan's row");
        assert_eq!(row.name.as_deref(), Some("WoFan2 · running at 40 %"));
        assert!(row.done.is_some(), "a tick once it has answered");
        assert!(!row.lost);

        // A fan that is switched off at the wall is a row with a reason, not a silent ring.
        let missing = FanRow {
            name: "WoFan2".into(),
            state: None,
            note: Some("not reachable - it did not answer a 4 s scan".into()),
        };
        connect.set_fan(Some(&missing));
        let row = connect
            .steps
            .iter()
            .find(|step| step.role == "Fan")
            .expect("still there");
        assert_eq!(
            row.name.as_deref(),
            Some("WoFan2 · not reachable - it did not answer a 4 s scan")
        );
        assert!(row.lost, "a cross, not a ring");

        connect.set_fan(None);
        assert_eq!(connect.steps.len(), 3, "no fan assigned, no row");
    }

    use super::*;

    /// What the block says with no session at all — the verdicts a rider sees before the radio has said
    /// anything, pinned without a trainer in the room.
    #[test]
    fn a_ride_waits_until_its_trainer_is_in() {
        let waiting = Connect::new(None, None);
        assert!(!waiting.ready(), "no hardware, no ride");
        assert_eq!(waiting.devices(), (None, None, None));

        // A configured remote is named in its own row, so the rider sees which device the app means.
        let with_remote = Connect::new(None, Some("QXS-001 Keyboard"));
        assert!(
            with_remote
                .labels()
                .iter()
                .any(|label| label.contains("QXS-001 Keyboard")),
            "the remote belongs in the shifter row: {:?}",
            with_remote.labels()
        );
        assert!(!with_remote.ready(), "a remote is not a trainer");

        // A synthetic ride has no hardware to wait for, and must not sit there looking broken.
        assert!(Connect::new(Some(25.0), None).ready());
    }

    /// The remote is connected by the app, not found in a scan: its reader is what ticks the shifter row,
    /// and it also names the device the row is about.
    #[test]
    fn a_remote_that_is_reading_ticks_its_own_row() {
        let mut connect = Connect::new(None, Some("QXS-001 Keyboard"));
        assert_eq!(connect.devices().2, None, "nothing is in yet");
        assert!(
            connect.labels()[2].contains("QXS-001 Keyboard"),
            "but the row says which remote it is about: {:?}",
            connect.labels()
        );

        connect.set_remote(Some("QXS-001 Keyboard".into()));
        assert_eq!(connect.devices().2.as_deref(), Some("QXS-001 Keyboard"));
        assert!(!connect.ready(), "the trainer decides that, not the remote");

        // A remote that is not there (no reader) must not tick anything.
        let mut absent = Connect::new(None, Some("QXS-001 Keyboard"));
        absent.set_remote(None);
        assert_eq!(absent.devices().2, None);
    }

    /// A session that ends by itself leaves nothing behind that could be mistaken for a connection: the
    /// rows go back to waiting, the verdict goes back to "not ready", and the screen that owns the session
    /// is told why so it can let go.
    #[test]
    fn an_ended_session_leaves_no_ticks_and_is_not_ready() {
        let mut connect = Connect::new(None, None);
        connect.joined(0, "KICKR CORE 3684");
        connect.joined(1, "H6M 23038");
        assert!(connect.ready());

        connect.end("trainer KICKR CORE 3684: no data after 1693 packets".into());
        assert!(
            !connect.ready(),
            "a connection that ended is not a connection"
        );
        assert_eq!(connect.devices(), (None, None, None));
        assert!(
            connect
                .labels()
                .iter()
                .all(|label| !label.contains("KICKR")),
            "no row keeps a name that is not connected any more: {:?}",
            connect.labels()
        );
        assert_eq!(
            connect.take_ended().as_deref(),
            Some("trainer KICKR CORE 3684: no data after 1693 packets"),
            "and the reason is handed over once"
        );
        assert_eq!(connect.take_ended(), None, "only once");
    }

    /// A device that goes away keeps its row and takes a cross: it is neither "still waiting" nor
    /// "connected", and the ride must not be started believing in it.
    #[test]
    fn a_lost_trainer_keeps_its_row_and_is_not_ready() {
        let mut connect = Connect::new(None, None);
        connect.joined(0, "KICKR CORE 3684");
        assert!(
            connect.ready(),
            "a trainer that is in makes the ride ridable"
        );
        assert_eq!(connect.devices().0.as_deref(), Some("KICKR CORE 3684"));

        // The row keeps the name, and the verdict changes: this is the difference a cross makes.
        if let Some(step) = connect.steps.get_mut(0) {
            step.lost = true;
        }
        assert!(
            !connect.ready(),
            "a trainer that went away is not a trainer"
        );
        assert_eq!(
            connect.devices().0,
            None,
            "and the ride is not started believing in it"
        );
        assert!(
            connect.labels()[0].contains("KICKR CORE 3684"),
            "the row still says which device went: {:?}",
            connect.labels()
        );

        // A fresh attempt clears the cross and the name with it.
        connect.restart(false);
        assert_eq!(connect.devices(), (None, None, None));
        assert!(
            !connect.labels()[0].contains("KICKR"),
            "a restarted row is waiting, not remembering: {:?}",
            connect.labels()
        );
    }

    /// A connection handed back after a ride is the **same** connection: its rows are filled in again
    /// from the session, and it must not be announced a second time. It was, until `restart` learned
    /// the difference — the log read "trainer ready - the ride can start" right under the finished
    /// ride's summary.
    #[test]
    fn a_restart_can_keep_a_handshake_that_is_still_there() {
        let mut connect = Connect::new(None, None);
        connect.joined(0, "KICKR CORE 3684");
        connect.mark(0);
        // What `poll` does the moment the session comes through the handshake.
        connect.ready_at = Some(Instant::now());

        connect.restart(true);
        assert!(
            connect.ready_at.is_some(),
            "the connection did not change, so its announcement stands"
        );
        assert_eq!(
            connect.devices().0,
            None,
            "but the rows wait to be filled in"
        );

        connect.restart(false);
        assert!(
            connect.ready_at.is_none(),
            "a fresh attempt is announced when it is ready, not before"
        );
    }
}
