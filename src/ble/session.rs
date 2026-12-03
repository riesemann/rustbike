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
    pick_assigned, pick_controllers, pick_role, pick_shifter, pick_strap, pick_trainer,
    shift_controller, uuids, zwift,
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
    /// Which device the rider assigned to which role ([`crate::config::Roles`]), by address.
    ///
    /// An assignment *replaces* the name search for that role — see [`Session::connect_group`].
    roles: crate::config::Roles,
    connect_hr: bool,
    send_on_connect: bool,
    /// Which Click v2 shell(s) to connect.
    pucks: PuckMode,
    phase: Phase,
    /// The grade last sent, so a repeated value is not re-sent.
    last_grade: Option<f64>,
    /// The power last asked the trainer to hold (FTMS `0x05`), so a repeated load is not re-sent either.
    /// `Some` is also what says the trainer is in **ERG mode** — see [`Session::clear_target_power`].
    last_target_w: Option<i16>,
    /// Rolling resistance and wind coefficient for FTMS opcode 0x11: the baseline from
    /// `[trainer.sim]`, with the crr replaced by the ride's surface
    /// ([`Session::set_sim_crr`]) — the surface is what the rider is on, and it belongs
    /// in the frame the trainer computes its resistance from.
    sim_crr: f64,
    sim_cw: f64,
    last_hr: Option<u16>,
    /// Whether the strap has said it has no contact with the skin. Kept so that the line about it is a
    /// **state**, printed when it changes — the strap sends about a packet a second, and one note per packet
    /// is 25 identical lines in 17 s (measured on his own ride's log).
    contact_lost: bool,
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
    /// How many frames of the shifting channel's own streams have arrived. The first few are
    /// logged and the rest are not: they come at 1 Hz and would bury the ride's own lines.
    shift_async: usize,
    /// Until when the shifting channel is logged in full — set on every gear change.
    watch_channel_until: Option<Instant>,
    /// The slope's acknowledgements (FTMS `0x11`), counted rather than printed: they arrive about
    /// once a second and every one used to get a line. See [`SlopeAcks`].
    slope_acks: SlopeAcks,
    /// Whether Click pucks are wanted at all.
    ///
    /// `false` once a handlebar remote is configured ([`crate::input`]): the remote *is* the
    /// shifter then, and hunting for pucks costs the ride its link — every rescan tears the
    /// session down for seconds, and the trainer is re-handshaken afterwards (measured in a ride:
    /// one rescan every 15 s, each followed by another `RideOn + gear`).
    pucks_wanted: bool,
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
            shift_async: 0,
            watch_channel_until: None,
            slope_acks: SlopeAcks::new(),
            pucks_wanted: config.devices.shifter_name.trim().is_empty(),
            devices: Vec::new(),
            trainer_match: config.trainer.name_match.clone(),
            hr_match: config.heartrate.name_match.clone(),
            roles: config.devices.roles.clone(),
            connect_hr: true,
            send_on_connect: config.shifting.send_on_connect,
            pucks: config.shifting.pucks,
            phase: Phase::Scanning,
            last_grade: None,
            last_target_w: None,
            sim_crr: f64::from(config.trainer.sim.crr) / 10_000.0,
            sim_cw: f64::from(config.trainer.sim.cf_wind) / 100.0,
            last_hr: None,
            contact_lost: false,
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

    /// Tell the worker whether a ride is being ridden.
    ///
    /// Silence from the trainer is only a fault while it is: a trainer with nobody on the bike stops
    /// streaming on its own, and a rider standing on the start screen — or still choosing a route — must
    /// not lose the connection for it ([`crate::ble::member_death`]).
    pub fn set_riding(&mut self, riding: bool) {
        self.ble.send_now(Command::Riding(riding));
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

    /// Ask the trainer to hold a power (FTMS `0x05`, ERG mode), if it changed.
    ///
    /// The other way of driving a trainer, and the one an `.erg` workout needs: instead of a slope it is
    /// given a load, and it holds it whatever the rider does with his gears. The requests are deduplicated
    /// here as the grades are — and, like the grade, nothing goes out before the handshake is through.
    ///
    /// Returns whether the trainer was actually told: `false` means nothing was written (no session yet, or
    /// the handshake is not through), and the caller is expected to ask again rather than to drop the load —
    /// a workout that began during the handshake would otherwise never be prescribed at all.
    pub fn set_target_power(&mut self, watts: i16) -> bool {
        if !self.is_ready() {
            return false;
        }
        if self.last_target_w == Some(watts) {
            return false;
        }
        self.last_target_w = Some(watts);
        self.ble.send_now(Command::Write {
            uuid: uuids::FTMS_CONTROL_POINT,
            value: ftms::set_target_power(watts),
        });
        true
    }

    /// Come **out** of ERG mode, if the trainer is in it: put it back on the slope model at 0 %, which is
    /// what every ride that is not prescribing watts expects to find.
    ///
    /// Called when a workout ride ends and the connection is handed back (the start screen keeps it, so the
    /// next route starts on the same link). Without it a trainer left in ERG mode keeps holding the last
    /// load it was asked for — the rider stops pedalling and the resistance he meets on the next ride is the
    /// one the *last* workout ended on. The grade is forgotten at the same time, so the next ride's first
    /// slope is sent even if it happens to be 0 %.
    pub fn clear_target_power(&mut self) {
        if self.last_target_w.take().is_none() || !self.is_ready() {
            return;
        }
        self.last_grade = Some(0.0);
        self.ble.send_now(Command::Write {
            uuid: uuids::FTMS_CONTROL_POINT,
            value: ftms::set_simulation_parameters(0.0, 0.0, self.sim_crr, self.sim_cw),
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
        self.last_target_w = None;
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
        // A remote is doing the shifting, so there is nothing to hunt for: a rescan here would
        // tear the ride's link down every fifteen seconds for a device the rider does not have.
        if !self.pucks_wanted {
            return None;
        }
        let since_last = self.last_rescan.map(|at| at.elapsed());
        if !should_rescan(
            self.pucks_wanted,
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
            Event::ShiftAnswer(answer) => {
                // Every answer gets a line. The gear is never reported back, so this is the only
                // place the trainer says whether it took the change — and a rider reporting
                // "shifting does nothing" needs exactly this to be answerable.
                out.push(SessionEvent::Note(format!(
                    "shifting channel answered: {}",
                    answer.describe()
                )));
            }
            Event::ShiftAsync(raw) => {
                self.shift_async += 1;
                let watching = self
                    .watch_channel_until
                    .is_some_and(|until| std::time::Instant::now() < until);
                if watching {
                    let body = match zwift::async_pairs(&raw) {
                        Some(pairs) => pairs_text(&pairs),
                        None => hex(&raw),
                    };
                    out.push(SessionEvent::Note(format!(
                        "shifting channel after gear {}/24: {body}",
                        self.shifter.gear()
                    )));
                } else if self.shift_async <= ASYNC_LOGGED {
                    out.push(SessionEvent::Note(format!(
                        "shifting channel frame: {} (raw)",
                        hex(&raw)
                    )));
                } else if self.shift_async == ASYNC_LOGGED + 1 {
                    out.push(SessionEvent::Note(
                        "shifting channel: further frames are not logged (1 Hz)".into(),
                    ));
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
                // Is the answer path even subscribed? Without `SYNC_TX` a gear change is a write
                // into silence, and silence is exactly what "the gears count but nothing changes"
                // looks like — so the state of that subscription is said out loud once.
                let answers = info
                    .subscribed
                    .iter()
                    .any(|uuid| *uuid == uuids::VS_INDICATE.to_string());
                out.push(SessionEvent::Note(format!(
                    "shifting channel answers: {}",
                    if answers {
                        "subscribed (the trainer's verdict is logged)"
                    } else {
                        "NOT subscribed - a gear change cannot be confirmed on this link"
                    }
                )));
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
                    // A refused command is never routine: said in full, every time. The
                    // acknowledgements after it are printed again (see `SlopeAcks`), so a link
                    // that recovers is visible rather than swallowed by the quiet before it.
                    if !response.succeeded() {
                        out.push(SessionEvent::Error(format!(
                            "control point 0x{:02X}: {}",
                            response.request,
                            response.result_name()
                        )));
                    }
                    if let Some(note) = self.slope_acks.line(response.request, response.succeeded())
                    {
                        out.push(note);
                    }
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
                if let Some(note) =
                    contact_note(hr.contact == Contact::NotDetected, &mut self.contact_lost)
                {
                    out.push(SessionEvent::Note(note.into()));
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
        // A device the rider *assigned* to a role replaces the name search for it — and it is the only
        // device that may fill that role. Falling back to the name search when the assigned one is not
        // in the scan would connect a *different* trainer (or strap) while the rider believes the app is
        // waiting for his; the log says which device is being waited for instead.
        let assigned = |role: Role| crate::ble::assigned_address(&self.roles, role);
        let trainer = pick_role(&self.devices, &self.roles, Role::Trainer, || {
            pick_trainer(&self.devices, &self.trainer_match)
        });
        let Some(trainer) = trainer else {
            out.push(SessionEvent::Error(match assigned(Role::Trainer) {
                Some(address) => {
                    format!("the trainer assigned in the config ({address}) is not in the scan")
                }
                None => "no trainer found (awake and advertising FTMS?)".to_string(),
            }));
            return;
        };
        let mut targets = vec![Target::new(trainer.id.clone(), Role::Trainer)];
        out.push(SessionEvent::Note(format!("trainer: {}", trainer.name)));
        if self.connect_hr {
            let strap = pick_role(&self.devices, &self.roles, Role::Strap, || {
                pick_strap(&self.devices, &self.hr_match)
            });
            match strap {
                Some(strap) => {
                    out.push(SessionEvent::Note(format!("strap: {}", strap.name)));
                    targets.push(Target::new(strap.id.clone(), Role::Strap));
                }
                None => {
                    if let Some(address) = assigned(Role::Strap) {
                        out.push(SessionEvent::Note(strap_waited_for(
                            &address,
                            &self.devices,
                        )));
                    }
                }
            }
        }
        let controllers = match assigned(Role::Controller) {
            // One shell named by the rider is the whole shifter; [`pick_shifter`] would still apply the
            // `pucks` mode, which is a rule about *which* of a pair to take when nobody said.
            Some(address) => pick_assigned(&self.devices, &address)
                .filter(|device| device.zwift_controller().is_some())
                .into_iter()
                .collect(),
            None => pick_shifter(pick_controllers(&self.devices, &trainer.id), self.pucks),
        };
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
        if controllers.is_empty() && self.pucks_wanted {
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
        // From here the channel is watched for a few seconds: this is the only moment at which its
        // unnamed values can be tied to a gear.
        self.watch_channel_until = Some(std::time::Instant::now() + CHANNEL_WATCH);
        self.ble.send_now(Command::Write {
            uuid: uuids::VS_WRITE,
            value: shift.frame.clone(),
        });
    }
}

/// How many frames of the shifting channel's own streams are logged before it goes quiet.
const ASYNC_LOGGED: usize = 3;

/// How long after a gear change every frame of the shifting channel is printed.
///
/// The gear is never named on any channel, so the only way to find the field that carries it is to
/// watch what moves when it does: for these seconds the channel's own frames are logged with their
/// key/value pairs, and one of those keys changing with the gear is the field nobody has named yet.
const CHANNEL_WATCH: Duration = Duration::from_secs(6);

/// How many of the slope's acknowledgements are printed in full before the log goes quiet, and how
/// often the running count is printed after that.
///
/// The slope is re-sent whenever the road's gradient moves by 0.05 %, so on a rolling route the
/// trainer answers about once a second — 4614 frames over the 1:48 ride that prompted this, which
/// buried the ride's own lines exactly as the shifting channel's 1 Hz frames did ([`ASYNC_LOGGED`]).
/// Reporting every hundredth keeps the number that matters — the trainer *accepted* the slope —
/// readable from a handful of lines.
const SLOPE_ACKS_LOGGED: u64 = 3;
const SLOPE_ACKS_MILESTONE: u64 = 100;

/// The throttle for the slope's acknowledgements (FTMS `0x11`).
///
/// Every other control-point answer — Request Control, Start/Resume, an ERG load — is one-off and is
/// printed as it always was; only the slope's acknowledgement arrives about once a second. The first
/// [`SLOPE_ACKS_LOGGED`] are printed, then the log says once that it is going quiet, and after that
/// only every [`SLOPE_ACKS_MILESTONE`]th is printed as a running count. A **failure** is printed by
/// the caller and, here, opens the window again: the acknowledgements after it are printed in full,
/// so a link that recovers is visible.
#[derive(Debug)]
struct SlopeAcks {
    /// Accepted slope frames so far — the number the milestone lines report.
    accepted: u64,
    /// How many more accepted frames are printed in full before the log goes quiet again.
    loud_left: u64,
    /// Whether the "going quiet" line has been said for this loud stretch.
    quiet_said: bool,
}

impl SlopeAcks {
    fn new() -> Self {
        Self {
            accepted: 0,
            loud_left: SLOPE_ACKS_LOGGED,
            quiet_said: false,
        }
    }

    /// The line an answered control-point request is worth, if any. `None` while the slope's
    /// acknowledgements are being counted down instead of printed.
    fn line(&mut self, request: u8, succeeded: bool) -> Option<SessionEvent> {
        if !succeeded {
            // The caller prints the failure; the acknowledgements after it are news again.
            self.loud_left = SLOPE_ACKS_LOGGED;
            self.quiet_said = false;
            return None;
        }
        let headline = format!("control point 0x{request:02X} → success");
        if request != ftms::OP_SET_SIMULATION_PARAMETERS {
            return Some(SessionEvent::Note(headline));
        }
        self.accepted += 1;
        if self.loud_left > 0 {
            self.loud_left -= 1;
            return Some(SessionEvent::Note(headline));
        }
        if self.accepted.is_multiple_of(SLOPE_ACKS_MILESTONE) {
            return Some(SessionEvent::Note(format!(
                "{headline} ({} accepted)",
                self.accepted
            )));
        }
        if !self.quiet_said {
            self.quiet_said = true;
            return Some(SessionEvent::Note(format!(
                "control point 0x{request:02X}: further acknowledgements are not logged \
                 (about one a second; every {SLOPE_ACKS_MILESTONE}th is)"
            )));
        }
        None
    }
}

/// The key/value pairs of an `ASYNC` frame as one readable line.
/// The line a strap's **contact** is worth: one per change, never one per packet.
///
/// A chest strap repeats "no contact" for as long as it is off the skin, and at a packet a second the log
/// filled with the same sentence (25 lines in 17 s in his own ride). A state that does not change is not
/// news — the same rule the note about a held-back output follows, in the other direction.
fn contact_note(lost: bool, was_lost: &mut bool) -> Option<&'static str> {
    if lost == *was_lost {
        return None;
    }
    *was_lost = lost;
    Some(if lost {
        "heart rate: the strap reports no contact"
    } else {
        "heart rate: the strap reports contact again"
    })
}

/// What to say when the strap the config pins is not in the scan.
///
/// Naming only the address sends the rider looking for a bug: with a *second* strap on his chest the
/// app is not failing to detect it, it is waiting for the one the config names (measured: a Polar H10
/// went unfound while `[devices.roles] strap` still held the older H6M's address). So the line says
/// both — which address it waits for, and which strap *is* advertising.
fn strap_waited_for(address: &str, devices: &[crate::ble::DeviceInfo]) -> String {
    let others: Vec<String> = devices
        .iter()
        .filter(|device| device.advertises_hrs && !device.address.eq_ignore_ascii_case(address))
        .map(|device| format!("{} ({})", device.name, device.address))
        .collect();
    if others.is_empty() {
        return format!(
            "the strap assigned in the config ({address}) is not in the scan - riding without one"
        );
    }
    format!(
        "the strap assigned in the config ({address}) is not in the scan - riding without one. \
         Advertising a strap: {} - clear `[devices.roles] strap` in the config to let the app \
         take whichever strap is there",
        others.join(", ")
    )
}

fn pairs_text(pairs: &[(u8, u64)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{key:02X}={value}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A byte frame the way the log wants it: hex, two digits each, space separated.
fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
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
    pucks_wanted: bool,
    shell_missing: bool,
    rider_moving: bool,
    rescans: u32,
    since_last: Option<Duration>,
) -> bool {
    pucks_wanted
        && shell_missing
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
            !should_rescan(true, true, false, 0, None),
            "a retry without a scan age to measure from is not due — the first \
             scan is itself a scan, and tearing down the group it just started \
             is how the ride lost its trainer"
        );
        assert!(
            should_rescan(true, true, false, 0, waited),
            "the first retry is due once the scan has had its time"
        );
        assert!(should_rescan(true, true, false, 1, waited));
        assert!(
            !should_rescan(true, true, true, 1, waited),
            "never while the rider pedals"
        );
        assert!(
            !should_rescan(true, false, false, 1, waited),
            "nothing missing"
        );
        assert!(
            !should_rescan(false, true, false, 0, waited),
            "a remote is doing the shifting: there is no puck to hunt for, and a rescan \
             would tear the ride's link down for nothing"
        );
        assert!(
            !should_rescan(true, true, false, RESCAN_ATTEMPTS, waited),
            "the attempts are spent"
        );
        assert!(
            !should_rescan(
                true,
                true,
                false,
                1,
                Some(RESCAN_AFTER - Duration::from_secs(1))
            ),
            "too soon after the last scan"
        );
    }

    /// The channel's unnamed values are printed as `key=value`, because that is the form in which
    /// a field nobody has named can be spotted changing when the gear changes.
    /// A wait that names only the address is read as a bug. With a second strap on the chest the app
    /// is not failing to *detect* it — it is waiting for the one the config pins — so the line names
    /// the strap that is advertising and what to clear.
    #[test]
    fn a_pinned_strap_that_is_absent_names_the_one_that_is_there() {
        let strap = |name: &str, address: &str| crate::ble::DeviceInfo {
            id: format!("hci0/dev_{}", address.replace(':', "_")),
            name: name.to_string(),
            address: address.to_string(),
            advertises_hrs: true,
            ..Default::default()
        };
        let kickr = crate::ble::DeviceInfo {
            id: "hci0/dev_C8_47_8C_12_34_56".into(),
            name: "KICKR CORE 4711".into(),
            address: "C8:47:8C:12:34:56".into(),
            advertises_ftms: true,
            ..Default::default()
        };

        // Nobody else advertising a strap: the plain line.
        let alone = strap_waited_for("E4:5F:01:AA:BB:CC", std::slice::from_ref(&kickr));
        assert!(
            alone.ends_with("is not in the scan - riding without one"),
            "{alone}"
        );

        // A second strap in the scan: it is named, with its address, and the fix is in the line.
        let both = strap_waited_for(
            "E4:5F:01:AA:BB:CC",
            &[kickr, strap("Polar H10 8B2C1D4E", "E4:5F:01:11:22:33")],
        );
        assert!(
            both.contains("Polar H10 8B2C1D4E (E4:5F:01:11:22:33)"),
            "the strap that is there has to be named: {both}"
        );
        assert!(
            both.contains("[devices.roles] strap"),
            "and where the change goes: {both}"
        );
        assert!(!both.contains("KICKR"), "a trainer is not a strap: {both}");

        // The pinned strap itself is not offered back as the alternative.
        let pinned = strap_waited_for(
            "E4:5F:01:AA:BB:CC",
            &[strap("H6M 12345", "E4:5F:01:AA:BB:CC")],
        );
        assert!(
            pinned.ends_with("is not in the scan - riding without one"),
            "the strap the config waits for is not the one to offer: {pinned}"
        );
    }

    /// The contact line is a **state**: it appears when the strap loses the skin and when it finds it again,
    /// and never twice for the same state — however many packets arrive in between.
    #[test]
    fn the_strap_s_contact_is_reported_once_per_change() {
        let mut was_lost = false;
        assert_eq!(
            contact_note(false, &mut was_lost),
            None,
            "contact was there"
        );
        assert_eq!(
            contact_note(true, &mut was_lost),
            Some("heart rate: the strap reports no contact")
        );
        for _ in 0..25 {
            assert_eq!(
                contact_note(true, &mut was_lost),
                None,
                "the same state is not news"
            );
        }
        assert_eq!(
            contact_note(false, &mut was_lost),
            Some("heart rate: the strap reports contact again")
        );
        assert_eq!(contact_note(false, &mut was_lost), None);
    }

    #[test]
    fn the_channels_pairs_are_printed_for_the_log() {
        assert_eq!(
            pairs_text(&[(0x08, 210), (0x10, 88), (0x30, 34709)]),
            "08=210 10=88 30=34709"
        );
        assert_eq!(pairs_text(&[]), "");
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

    /// The slope is answered about once a second, and every frame used to get a line — some 6500 of
    /// them over one ride, which buried everything else. The first few are still printed (the
    /// handshake's shape is read from them), the count keeps reporting every hundredth, and a
    /// failure — the one thing a rider is looking for — is never swallowed.
    #[test]
    fn the_slopes_acknowledgements_are_counted_instead_of_printed() {
        let sim = ftms::OP_SET_SIMULATION_PARAMETERS;
        let note = |event: Option<SessionEvent>| match event {
            Some(SessionEvent::Note(text)) => Some(text),
            _ => None,
        };

        let mut acks = SlopeAcks::new();
        let mut lines = Vec::new();
        for _ in 0..SLOPE_ACKS_MILESTONE {
            if let Some(text) = note(acks.line(sim, true)) {
                lines.push(text);
            }
        }
        // The first few in full, one line saying it goes quiet, and the 100th as a count.
        assert_eq!(lines.len(), SLOPE_ACKS_LOGGED as usize + 2, "{lines:?}");
        assert_eq!(lines[0], "control point 0x11 → success");
        assert!(
            lines[SLOPE_ACKS_LOGGED as usize].contains("further acknowledgements are not logged"),
            "the log says once that it is going quiet: {}",
            lines[SLOPE_ACKS_LOGGED as usize]
        );
        assert!(
            lines.last().unwrap().contains("100 accepted"),
            "the milestone carries the running count: {:?}",
            lines.last()
        );

        // A failure is the caller's line; it re-opens the loud window so a recovery is visible.
        assert!(
            acks.line(sim, false).is_none(),
            "the refusal is printed as an error by the caller, not as a note here"
        );
        for _ in 0..SLOPE_ACKS_LOGGED {
            assert!(
                matches!(acks.line(sim, true), Some(SessionEvent::Note(_))),
                "the acknowledgements after a failure are printed again"
            );
        }

        // Every other control-point answer is one-off and keeps its line.
        assert!(
            matches!(
                acks.line(ftms::OP_REQUEST_CONTROL, true),
                Some(SessionEvent::Note(text)) if text == "control point 0x00 → success"
            ),
            "Request Control is not throttled"
        );
    }
}
