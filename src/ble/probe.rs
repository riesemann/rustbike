//! Headless BLE probe — the M0 merge, verifiable without a window.
//!
//! Scans, connects the trainer (plus a heart-rate strap and the Zwift shifting
//! pucks when they are awake), runs the FTMS Control Point handshake, opens the
//! virtual-shifting channel, sends a slope with `Set Indoor Bike Simulation
//! Parameters` (`0x11`) and then stays ridable: the pucks on the handlebar shift
//! gears live. This is how the trainer path is checked on the real device before
//! the GUI exists.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant as StdInstant};

use anyhow::{Context, Result, bail};
use tokio::time::Instant;

use crate::ble::ftms::{self, ControlPointResponse, StopAction};
use crate::ble::hrs;
use crate::ble::shift::{Ignored, MAX_GEAR, Press, Shifter};
use crate::ble::{
    Ble, Command, DeviceInfo, Event, Role, Target, ble_config, controller_label, device_label,
    pick_controllers, pick_shifter, pick_strap, pick_trainer, shift_controller, uuids, zwift,
};
use crate::config::{Config, PuckMode};
use crate::ride::{InputFrame, Inputs};

/// What the probe should do.
#[derive(Debug, Clone)]
pub struct ProbeOptions {
    /// Slope to send, in percent (negative = downhill), before difficulty.
    pub grade_pct: f64,
    /// Override the difficulty scale (config default otherwise).
    pub difficulty: Option<f64>,
    /// Start gear (1..=24; the config default otherwise).
    pub gear: Option<usize>,
    /// How long to stream after the slope was accepted.
    pub seconds: u64,
    /// How long to scan for devices, in seconds — the config default otherwise.
    /// The Click pucks only advertise once tapped, and a 4 s window is not
    /// enough to wake two sleeping shells; headless there is no rescan key.
    pub scan_seconds: Option<u64>,
    /// Which Click v2 shell to connect; the config's choice otherwise.
    pub pucks: Option<PuckMode>,
    /// Also connect a heart-rate strap.
    pub connect_hr: bool,
    /// Override the trainer name match (config default otherwise).
    pub trainer_match: Option<String>,
    /// Override the heart-rate name match.
    pub hr_match: Option<String>,
    /// Print every raw notification as hex.
    pub raw: bool,
    /// Write the trainer's frames as JSONL, for an offline replay later.
    pub record: Option<PathBuf>,
}

impl Default for ProbeOptions {
    fn default() -> Self {
        Self {
            grade_pct: 0.0,
            difficulty: None,
            gear: None,
            seconds: 20,
            scan_seconds: None,
            pucks: None,
            connect_hr: true,
            trainer_match: None,
            hr_match: None,
            raw: false,
            record: None,
        }
    }
}

/// Where the handshake currently is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Scanning,
    Handshaking,
}

