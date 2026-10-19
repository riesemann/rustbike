//! A live BLE session for the GUI.
//!
//! The worker runs on its own tokio runtime; the UI thread never blocks on it.
//! `poll()` drains whatever arrived since the last frame and drives the FTMS
//! handshake and the virtual shifting, so the app only has to read the events.
//!
//! This is the same sequence the headless probe runs (see [`crate::ble::probe`]):
//! Request Control → Start/Resume → the slope from `0x11`, plus the `RideOn`
//! handshake and the start gear on the shifting channel. Without the gear the
//! trainer stays in whatever it last held — on a Zwift Cog that can be the
//! hardest one, and every slope is then fought without gears.

use anyhow::{Context, Result};

use std::time::{Duration, Instant};

use crate::ble::ftms::{self, StopAction};
use crate::ble::hrs::Contact;
use crate::ble::shift::{Controller as ShiftController, Ignored, Press, RepeatLog, Shifter};
use crate::ble::zwift::ControllerKind;
use crate::ble::{
    Ble, Command, DeviceInfo, Event, Role, SessionInfo, Target, ble_config, controller_label,
    pick_controllers, pick_shifter, pick_strap, pick_trainer, shift_controller, uuids, zwift,
};
use crate::config::{Config, PuckMode};
use crate::ride::Inputs;

/// What the session reports to the UI, drained once per frame.
#[derive(Debug, Clone)]
pub enum SessionEvent {
    Adapter(String),
    Device(DeviceInfo),
    ScanFinished {
        count: usize,
    },
    Connected(Box<SessionInfo>),
    Peer {
        role: Role,
        name: String,
        battery: Option<u8>,
        firmware: Option<String>,
    },
    PeerLost {
        role: Role,
        name: String,
        reason: String,
    },
    /// The trainer's telemetry, ready to feed the ride engine.
    Telemetry(Inputs),
    /// A shift happened.
    Shift {
        gear: usize,
        harder: bool,
        from: Option<String>,
    },
    Note(String),
    Error(String),
    Disconnected {
        reason: String,
        packets: u64,
    },
}

/// Where the FTMS handshake currently is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Scanning,
    Handshaking,
    Ready,
}

pub struct Session {
    /// Owns the worker's runtime; dropping the session stops the worker.
    _runtime: tokio::runtime::Runtime,
    ble: Ble,
    shifter: Shifter,
    devices: Vec<DeviceInfo>,
    trainer_match: String,
    hr_match: String,
    connect_hr: bool,
    send_on_connect: bool,
    /// Which Click v2 shell(s) to connect.
    pucks: PuckMode,
    phase: Phase,
    /// The grade last sent, so a repeated value is not re-sent.
    last_grade: Option<f64>,
    last_hr: Option<u16>,
    /// The most recent telemetry, for the next engine tick.
    inputs: Inputs,
    /// Condenses a press's repeat frames into one line (see [`RepeatLog`]).
    repeats: RepeatLog,
    /// The shells taking part, with their kind — the keep-alive needs to know who
    /// to nudge.
    controllers: Vec<(String, Option<ControllerKind>)>,
    /// The shells' keep-alive clock (see [`Keepalive`]).
    keepalive: Keepalive,
    /// The scan window for the first scan, in seconds (the window's `--scan`, or
    /// the configured value), so the log can say what it really used.
    pub scan_seconds: u64,
    pub trainer_name: Option<String>,
    pub peers: Vec<String>,
    pub packets: u64,
}

