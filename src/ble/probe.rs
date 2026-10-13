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
use crate::ble::shift::{Controller as ShiftController, MAX_GEAR, Shifter};
use crate::ble::{Ble, BleConfig, Command, DeviceInfo, Event, Role, Target, uuids};
use crate::config::Config;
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

    let ble_config = ble_config(config);

    println!(
        "scanning for \"{}\" ({} s) …",
        if trainer_match.is_empty() {
            "any FTMS trainer"
        } else {
            &trainer_match
        },
        config.ble.scan_timeout_secs
    );

    let mut ble = Ble::spawn(ble_config);
    let mut devices: Vec<DeviceInfo> = Vec::new();
    let mut phase = Phase::Scanning;
    let mut ride_deadline: Option<Instant> = None;
    let mut sent_grade = false;
    let mut last_bike: Option<ftms::IndoorBikeData> = None;
    let mut last_hr: Option<u16> = None;
    let mut shifter = Shifter::new(opts.gear.unwrap_or(config.shifting.default_gear));

    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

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
                            // The Click pucks: both shells report both paddles, so
                            // *both* have to be in the session for the ownership
                            // rule to sort out the duplicate presses.
                            let controllers = pick_controllers(&devices, &trainer.id);
                            for controller in &controllers {
                                let label = controller_label(controller);
                                println!("puck:    {} [{}] ({})", controller.name, label, controller.id);
                                targets.push(Target::new(controller.id.clone(), Role::Controller));
                            }
                            shifter.set_controllers(
                                controllers.iter().map(shift_controller).collect(),
                            );
                            if controllers.is_empty() {
                                println!(
                                    "note: no Zwift Click pucks found — waking them needs a tap, then a rescan"
                                );
                            }
                            phase = Phase::Handshaking;
                            ble.send(Command::ConnectGroup { targets }).await;
                        }
                    }
                    Event::Connecting(id) => println!("connecting to {id} …"),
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
                    Event::Peer { name, role, battery_percent, .. } => {
                        println!(
                            "peer: {} {name}{}",
                            role.as_str(),
                            battery_percent.map(|b| format!(" ({b}% battery)")).unwrap_or_default()
                        );
                    }
                    Event::Raw { uuid, value } => {
                        if opts.raw {
                            println!("raw {uuid}: {}", hex(&value));
                        }
                        if uuid == uuids::FTMS_CONTROL_POINT
                            && let Some(response) = ftms::parse_control_point_response(&value)
                        {
                            on_control_point(&ble, response, grade, difficulty, &mut sent_grade, &mut ride_deadline, opts.seconds).await;
                        }
                    }
                    Event::Controller { id, message } => {
                        if let Some(shift) = shifter.on_controller(&id, message, StdInstant::now()) {
                            let from = shift
                                .label
                                .as_deref()
                                .map(|label| format!("  ← {label}"))
                                .unwrap_or_default();
                            println!(
                                "gear {}/{} ({}, ratio {:.2}){from}",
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
                if sent_grade && !stopping {
                    if record_start.is_none() {
                        record_start = Some(Instant::now());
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

/// The first device whose name contains `name_match` (case-insensitive), else
/// the first that advertises FTMS when no match is configured.
fn pick_trainer(devices: &[DeviceInfo], name_match: &str) -> Option<DeviceInfo> {
    let needle = name_match.trim().to_lowercase();
    if !needle.is_empty()
        && let Some(found) = devices
            .iter()
            .find(|d| d.name.to_lowercase().contains(&needle))
    {
        return Some(found.clone());
    }
    devices.iter().find(|d| d.advertises_ftms).cloned()
}

/// The first device that advertises the Heart Rate service, honouring an
/// optional name match.
fn pick_strap(devices: &[DeviceInfo], name_match: &str) -> Option<DeviceInfo> {
    let needle = name_match.trim().to_lowercase();
    devices
        .iter()
        .find(|d| {
            d.advertises_hrs && (needle.is_empty() || d.name.to_lowercase().contains(&needle))
        })
        .cloned()
}

/// Every Zwift controller in the scan (each Click shell is its own device).
fn pick_controllers(devices: &[DeviceInfo], trainer_id: &str) -> Vec<DeviceInfo> {
    devices
        .iter()
        .filter(|d| d.id != trainer_id && d.zwift_controller().is_some())
        .cloned()
        .collect()
}

fn controller_label(device: &DeviceInfo) -> String {
    device
        .zwift_controller()
        .map(|kind| kind.label().to_string())
        .unwrap_or_else(|| device.name.clone())
}

fn shift_controller(device: &DeviceInfo) -> ShiftController {
    let kind = device.zwift_controller();
    ShiftController {
        id: device.id.clone(),
        label: kind
            .map(|kind| kind.label().to_string())
            .unwrap_or_else(|| device.name.clone()),
        side: kind.and_then(|kind| kind.shell_side()),
    }
}

/// Turn the config's `[ble]` section into a worker config (also used by the app).
pub fn ble_config(config: &Config) -> BleConfig {
    BleConfig {
        name_match: config.trainer.name_match.clone(),
        adapter_match: config.ble.adapter_match.clone(),
        scan_timeout: Duration::from_secs(config.ble.scan_timeout_secs),
        connect_timeout: Duration::from_secs(config.ble.connect_timeout_secs),
        data_timeout: Duration::from_secs(config.ble.data_timeout_secs),
        reconnect_peers: config.ble.reconnect_peers,
    }
}