pub async fn run(config: &Config, opts: ProbeOptions) -> Result<()> {
    let trainer_match = opts
        .trainer_match
        .clone()
        .unwrap_or_else(|| config.trainer.name_match.clone());
    let hr_match = opts
        .hr_match
        .clone()
        .unwrap_or_else(|| config.heartrate.name_match.clone());
    let difficulty = opts.difficulty.unwrap_or(config.difficulty.scale);
    let grade = opts.grade_pct * difficulty;

    let mut ble_config = ble_config(config);
    if let Some(seconds) = opts.scan_seconds {
        ble_config.scan_timeout = Duration::from_secs(seconds);
    }

    println!(
        "scanning for \"{}\" ({} s) …",
        if trainer_match.is_empty() {
            "any FTMS trainer"
        } else {
            &trainer_match
        },
        ble_config.scan_timeout.as_secs()
    );

    let mut ble = Ble::spawn(ble_config);
    let mut devices: Vec<DeviceInfo> = Vec::new();
    let mut phase = Phase::Scanning;
    let mut ride_deadline: Option<Instant> = None;
    let mut sent_grade = false;
    let mut last_bike: Option<ftms::IndoorBikeData> = None;
    let mut last_hr: Option<u16> = None;
    let mut shifter = Shifter::new(opts.gear.unwrap_or(config.shifting.default_gear));
    // Controllers whose frames have already been announced.
    let mut heard: std::collections::HashSet<String> = std::collections::HashSet::new();
    // The controllers that actually connected, and how many the scan offered —
    // "both shells are in" is the one thing the rider has to know before
    // clicking at the handlebar.
    let mut connected: Vec<String> = Vec::new();
    let mut expected_pucks = 0usize;
    // One per tick second, for the 5 s / 30 s keep-alive rhythm.
    let mut tick_count = 0u64;
    // Frames of the shifting channel's own stream: the first few are printed, the rest are not.
    let mut self_shift_async = 0usize;

    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The clock every controller line is stamped with.
    let start = Instant::now();

    let mut journal: Option<BufWriter<File>> = match &opts.record {
        Some(path) => {
            println!("recording input frames to {}", path.display());
            Some(BufWriter::new(File::create(path).with_context(|| {
                format!("cannot create {}", path.display())
            })?))
        }
        None => None,
    };
    // The recording starts when the grade is accepted, so `t` is the ride time.
    let mut record_start: Option<Instant> = None;
    // Set once the stop is requested: the session takes a moment to end, and the
    // tick must not keep printing the last telemetry line into that window.
    let mut stopping = false;

    loop {
        tokio::select! {
            event = ble.events.recv() => {
                let Some(event) = event else { break };
                match event {
                    Event::Adapter { name, state } => println!("adapter: {name} ({state})"),
                    Event::Device(info) => {
                        if !devices.iter().any(|d| d.id == info.id) {
                            print_device(&info);
                            devices.push(info);
                        }
                    }
                    Event::ScanFinished { count } => {
                        println!("scan finished: {count} device(s)");
                        if phase == Phase::Scanning {
                            let Some(trainer) = pick_trainer(&devices, &trainer_match) else {
                                bail!("no trainer found (is it awake and advertising FTMS?)");
                            };
                            let mut targets = vec![Target::new(trainer.id.clone(), Role::Trainer)];
                            println!("trainer: {} ({})", trainer.name, trainer.id);
                            if opts.connect_hr
                                && let Some(strap) = pick_strap(&devices, &hr_match)
                            {
                                println!("strap:   {} ({})", strap.name, strap.id);
                                targets.push(Target::new(strap.id.clone(), Role::Strap));
                            }
                            // The pucks report over one BLE link, so which shells
                            // to take is `pick_shifter`'s decision.
                            let controllers = pick_shifter(
                                pick_controllers(&devices, &trainer.id),
                                opts.pucks.unwrap_or(config.shifting.pucks),
                            );
                            expected_pucks = controllers.len();
                            for controller in &controllers {
                                let label = controller_label(controller);
                                println!("puck:    {} [{}] ({})", controller.name, label, controller.id);
                                targets.push(Target::new(controller.id.clone(), Role::Controller));
                            }
                            if controllers.is_empty() {
                                // Say it the way it matters: the ride will run,
                                // but the handlebar is dead — clicking now would
                                // be pressing into nothing.
                                println!(
                                    "{}",
                                    red(
                                        "NO PUCKS in the scan — tap both paddles and start again; \
                                         clicking now would do nothing."
                                    )
                                );
                            }
                            phase = Phase::Handshaking;
                            ble.send(Command::ConnectGroup { targets }).await;
                        }
                    }
                    Event::Connecting(id) => println!("connecting to {id} …"),
                    Event::ShiftAnswer(answer) => {
                        println!("shifting channel answered: {}", answer.describe())
                    }
                    Event::ShiftAsync(raw) => {
                        if self_shift_async < 3 {
                            self_shift_async += 1;
                            println!("shifting channel frame: {} (raw)", hex(&raw));
                        }
                    }
                    Event::Connected(info) => {
                        print_session(info.as_ref());
                        println!("→ Request Control");
                        ble.send(Command::Write {
                            uuid: uuids::FTMS_CONTROL_POINT,
                            value: ftms::request_control(),
                        })
                        .await;
                        if config.shifting.send_on_connect {
                            // The trainer ignores the shifting channel until the
                            // bare "RideOn" has been written; without this there is
                            // no gear at all and every slope is ridden in whatever
                            // gear the trainer last held.
                            for frame in shifter.handshake() {
                                ble.send(Command::Write {
                                    uuid: uuids::VS_WRITE,
                                    value: frame,
                                })
                                .await;
                            }
                            println!(
                                "→ virtual shifting: RideOn handshake + gear {}/{} (ratio {:.2})",
                                shifter.gear(),
                                MAX_GEAR,
                                shifter.ratio()
                            );
                        }
                    }
                    Event::Peer { id, name, role, battery_percent, firmware_revision } => {
                        println!(
                            "peer: {} {name}{}{}",
                            role.as_str(),
                            battery_percent.map(|b| format!(" ({b}% battery)")).unwrap_or_default(),
                            firmware_revision
                                .map(|fw| format!(" fw {fw}"))
                                .unwrap_or_default()
                        );
                        if role == Role::Controller {
                            // Only a *connected* shell counts for the ownership
                            // rule — one that failed to connect must not claim
                            // its direction.
                            let controller = devices
                                .iter()
                                .find(|device| device.id == id)
                                .map(shift_controller)
                                .unwrap_or_else(|| crate::ble::shift::Controller {
                                    id: id.clone(),
                                    label: name.clone(),
                                });
                            shifter.add_controller(controller);
                            if !connected.contains(&id) {
                                connected.push(id.clone());
                            }
                            let labels: Vec<String> = connected
                                .iter()
                                .map(|id| device_label(&devices, id))
                                .collect();
                            let line = format!("pucks ready: {}", labels.join(", "));
                            if connected.len() >= expected_pucks {
                                println!("{GREEN}{line}{RESET}");
                            } else {
                                println!("{line}");
                            }
                        }
                    }
                    Event::Raw { id, uuid, value } => {
                        if opts.raw {
                            // Attributed: with two pucks in one session an
                            // unattributed hex line cannot be read.
                            println!(
                                "{}raw {} {uuid}: {}",
                                stamp(start),
                                device_label(&devices, &id),
                                hex(&value)
                            );
                        }
                        if uuid == uuids::FTMS_CONTROL_POINT
                            && let Some(response) = ftms::parse_control_point_response(&value)
                        {
                            on_control_point(&ble, response, grade, difficulty, &mut sent_grade, &mut ride_deadline, opts.seconds).await;
                        }
                    }
                    Event::Controller { id, message } => {
                        let label = device_label(&devices, &id);
                        // Once per controller: a shell whose frames are all
                        // dropped and a shell that never speaks look identical
                        // in a log that only prints shifts.
                        if heard.insert(id.clone()) {
                            println!(
                                "{}keypad: {label} is sending frames ({id})",
                                stamp(start)
                            );
                        }
                        match shifter.press(&id, message, StdInstant::now()) {
                            Press::Shift(shift) => {
                                let from = shift
                                    .label
                                    .as_deref()
                                    .map(|label| format!("  ← {label}"))
                                    .unwrap_or_default();
                                println!(
                                    "{}gear {}/{} ({}, ratio {:.2}){from}",
                                    stamp(start),
                                    shift.gear,
                                    MAX_GEAR,
                                    shift.direction,
                                    shifter.ratio(),
                                );
                                ble.send(Command::Write {
                                    uuid: uuids::VS_WRITE,
                                    value: shift.frame,
                                })
                                .await;
                            }
                            // A press that shifted nothing has to say so — the
                            // silent case is the bug this log exists for.
                            Press::Ignored(reason) => {
                                if reason != Ignored::NotAButton {
                                    println!(
                                        "{}puck {label}: {} {message:?}",
                                        stamp(start),
                                        reason.as_str()
                                    );
                                }
                            }
                        }
                    }
                    Event::Bike(data) => {
                        last_bike = Some(*data);
                        if let (Some(writer), Some(start)) = (journal.as_mut(), record_start) {
                            let frame = InputFrame {
                                t: start.elapsed().as_secs_f64(),
                                inputs: Inputs {
                                    speed_kmh: data.speed_kmh.unwrap_or(0.0),
                                    power_w: data.power_w,
                                    cadence_rpm: data.cadence_rpm,
                                    heart_rate_bpm: last_hr,
                                },
                            };
                            serde_json::to_writer(&mut *writer, &frame)
                                .context("serialising an input frame")?;
                            writer.write_all(b"\n")?;
                            writer.flush()?;
                        }
                    }
                    Event::HeartRate(hr) => {
                        if hr.contact == hrs::Contact::NotDetected {
                            println!("heart rate {} bpm — the strap reports no contact", hr.bpm);
                        }
                        last_hr = Some(hr.bpm);
                    }
                    Event::Power(_) | Event::Note(_) => {}
                    Event::PeerLost { id, role, name, reason } => {
                        println!("peer lost: {} {name}: {reason}", role.as_str());
                        if role == Role::Controller {
                            // A dead shell must leave the ownership rule, or the
                            // other shell's relay stays silent.
                            shifter.peer_lost(&id);
                        }
                    }
                    Event::Error(err) => println!("error: {err}"),
                    Event::Disconnected { reason, packets } => {
                        println!("disconnected: {reason} ({packets} packets)");
                        break;
                    }
                }
            }
            _ = tick.tick() => {
                // The keep-alive the reference implementation uses: a Click goes
                // to sleep after about a minute without one, and the same note
                // says the info request may be what pairs the second shell.
                if !connected.is_empty() {
                    tick_count += 1;
                    let info = tick_count.is_multiple_of(5);
                    let ride_on = tick_count.is_multiple_of(30);
                    if info || ride_on {
                        for id in &connected {
                            // The greeting has to carry this kind's own trailer,
                            // or the shell answers with silence.
                            let kind = devices
                                .iter()
                                .find(|device| &device.id == id)
                                .and_then(|device| device.zwift_controller());
                            let (uuid, value) = if ride_on {
                                (uuids::VS_WRITE, zwift::start_command(kind))
                            } else {
                                (uuids::VS_WRITE, zwift::INFO_REQUEST.to_vec())
                            };
                            ble.send(Command::WritePeer {
                                id: id.clone(),
                                uuid,
                                value,
                            })
                            .await;
                        }
                    }
                }
                if sent_grade && !stopping {
                    if record_start.is_none() {
                        record_start = Some(Instant::now());
                        // The one line the rider needs before touching the
                        // handlebar: the ride is live and the pucks are in.
                        println!(
                            "{}",
                            green(&go_line(&connected, &devices, opts.seconds))
                        );
                    }
                    if let Some(data) = last_bike {
                        print_telemetry(&data, last_hr, &shifter);
                    }
                    if let Some(deadline) = ride_deadline
                        && Instant::now() >= deadline
                    {
                        // Clear it first: the session ends a tick later, and the
                        // stop must not be sent (or logged) three times.
                        ride_deadline = None;
                        stopping = true;
                        println!("→ Stop/Pause + disconnect");
                        ble.send(Command::Write {
                            uuid: uuids::FTMS_CONTROL_POINT,
                            value: ftms::stop_pause(StopAction::Stop),
                        })
                        .await;
                        ble.send(Command::Disconnect).await;
                    }
                }
            }
        }
    }

    if !sent_grade {
        println!("note: the grade was never sent — the handshake did not complete");
    }
    Ok(())
}