impl Session {
    /// Start the worker and begin scanning.
    ///
    /// `scan_seconds` overrides the configured scan window — the pucks only
    /// advertise for a moment after a tap, so a rider who needs a longer window
    /// than `[ble] scan_timeout_secs` gets one from the command line.
    pub fn start(config: &Config, scan_seconds: Option<u64>) -> Result<Self> {
        let runtime = tokio::runtime::Runtime::new().context("building the tokio runtime")?;
        let mut ble_config = ble_config(config);
        if let Some(seconds) = scan_seconds {
            ble_config.scan_timeout = std::time::Duration::from_secs(seconds.max(1));
        }
        // `Ble::spawn` uses `tokio::spawn`, so it has to run inside the runtime.
        let ble = runtime.block_on(async { Ble::spawn(ble_config) });
        Ok(Self {
            _runtime: runtime,
            ble,
            shifter: Shifter::new(config.shifting.default_gear),
            devices: Vec::new(),
            trainer_match: config.trainer.name_match.clone(),
            hr_match: config.heartrate.name_match.clone(),
            connect_hr: true,
            send_on_connect: config.shifting.send_on_connect,
            pucks: config.shifting.pucks,
            phase: Phase::Scanning,
            last_grade: None,
            last_hr: None,
            inputs: Inputs::default(),
            repeats: RepeatLog::default(),
            controllers: Vec::new(),
            keepalive: Keepalive::default(),
            scan_seconds: scan_seconds.unwrap_or(config.ble.scan_timeout_secs).max(1),
            trainer_name: None,
            peers: Vec::new(),
            packets: 0,
        })
    }

    /// The gear currently selected.
    pub fn gear(&self) -> usize {
        self.shifter.gear()
    }

    pub fn gear_ratio(&self) -> f64 {
        self.shifter.ratio()
    }

    /// Whether the handshake finished and the slope may be sent.
    pub fn is_ready(&self) -> bool {
        self.phase == Phase::Ready
    }

    pub fn is_scanning(&self) -> bool {
        self.phase == Phase::Scanning
    }

    /// The latest telemetry, without draining.
    pub fn inputs(&self) -> Inputs {
        self.inputs
    }

    pub fn heart_rate(&self) -> Option<u16> {
        self.last_hr
    }

    /// One gear up/down (the keyboard path; the pucks go through `poll`).
    pub fn step_gear(&mut self, direction: i32) -> Option<SessionEvent> {
        let shift = self.shifter.step(direction)?;
        self.send_shift(&shift);
        Some(SessionEvent::Shift {
            gear: shift.gear,
            harder: shift.direction == "harder",
            from: None,
        })
    }

    /// Send a slope to the trainer (FTMS `0x11`), if it changed.
    pub fn set_grade(&mut self, grade_pct: f64) {
        if !self.is_ready() {
            return;
        }
        if let Some(previous) = self.last_grade
            && (previous - grade_pct).abs() < 0.05
        {
            return;
        }
        self.last_grade = Some(grade_pct);
        self.ble.send_now(Command::Write {
            uuid: uuids::FTMS_CONTROL_POINT,
            value: ftms::set_simulation_parameters(grade_pct, 0.0, 0.004, 0.51),
        });
    }

    /// Stop the trainer and end the session.
    pub fn stop(&mut self) {
        self.ble.send_now(Command::Write {
            uuid: uuids::FTMS_CONTROL_POINT,
            value: ftms::stop_pause(StopAction::Stop),
        });
        self.ble.send_now(Command::Disconnect);
    }

    /// End the session and scan again — for pucks that were still asleep when
    /// the first scan ran (they advertise only once they are tapped).
    pub fn rescan(&mut self) {
        self.devices.clear();
        self.peers.clear();
        self.phase = Phase::Scanning;
        self.last_grade = None;
        self.shifter.set_controllers(Vec::new());
        self.ble.send_now(Command::Disconnect);
        self.ble.send_now(Command::Scan);
    }

    /// Drain everything the worker produced and drive the handshake.
    pub fn poll(&mut self) -> Vec<SessionEvent> {
        let mut out = Vec::new();
        while let Some(event) = self.ble.poll() {
            self.handle(event, &mut out);
        }
        self.nudge_shells();
        out
    }

