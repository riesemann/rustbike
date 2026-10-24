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
    /// Rolling resistance and wind coefficient for FTMS opcode 0x11: the baseline from
    /// `[trainer.sim]`, with the crr replaced by the ride's surface
    /// ([`Session::set_sim_crr`]) — the surface is what the rider is on, and it belongs
    /// in the frame the trainer computes its resistance from.
    sim_crr: f64,
    sim_cw: f64,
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
    /// A shell is expected but has not reported in yet.
    shell_missing: bool,
    /// Start-up rescans spent on a shell that was not there yet.
    rescans: u32,
    /// When a scan last started, so the automatic retry waits its turn.
    last_rescan: Option<Instant>,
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
            sim_crr: f64::from(config.trainer.sim.crr) / 10_000.0,
            sim_cw: f64::from(config.trainer.sim.cf_wind) / 100.0,
            last_hr: None,
            inputs: Inputs::default(),
            repeats: RepeatLog::default(),
            controllers: Vec::new(),
            keepalive: Keepalive::default(),
            scan_seconds: scan_seconds.unwrap_or(config.ble.scan_timeout_secs).max(1),
            // A shell is what this session expects from the start; the first
            // `connect_group` confirms or clears it.
            shell_missing: true,
            rescans: 0,
            // The first scan is a scan: the automatic retry has to wait its
            // turn after it, not fire on the very next frame. Without this the
            // retry tore down a connect group that had just been started — the
            // shells were in the scan and connecting, and the session was
            // thrown away before they ever reported in.
            last_rescan: Some(Instant::now()),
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
            value: ftms::set_simulation_parameters(grade_pct, 0.0, self.sim_crr, self.sim_cw),
        });
    }

    /// Set the rolling resistance the 0x11 frame carries, i.e. what surface this ride
    /// is on. Re-sent on the next grade, which arrives within a second of riding.
    pub fn set_sim_crr(&mut self, crr: f64) {
        self.sim_crr = crr.max(0.0);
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
        // Whether a shell is still missing is decided by the next
        // `connect_group`, from what the new scan actually found — an
        // assignment here would only be a guess and used to read backwards
        // (`!controllers.is_empty()`), which kept the retry alive even when a
        // shell had been in the scan all along.
        self.last_rescan = Some(Instant::now());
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
        if let Some(note) = self.rescan_for_a_missing_shell() {
            out.push(note);
        }
        out
    }

    /// Scan again when a shell is expected but has not come in yet.
    ///
    /// The pucks sleep until a paddle is tapped, and their connect state can be
    /// refused for half a minute even when they *are* advertising — so a rider who
    /// waited at the start used to have to notice the hint and press `s` himself.
    /// Before the ride is under way a rescan costs nothing (nothing is pedalled
    /// yet, the trainer reconnects and the checklist is still waiting); while the
    /// rider is turning the pedals it would cost a live session, so it never
    /// happens then — that call belongs to him (`s`).
    fn rescan_for_a_missing_shell(&mut self) -> Option<SessionEvent> {
        if self.phase == Phase::Scanning {
            return None;
        }
        let since_last = self.last_rescan.map(|at| at.elapsed());
        if !should_rescan(
            self.shell_missing,
            self.inputs.speed_kmh > RESCAN_MAX_KMH,
            self.rescans,
            since_last,
        ) {
            return None;
        }
        self.rescans += 1;
        self.rescan();
        Some(SessionEvent::Note(format!(
            "no shifter yet - scanning again ({}/{})",
            self.rescans, RESCAN_ATTEMPTS
        )))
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
                    // The shell is here; no reason to scan for it again.
                    self.shell_missing = false;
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
                            // The slope is only sent from here on (see
                            // `set_grade`), so the log has to say that the
                            // trainer took control — otherwise "the slope never
                            // arrived" has no line to point at.
                            out.push(SessionEvent::Note(
                                "trainer ready - control point accepted, the slope goes out now"
                                    .into(),
                            ));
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
                // An attempt that ended without a shell ever reporting is the
                // case the automatic retry exists for — a Click that was asleep
                // when the scan ran, or a connect BlueZ refused. A session that
                // ends *with* shells on it (the rider stopped, the trainer went
                // away) is not a reason to go looking for one.
                if !self.shifter.has_controllers() {
                    self.shell_missing = true;
                }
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
        // A shell that **is** in the scan is being connected, not missing: the
        // retry is for the shell that never advertised (a Click sleeps until a
        // paddle is tapped), and tearing a running connect group down to look
        // again costs the whole session — a Click connect can easily take half a
        // minute. An attempt that ends *without* a shell reporting re-arms the
        // flag (see the `Disconnected` handler), so the repair is still there.
        self.shell_missing = controllers.is_empty();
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
                "no shifter pucks in the scan - tap a Click paddle (the app scans \
                 again by itself, or press S)"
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

/// How long to wait before scanning again for a shell that has not come in, how
/// many times that is done before the rider has to act, and the speed that counts
/// as "he is pedalling now".
const RESCAN_AFTER: Duration = Duration::from_secs(10);
const RESCAN_ATTEMPTS: u32 = 3;
const RESCAN_MAX_KMH: f64 = 0.5;

/// Should the session scan again for a shifter that is not here yet?
///
/// Never while the rider is turning the pedals: a rescan drops the trainer for a
/// few seconds, which is nothing while the rider waits at the start and
/// unacceptable once he is riding — and that decision belongs to the rider then
/// (`s`). `since_last` is the age of the last scan that was *started*; an
/// unknown age counts as "too soon", because a retry that fires before the scan
/// it is waiting for has finished tears down the connect group that scan just
/// produced.
fn should_rescan(
    shell_missing: bool,
    rider_moving: bool,
    rescans: u32,
    since_last: Option<Duration>,
) -> bool {
    shell_missing
        && !rider_moving
        && rescans < RESCAN_ATTEMPTS
        && since_last.is_some_and(|since| since >= RESCAN_AFTER)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The auto-retry for a missing shell only runs while nobody is pedalling,
    /// and never more than a few times: a rescan drops the trainer, and a live
    /// ride must not be torn down by a well-meant retry.
    #[test]
    fn a_missing_shell_is_scanned_for_again_but_never_while_riding() {
        let waited = Some(RESCAN_AFTER);
        assert!(
            !should_rescan(true, false, 0, None),
            "a retry without a scan age to measure from is not due — the first \
             scan is itself a scan, and tearing down the group it just started \
             is how the ride lost its trainer"
        );
        assert!(
            should_rescan(true, false, 0, waited),
            "the first retry is due once the scan has had its time"
        );
        assert!(should_rescan(true, false, 1, waited));
        assert!(
            !should_rescan(true, true, 1, waited),
            "never while the rider pedals"
        );
        assert!(!should_rescan(false, false, 1, waited), "nothing missing");
        assert!(
            !should_rescan(true, false, RESCAN_ATTEMPTS, waited),
            "the attempts are spent"
        );
        assert!(
            !should_rescan(true, false, 1, Some(RESCAN_AFTER - Duration::from_secs(1))),
            "too soon after the last scan"
        );
    }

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