/// React to a Control Point response: advance the handshake, then send the slope.
#[allow(clippy::too_many_arguments)]
async fn on_control_point(
    ble: &Ble,
    response: ControlPointResponse,
    grade_pct: f64,
    difficulty: f64,
    sent_grade: &mut bool,
    ride_deadline: &mut Option<Instant>,
    seconds: u64,
) {
    println!(
        "control point: request 0x{:02X} → {}",
        response.request,
        response.result_name()
    );
    if !response.succeeded() {
        return;
    }
    match response.request {
        ftms::OP_REQUEST_CONTROL => {
            println!("→ Start/Resume");
            ble.send(Command::Write {
                uuid: uuids::FTMS_CONTROL_POINT,
                value: ftms::start_resume(),
            })
            .await;
        }
        ftms::OP_START_RESUME => {
            if difficulty != 1.0 {
                println!(
                    "→ Set Indoor Bike Simulation Parameters: grade {grade_pct:+.2} % (difficulty {difficulty:.2})"
                );
            } else {
                println!("→ Set Indoor Bike Simulation Parameters: grade {grade_pct:+.2} %");
            }
            ble.send(Command::Write {
                uuid: uuids::FTMS_CONTROL_POINT,
                value: ftms::set_simulation_parameters(grade_pct, 0.0, 0.004, 0.51),
            })
            .await;
        }
        ftms::OP_SET_SIMULATION_PARAMETERS => {
            *sent_grade = true;
            *ride_deadline = Some(Instant::now() + Duration::from_secs(seconds));
            println!("grade accepted — ridable for {seconds} s (shift with the pucks)");
        }
        _ => {}
    }
}