    /// Keep the shells awake.
    ///
    /// A Zwift Click falls asleep after about a minute without an info request —
    /// that is the reference implementation's finding and the reason its ESP32
    /// port sends one every 5 s, with the full greeting every 30 s. The probe has
    /// done this from the start; the ride path did not, and a ride lasts an hour:
    /// on the first ride test the shell's link kept dropping and coming back.
    /// "The reconnect works" is not a fix — not letting it fall asleep is.
    fn nudge_shells(&mut self) {
        if !self.send_on_connect || self.controllers.is_empty() || self.phase == Phase::Scanning {
            return;
        }
        let Some(greeting) = self.keepalive.due(Instant::now()) else {
            return;
        };
        // The greeting frame carries the role's own trailer, so the kind has to
        // come along (`02 03` for the v2 pair, `01 03` for a Click, `01 04` for a
        // Play); the plain nudge is one frame for all of them.
        for (id, kind) in &self.controllers {
            let value = if greeting {
                zwift::start_command(*kind)
            } else {
                zwift::INFO_REQUEST.to_vec()
            };
            self.ble.send_now(Command::WritePeer {
                id: id.clone(),
                uuid: uuids::VS_WRITE,
                value,
            });
        }
    }

    fn handle(&mut self, event: Event, out: &mut Vec<SessionEvent>) {
        match event {
            Event::Adapter { name, state } => {
                out.push(SessionEvent::Adapter(format!("{name} ({state})")));
            }
            Event::Device(info) => {
                if !self.devices.iter().any(|device| device.id == info.id) {
                    out.push(SessionEvent::Device(info.clone()));
                    self.devices.push(info);
                }
            }
            Event::ScanFinished { count } => {
                out.push(SessionEvent::ScanFinished { count });
                if self.phase == Phase::Scanning {
                    self.connect_group(out);
                }
            }
            Event::Connecting(id) => out.push(SessionEvent::Note(format!("connecting to {id}"))),
            Event::Connected(info) => {
                self.trainer_name = Some(info.name.clone());
                // Request Control, then open the shifting channel and set the
                // start gear. Both are mandatory: without Request Control the
                // setting commands are refused, and without the gear the trainer
                // keeps whatever it last held.
                self.ble.send_now(Command::Write {
                    uuid: uuids::FTMS_CONTROL_POINT,
                    value: ftms::request_control(),
                });
                if self.send_on_connect {
                    for frame in self.shifter.handshake() {
                        self.ble.send_now(Command::Write {
                            uuid: uuids::VS_WRITE,
                            value: frame,
                        });
                    }
                    out.push(SessionEvent::Note(format!(
                        "virtual shifting: RideOn + gear {}/24",
                        self.shifter.gear()
                    )));
                    // Say how to shift: `B` is the reliable downshift, and a
                    // rider who does not know it will press the left paddle and
                    // conclude the app is broken.
                    out.push(SessionEvent::Note(
                        "shifting: + (right shell) up, B (right shell) down; \
                         the left paddle needs Zwift's daily unlock"
                            .into(),
                    ));
                }
                out.push(SessionEvent::Connected(info));
            }
            Event::Peer {
                id,
                role,
                name,
                battery_percent,
                firmware_revision,
            } => {
                if role == Role::Controller {
                    // Only a *connected* shell counts for the ownership rule:
                    // a puck that was seen but failed to connect must not claim
                    // its direction, or the other shell's relay goes silent.
                    let controller = self
                        .devices
                        .iter()
                        .find(|device| device.id == id)
                        .map(shift_controller)
                        .unwrap_or_else(|| ShiftController {
                            id: id.clone(),
                            label: name.clone(),
                        });
                    self.shifter.add_controller(controller);
                    // A shell that just came back gets its first nudge one
                    // interval from now, and the 30 s greeting rhythm starts over.
                    self.keepalive.rearm(Instant::now());
                }
                let label = format!("{} {name}", role.as_str());
                if !self.peers.contains(&label) {
                    self.peers.push(label);
                }
                out.push(SessionEvent::Peer {
                    role,
                    name,
                    battery: battery_percent,
                    firmware: firmware_revision,
                });
            }
            Event::PeerLost {
                id,
                role,
                name,
                reason,
            } => {
                if role == Role::Controller {
                    // A dead shell must leave the ownership rule, or the other
                    // shell's relay stays silent.
                    self.shifter.peer_lost(&id);
                }
                out.push(SessionEvent::PeerLost { role, name, reason });
            }
            Event::Raw { uuid, value, .. } => {
                if uuid == uuids::FTMS_CONTROL_POINT
                    && let Some(response) = ftms::parse_control_point_response(&value)
                {
                    out.push(SessionEvent::Note(format!(
                        "control point 0x{:02X} → {}",
                        response.request,
                        response.result_name()
                    )));
                    match (response.request, response.succeeded()) {
                        (ftms::OP_REQUEST_CONTROL, true) => {
                            self.ble.send_now(Command::Write {
                                uuid: uuids::FTMS_CONTROL_POINT,
                                value: ftms::start_resume(),
                            });
                        }
                        (ftms::OP_START_RESUME, true) => {
                            self.phase = Phase::Ready;
                        }
                        (_, false) => out.push(SessionEvent::Error(format!(
                            "control point 0x{:02X}: {}",
                            response.request,
                            response.result_name()
                        ))),
                        _ => {}
                    }
                }
            }
            Event::Controller { id, message } => {
                match self.shifter.press(&id, message, std::time::Instant::now()) {
                    Press::Shift(shift) => {
                        self.send_shift(&shift);
                        self.repeats.shifted();
                        out.push(SessionEvent::Shift {
                            gear: shift.gear,
                            harder: shift.direction == "harder",
                            from: shift.label.clone(),
                        });
                    }
                    // A press that shifted nothing is worth a line: a shifter
                    // that swallows a real press in silence is the one fault a
                    // rider cannot tell from a dead battery. One line per
                    // *burst*, though — a press is 5-15 identical frames, and a
                    // page of "press ignored" hides the gear changes it sits
                    // between.
                    Press::Ignored(reason @ Ignored::Repeat) => {
                        if self.repeats.repeated() {
                            out.push(SessionEvent::Note(format!(
                                "{}: press ignored — {}",
                                self.label_of(&id),
                                reason.as_str()
                            )));
                        }
                    }
                    Press::Ignored(_) => {
                        // Every paddle released: a burst that never shifted gets
                        // its number here, where it can still be read as one.
                        if let Some(frames) = self.repeats.released() {
                            out.push(SessionEvent::Note(format!(
                                "{}: {frames} frames of one press did not shift",
                                self.label_of(&id)
                            )));
                        }
                    }
                }
            }
            Event::Bike(data) => {
                self.inputs = Inputs {
                    speed_kmh: data.speed_kmh.unwrap_or(0.0),
                    power_w: data.power_w,
                    cadence_rpm: data.cadence_rpm,
                    heart_rate_bpm: self.last_hr,
                };
                out.push(SessionEvent::Telemetry(self.inputs));
            }
            Event::HeartRate(hr) => {
                if hr.contact == Contact::NotDetected {
                    out.push(SessionEvent::Note(
                        "heart rate: the strap reports no contact".into(),
                    ));
                }
                self.last_hr = Some(hr.bpm);
                self.inputs.heart_rate_bpm = Some(hr.bpm);
            }
            Event::Power(_) => {}
            Event::Note(message) => out.push(SessionEvent::Note(message)),
            Event::Error(message) => out.push(SessionEvent::Error(message)),
            Event::Disconnected { reason, packets } => {
                self.packets = packets;
                self.phase = Phase::Scanning;
                out.push(SessionEvent::Disconnected { reason, packets });
            }
        }
    }