fn print_device(info: &DeviceInfo) {
    let mut marks = Vec::new();
    if info.advertises_ftms {
        marks.push("ftms");
    }
    if info.advertises_hrs {
        marks.push("hrs");
    }
    if info.advertises_wahoo {
        marks.push("wahoo");
    }
    if info.zwift_controller().is_some() {
        marks.push("zwift-shifter");
    }
    println!(
        "  {:28} {:>6} {}",
        info.name,
        info.rssi.map(|r| format!("{r} dBm")).unwrap_or_default(),
        marks.join(",")
    );
}

fn print_session(info: &crate::ble::SessionInfo) {
    println!(
        "connected: {} [{}] fw {}",
        info.name,
        info.serial.as_deref().unwrap_or("?"),
        info.firmware_revision.as_deref().unwrap_or("?")
    );
    if let Some(feature) = info.feature {
        println!(
            "  target-setting: {}",
            feature.target_setting_features().join(", ")
        );
    }
    // The trainer scales the simulated resistance with the rider weight it was
    // told by the Wahoo app — a stale or high value makes every slope harder.
    if let Some(weight) = info.weight_kg {
        println!(
            "  stored rider weight: {weight:.1} kg (set in the Wahoo app; it scales the resistance)"
        );
    }
    if let Some(mtu) = info.mtu {
        println!("  mtu {mtu}");
    }
}