    /// A readable name for a device id — with two Click shells in one session
    /// the shell is what a log line has to say.
    fn label_of(&self, id: &str) -> String {
        crate::ble::device_label(&self.devices, id)
    }

    fn connect_group(&mut self, out: &mut Vec<SessionEvent>) {
        let Some(trainer) = pick_trainer(&self.devices, &self.trainer_match) else {
            out.push(SessionEvent::Error(
                "no trainer found (awake and advertising FTMS?)".into(),
            ));
            return;
        };
        let mut targets = vec![Target::new(trainer.id.clone(), Role::Trainer)];
        out.push(SessionEvent::Note(format!("trainer: {}", trainer.name)));
        if self.connect_hr
            && let Some(strap) = pick_strap(&self.devices, &self.hr_match)
        {
            out.push(SessionEvent::Note(format!("strap: {}", strap.name)));
            targets.push(Target::new(strap.id.clone(), Role::Strap));
        }
        let controllers = pick_shifter(pick_controllers(&self.devices, &trainer.id), self.pucks);
        self.controllers = controllers
            .iter()
            .map(|device| (device.id.clone(), device.zwift_controller()))
            .collect();
        for controller in &controllers {
            out.push(SessionEvent::Note(format!(
                "puck: {} [{}]",
                controller.name,
                controller_label(controller)
            )));
            targets.push(Target::new(controller.id.clone(), Role::Controller));
        }
        if controllers.is_empty() {
            out.push(SessionEvent::Note(
                "no shifter pucks in the scan - tap both Click paddles, then press S to rescan"
                    .into(),
            ));
        }
        self.phase = Phase::Handshaking;
        self.ble.send_now(Command::ConnectGroup { targets });
    }

    fn send_shift(&mut self, shift: &crate::ble::shift::Shift) {
        self.ble.send_now(Command::Write {
            uuid: uuids::VS_WRITE,
            value: shift.frame.clone(),
        });
    }
}

/// How often a connected shell is nudged, and after how many nudges it gets the
/// full greeting again.
///
/// A Zwift Click goes to sleep after about a minute without either (the ESP32
/// reference sends an info request every 5 s and greets every 30 s), and a
/// sleeping shell is a ride without gears.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);
const KEEPALIVE_GREET_TICKS: u64 = 6;

/// The shells' keep-alive clock.
///
/// Separate from the driving loop so the rhythm is testable with synthetic
/// instants: the failure it prevents (a shell that quietly stops answering) is
/// invisible for a minute and then looks like a BLE fault.
#[derive(Debug, Default)]
struct Keepalive {
    /// When the next nudge is due; `None` until a shell is connected.
    next_at: Option<Instant>,
    /// Nudges since the shell connected, counted for the greeting rhythm.
    ticks: u64,
}

impl Keepalive {
    /// A shell connected (or came back): start the clock over.
    fn rearm(&mut self, now: Instant) {
        self.next_at = Some(now + KEEPALIVE_INTERVAL);
        self.ticks = 0;
    }

    /// Is a nudge due, and is it the greeter? `None` while nothing is due.
    fn due(&mut self, now: Instant) -> Option<bool> {
        let next = self.next_at?;
        if now < next {
            return None;
        }
        self.next_at = Some(now + KEEPALIVE_INTERVAL);
        self.ticks += 1;
        Some(self.ticks.is_multiple_of(KEEPALIVE_GREET_TICKS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rhythm the sleeping shell is defended with: a nudge every five
    /// seconds, the greeting frame on every sixth one — and no burst of nudges
    /// when the clock was never started.
    #[test]
    fn the_shells_are_nudged_every_five_seconds_and_greeted_every_thirty() {
        let start = Instant::now();
        let mut keep = Keepalive::default();
        assert_eq!(keep.due(start), None, "nothing before a shell connected");

        keep.rearm(start);
        assert_eq!(keep.due(start), None, "not on the very first frame");
        assert_eq!(
            keep.due(start + Duration::from_secs(4)),
            None,
            "four seconds is not five"
        );
        assert_eq!(keep.due(start + KEEPALIVE_INTERVAL), Some(false));

        let mut greetings = 0;
        for tick in 2..=KEEPALIVE_GREET_TICKS {
            if keep.due(start + KEEPALIVE_INTERVAL * tick as u32) == Some(true) {
                greetings += 1;
            }
        }
        assert_eq!(greetings, 1, "exactly every sixth nudge greets again");

        // A shell that reconnects starts the rhythm over instead of firing the
        // greeting it was already owed.
        let reconnected = start + Duration::from_secs(31);
        keep.rearm(reconnected);
        assert_eq!(keep.due(reconnected), None);
        assert_eq!(keep.due(reconnected + KEEPALIVE_INTERVAL), Some(false));
    }
}