fn print_telemetry(data: &ftms::IndoorBikeData, hr: Option<u16>, shifter: &Shifter) {
    println!(
        "  speed {:>5} km/h · cadence {:>4} rpm · power {:>4} W · hr {:>3} · gear {}/{}",
        opt(data.speed_kmh, |v| format!("{v:.1}")),
        opt(data.cadence_rpm, |v| format!("{v:.0}")),
        opt(data.power_w, |v| v.to_string()),
        hr.map(|b| b.to_string()).unwrap_or_else(|| "-".into()),
        shifter.gear(),
        MAX_GEAR,
    );
}

fn opt<T: Copy>(value: Option<T>, f: impl Fn(T) -> String) -> String {
    value.map(f).unwrap_or_else(|| "-".into())
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Elapsed seconds as a log prefix: a burst of keypad frames cannot be read
/// without a clock, and the 1 Hz telemetry line is far too coarse for a press.
fn stamp(start: Instant) -> String {
    format!("[t+{:05.2}] ", start.elapsed().as_secs_f64())
}

/// ANSI colours for the two lines a rider has to see at a glance: whether the
/// pucks are in (green = click now) and whether clicking is pointless (red).
/// Not gated on a terminal: the probe is usually piped into `tee`, and a colour
/// that disappears in the log is exactly the colour that was needed.
const GREEN: &str = "\u{1b}[1;32m";
const RED: &str = "\u{1b}[1;31m";
const RESET: &str = "\u{1b}[0m";

fn green(text: &str) -> String {
    format!("{GREEN}{text}{RESET}")
}

fn red(text: &str) -> String {
    format!("{RED}{text}{RESET}")
}

/// The green line for the moment the ride goes live — pure, so what the rider
/// reads there is testable without hardware. It has to be honest about a
/// missing puck: without one the ride still runs and the handlebar does
/// nothing, which is exactly the state that wasted a measurement run.
fn go_line(connected: &[String], devices: &[DeviceInfo], seconds: u64) -> String {
    let labels: Vec<String> = connected
        .iter()
        .map(|id| device_label(devices, id))
        .collect();
    match labels.len() {
        0 => format!(
            "GO! ridable for {seconds} s — but NO shifter puck is connected: \
             clicking the paddles would do nothing"
        ),
        1 => format!("GO! ridable for {seconds} s — one puck: {}", labels[0]),
        _ => format!(
            "GO! ridable for {seconds} s — pucks: {}",
            labels.join(" + ")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Zwift Click shell with the manufacturer byte that names its kind.
    fn puck(id: &str, kind: u8) -> DeviceInfo {
        DeviceInfo {
            id: id.to_string(),
            address: format!("0A:0B:0C:0D:0E:{}", id.len()),
            name: "Zwift Click".into(),
            rssi: None,
            services: Vec::new(),
            advertises_ftms: false,
            advertises_wahoo: false,
            advertises_hrs: false,
            manufacturer_data: vec![(crate::ble::zwift::ZWIFT_COMPANY_ID, vec![kind])],
            service_data: Vec::new(),
        }
    }

    #[test]
    fn the_go_line_names_the_pucks_or_says_there_are_none() {
        let shells = vec![puck("right", 0x0A), puck("left", 0x0B)];
        let both = vec!["right".to_string(), "left".to_string()];
        let line = go_line(&both, &shells, 90);
        assert!(line.starts_with("GO!"), "{line}");
        assert!(line.contains("90 s"), "{line}");
        assert!(line.contains("Zwift Click v2 (right shell)"), "{line}");
        assert!(line.contains("Zwift Click v2 (left shell)"), "{line}");

        // The state that wasted a run: the ride is live and no puck is there.
        let none = go_line(&[], &shells, 90);
        assert!(none.contains("NO shifter puck"), "{none}");

        // One shell still shifts; the line names it and not the absent one.
        let one = go_line(&["left".to_string()], &shells, 90);
        assert!(one.contains("left shell"), "{one}");
        assert!(!one.contains("right shell"), "{one}");
    }
}
