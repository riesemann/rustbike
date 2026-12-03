//! The BLE worker: one task owns the adapter, everything else talks to it over
//! a command channel (in) and an event channel (out).
//!
//! A *session* is a **group** of devices: the trainer, a heart-rate strap and
//! one or two Zwift controllers run side by side, each with its own role, and all
//! their notifications are merged into one loop. The state machine is *total*:
//! every way a session can end produces exactly one [`Event::Disconnected`],
//! carrying the reason and how many packets the session had seen, so the caller
//! can never be left waiting.

pub mod cps;
pub mod fan;
pub mod ftms;
pub mod hrs;
pub mod probe;
pub mod scan;
pub mod session;
pub mod shift;
pub mod switchbot;
pub mod uuids;
pub mod zwift;

use std::collections::{BTreeSet, HashMap};
use std::pin::Pin;
use std::time::Duration;

use btleplug::api::{
    Central, CentralEvent, CharPropFlags, Characteristic, Manager as _, Peripheral as _,
    ScanFilter, ValueNotification, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral, PeripheralId};
use futures::stream::SelectAll;
use futures::{Stream, StreamExt};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::ble::cps::CyclingPower;
use crate::ble::ftms::{FitnessMachineFeature, IndoorBikeData, SupportedRange};

/// A peripheral as seen during a scan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    /// The Bluetooth address (`AA:BB:CC:DD:EE:FF`).
    ///
    /// Unlike [`DeviceInfo::id`] — a D-Bus path on Linux (`hci0/dev_D7_20_...`) — this is the thing a
    /// rider can recognise and a config can hold, and it is what the settings page assigns to a role.
    /// Where the platform has no address to hand out (macOS), the id stands in for it — see
    /// [`device_identity`], which is the one place that rule lives.
    pub address: String,
    pub rssi: Option<i16>,
    /// Advertised service UUIDs, 16-bit ones in short form.
    pub services: Vec<String>,
    pub advertises_ftms: bool,
    pub advertises_wahoo: bool,
    /// True when the advertisement mentions the Heart Rate service.
    pub advertises_hrs: bool,
    /// Manufacturer records, company id → payload. Zwift identifies its
    /// controllers through theirs (company id 0x094A, first byte = the kind).
    pub manufacturer_data: Vec<(u16, Vec<u8>)>,
    /// Service records, service UUID (16-bit ones in short form, like [`DeviceInfo::services`]) → payload.
    ///
    /// This is where a SwitchBot device says *which* of its devices it is (its model), while its
    /// manufacturer record says what it is doing right now — see [`crate::ble::switchbot`].
    pub service_data: Vec<(String, Vec<u8>)>,
}

impl DeviceInfo {
    /// The Zwift controller this device is, when its manufacturer record says.
    pub fn zwift_controller(&self) -> Option<zwift::ControllerKind> {
        let (_, payload) = self
            .manufacturer_data
            .iter()
            .find(|(company, _)| *company == zwift::ZWIFT_COMPANY_ID)?;
        payload
            .first()
            .map(|byte| zwift::ControllerKind::from_manufacturer_byte(*byte))
    }
}

/// Everything read from a device once, right after connecting. For the trainer
/// that is its whole self-description; for a strap or a controller only the few
/// values it exposes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionInfo {
    pub id: String,
    pub name: String,
    pub manufacturer: Option<String>,
    pub serial: Option<String>,
    pub hardware_revision: Option<String>,
    pub firmware_revision: Option<String>,
    pub weight_kg: Option<f64>,
    pub battery_percent: Option<u8>,
    pub feature: Option<FitnessMachineFeature>,
    pub resistance_range: Option<SupportedRange>,
    pub power_range: Option<SupportedRange>,
    pub cycling_power_feature: Option<u32>,
    pub mtu: Option<u16>,
    pub rssi: Option<i16>,
    /// UUID of every notify/indicate characteristic that was subscribed.
    pub subscribed: Vec<String>,
    /// UUID of every characteristic the device exposes, in handle order.
    pub characteristic_uuids: Vec<String>,
}

/// Which kind of device a session is talking to. It decides how the
/// notifications are decoded — the link itself is the same for all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Role {
    /// The trainer: Cycling Power, Indoor Bike Data, Zwift's shifting channel.
    #[default]
    Trainer,
    /// A heart-rate chest strap (`0x180D`).
    Strap,
    /// A Zwift controller: Click (v1 or the v2 pucks), Play or Ride.
    Controller,
}

impl Role {
    /// Lenient [`Role`] from a command-line argument.
    pub fn from_str_lossy(text: &str) -> Self {
        match text.trim().to_lowercase().as_str() {
            "strap" | "hr" | "heart" => Role::Strap,
            "click" | "controller" | "play" | "ride" => Role::Controller,
            _ => Role::Trainer,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Trainer => "trainer",
            Role::Strap => "strap",
            Role::Controller => "controller",
        }
    }

    /// Whether silence from this device means it is gone.
    ///
    /// Only the trainer streams continuously (1 Hz), so only there is a gap a
    /// fault. A controller sends **nothing** while it is idle and a strap can
    /// pause between beats — applying the trainer's silence rule to them would
    /// throw a perfectly healthy device out of the group.
    pub fn silence_is_fatal(self) -> bool {
        matches!(self, Role::Trainer)
    }
}

/// One device to connect to, with the role it plays.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub id: String,
    pub role: Role,
}

impl Target {
    pub fn new(id: impl Into<String>, role: Role) -> Self {
        Self {
            id: id.into(),
            role,
        }
    }
}

/// Commands the UI/probe sends to the worker.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Re-run a bounded scan and re-publish every cached device.
    Scan,
    /// Connect to the device with this id (the `PeripheralId` as a string),
    /// talking to it as a trainer.
    Connect(String),
    /// Connect to a device in a specific role.
    ConnectAs { id: String, role: Role },
    /// Connect to several devices at once — trainer, strap and controllers.
    ConnectGroup { targets: Vec<Target> },
    /// End the current session, if any.
    Disconnect,
    /// Whether a ride is being ridden — silence is only fatal while it is ([`member_death`]).
    Riding(bool),
    /// Write raw bytes to a characteristic. In a group this goes to the trainer,
    /// the only device the UI writes to.
    Write { uuid: Uuid, value: Vec<u8> },
    /// Write to **one named device** of the group — a Zwift controller needs a
    /// RideOn handshake and a keep-alive of its own, and the trainer write path
    /// cannot reach it.
    WritePeer {
        id: String,
        uuid: Uuid,
        value: Vec<u8>,
    },
    /// Stop the worker.
    Shutdown,
}

/// Events the worker emits.
#[derive(Debug, Clone)]
pub enum Event {
    Adapter {
        name: String,
        state: String,
    },
    Device(DeviceInfo),
    ScanFinished {
        count: usize,
    },
    Connecting(String),
    Connected(Box<SessionInfo>),
    /// A non-trainer device of the group is up (strap or controller).
    Peer {
        id: String,
        role: Role,
        name: String,
        battery_percent: Option<u8>,
        /// The device's own firmware revision, as it reports it. Two Click
        /// shells that disagree here behave differently, which is worth seeing.
        firmware_revision: Option<String>,
    },
    /// A decoded Cycling Power Measurement frame (`crank` carries the raw
    /// revolution counters; cadence is derived by the aggregator).
    Power(Box<CyclingPower>),
    /// A decoded Indoor Bike Data frame.
    Bike(Box<IndoorBikeData>),
    /// A decoded heart-rate frame from a strap.
    HeartRate(Box<hrs::HeartRate>),
    /// A button frame from a Zwift controller.
    Controller {
        id: String,
        message: zwift::ControllerMessage,
    },
    /// The trainer's verdict on a command, from the shifting channel's `SYNC_TX`.
    ///
    /// The gear is never reported back on any channel, so this answer is the only evidence that
    /// a gear change was applied at all — see [`zwift::Answer`].
    ShiftAnswer(Box<zwift::Answer>),
    /// A frame from the shifting channel's own streams (`ASYNC`, or a `SYNC_TX` frame this app
    /// does not recognise), raw.
    ///
    /// They arrived and were thrown away before this variant existed, which is the worst of both
    /// worlds: traffic that costs nothing to keep and cannot be reconstructed later. The session
    /// logs the first few and stops, because at 1 Hz they would bury the ride's own lines.
    ShiftAsync(Vec<u8>),
    /// Every notification, raw — the ground truth for protocol work.
    ///
    /// `id` is the device it came from: with two Click shells in one session a
    /// frame is unreadable without knowing *which* shell sent it.
    Raw {
        id: String,
        uuid: Uuid,
        value: Vec<u8>,
    },
    /// A peer's link ended. The session keeps running, and the worker will try to
    /// bring the device back on its own unless `reconnect_peers` is off — so the
    /// app has to be told, or it would keep a dead puck in its "who is up" list.
    PeerLost {
        id: String,
        role: Role,
        name: String,
        reason: String,
    },
    /// A line for the log that is neither data nor a fault — the worker saying
    /// what it just did.
    Note(String),
    /// The session ended. Exactly one per session; `packets` counts every device.
    Disconnected {
        reason: String,
        packets: u64,
    },
    Error(String),
}

/// Worker configuration.
#[derive(Debug, Clone)]
pub struct BleConfig {
    /// Case-insensitive substring the peripheral name must contain.
    pub name_match: String,
    /// Optional adapter-name substring (empty = first adapter).
    pub adapter_match: String,
    pub scan_timeout: Duration,
    pub connect_timeout: Duration,
    /// Treat this much silence from the **trainer** as a dead session.
    pub data_timeout: Duration,
    /// Bring a dropped *peer* (strap, controller) back on its own. The trainer is
    /// never reconnected: without it the session ends, as it always did.
    pub reconnect_peers: bool,
}

impl Default for BleConfig {
    fn default() -> Self {
        Self {
            name_match: "KICKR".to_string(),
            adapter_match: String::new(),
            scan_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(20),
            data_timeout: Duration::from_secs(10),
            reconnect_peers: true,
        }
    }
}

/// Handle to a running worker.
pub struct Ble {
    commands: mpsc::Sender<Command>,
    pub events: mpsc::Receiver<Event>,
}

impl Ble {
    /// Spawn the worker on the current tokio runtime.
    pub fn spawn(config: BleConfig) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel(32);
        let (ev_tx, ev_rx) = mpsc::channel(256);
        tokio::spawn(async move {
            if let Err(err) = run_worker(config, cmd_rx, ev_tx.clone()).await {
                let _ = ev_tx.send(Event::Error(format!("{err:#}"))).await;
            }
        });
        Self {
            commands: cmd_tx,
            events: ev_rx,
        }
    }

    pub async fn send(&self, command: Command) {
        let _ = self.commands.send(command).await;
    }

    /// Non-blocking send for the UI thread.
    pub fn send_now(&self, command: Command) -> bool {
        self.commands.try_send(command).is_ok()
    }

    /// Non-blocking receive for the UI thread; `None` when nothing is pending.
    pub fn poll(&mut self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

/// Every device's notification stream, tagged with its index in `members`,
/// merged into one: `(member index, notification)`.
type TaggedNotifications = Pin<Box<dyn Stream<Item = (usize, ValueNotification)> + Send>>;

type MergedNotifications = SelectAll<TaggedNotifications>;

/// One connected device of a group session.
struct Member {
    target: Target,
    peripheral: Peripheral,
    subscribed: Vec<Uuid>,
    info: SessionInfo,
    packets: u64,
    /// How many packets this member had when the current ride began.
    ///
    /// The difference is what says whether the ride has heard from it *at all*: a ride that starts against a
    /// trainer which is still asleep must not be killed by silence before its first packet — the rider is
    /// getting on the bike, and the trainer wakes when he pedals. Once one packet has arrived, the ordinary
    /// timeout applies.
    riding_packets: u64,
    /// Consecutive reads of BlueZ's `Connected` property saying "no".
    down: u8,
    /// Consecutive property reads that failed outright.
    errors: u8,
    last_packet: tokio::time::Instant,
    dead: bool,
    /// A reconnect task is running for this member.
    reconnecting: bool,
    /// When the next attempt may start.
    retry_at: Option<tokio::time::Instant>,
    /// Attempts since the link was last up — the first failure is reported, the
    /// repeats are not, or a strap lying switched off would log forever.
    attempts: u32,
    /// A write to this device has already failed since the link came up. The
    /// keep-alive keeps trying while the link is down; saying so once per outage
    /// is information, saying it every five seconds is noise.
    write_faulted: bool,
}

/// How often a dropped peer is retried, and how far the gap is allowed to grow.
const RECONNECT_DELAY: Duration = Duration::from_secs(5);
const RECONNECT_MAX_DELAY: Duration = Duration::from_secs(30);

/// The backoff for the n-th attempt (5 s, 10 s, 20 s, then 30 s).
fn reconnect_delay(attempts: u32) -> Duration {
    let steps = attempts.saturating_sub(1).min(3);
    (RECONNECT_DELAY * 2u32.saturating_pow(steps)).min(RECONNECT_MAX_DELAY)
}

/// Why a member counts as gone — pure, so the rule is testable.
///
/// * one odd property read is never enough (the counts are debounced);
/// * only a **trainer** dies of silence ([`Role::silence_is_fatal`]);
/// * silence only counts **while a ride is being ridden**. A trainer with nobody on the bike goes quiet on
///   its own — a KICKR stops streaming after a couple of minutes standing still — and a rider who is still
///   choosing a route, or standing on the start screen after `READY - GO!`, must not lose the connection for
///   that ("wenn ich zu lange warte ... nach dem Go! ... connection ended - trainer ...: no data after 136
///   packets"). The *link* is still watched either way: `down` and `errors` say when it is really gone;
/// * and only a device this ride has **heard from** can go silent. A ride that starts against a trainer which
///   is still asleep would otherwise be killed by the timeout while the rider is getting on the bike — the
///   count of packets is what tells "quiet" from "has not said anything yet".
fn member_death(
    role: Role,
    down: u8,
    errors: u8,
    silent_for: Duration,
    data_timeout: Duration,
    heard_this_ride: bool,
    riding: bool,
) -> Option<&'static str> {
    if down >= 2 {
        return Some("link dropped");
    }
    if errors >= 3 {
        return Some("link lost");
    }
    if riding && role.silence_is_fatal() && heard_this_ride && silent_for > data_timeout {
        return Some("no data");
    }
    None
}

struct Worker {
    config: BleConfig,
    commands: mpsc::Receiver<Command>,
    events: mpsc::Sender<Event>,
    adapter: Adapter,
    devices: HashMap<String, Peripheral>,
    /// Ids already published, so a repeated scan does not spam the UI.
    published: Vec<String>,
    /// Whether a ride is being ridden: the start screen says `false` while it holds the session, the ride
    /// says `true`. See [`member_death`] for why the difference matters.
    riding: bool,
}

async fn run_worker(
    config: BleConfig,
    commands: mpsc::Receiver<Command>,
    events: mpsc::Sender<Event>,
) -> anyhow::Result<()> {
    let manager = Manager::new().await?;
    let adapters = manager.adapters().await?;
    let wanted = config.adapter_match.to_lowercase();
    let mut adapter = None;
    for candidate in adapters {
        let info = candidate
            .adapter_info()
            .await
            .unwrap_or_else(|_| "unknown".to_string());
        if wanted.is_empty() || info.to_lowercase().contains(&wanted) {
            adapter = Some((candidate, info));
            break;
        }
    }
    let (adapter, name) = adapter.ok_or_else(|| anyhow::anyhow!("no Bluetooth adapter found"))?;

    let state = format!("{:?}", adapter.adapter_state().await);
    let worker = Worker {
        config,
        commands,
        events: events.clone(),
        adapter,
        devices: HashMap::new(),
        published: Vec::new(),
        // A worker nobody told otherwise is one with a ride on it: this is the behaviour the ride and the
        // headless probe have always had.
        riding: true,
    };
    worker.emit(Event::Adapter { name, state }).await;
    worker.run().await
}

impl Worker {
    async fn run(mut self) -> anyhow::Result<()> {
        self.scan().await?;

        while let Some(command) = self.commands.recv().await {
            match command {
                Command::Scan => self.scan().await?,
                Command::Connect(id) => self.session(vec![Target::new(id, Role::Trainer)]).await?,
                Command::ConnectAs { id, role } => {
                    self.session(vec![Target::new(id, role)]).await?
                }
                Command::ConnectGroup { targets } => self.session(targets).await?,
                // No session, nothing to disconnect — and no fault either: the
                // app sends `Disconnect` before every `Scan` (a rescan, a stop),
                // and whether the worker still has a session at that moment is a
                // race it cannot lose gracefully by shouting.
                Command::Disconnect => {}
                Command::Riding(riding) => self.riding = riding,
                // Writes are best-effort by nature: the slope, the shell's
                // keep-alive and the gear frames all have the app's own clock,
                // so during a rescan the app is always a moment ahead of the
                // worker. Reporting that as an error put a red "no session to
                // write to" in the rider's window which meant nothing and stayed
                // there for the rest of the ride.
                Command::Write { .. } | Command::WritePeer { .. } => {}
                Command::Shutdown => break,
            }
        }
        Ok(())
    }

    async fn emit(&self, event: Event) {
        let _ = self.events.send(event).await;
    }

    /// One bounded scan. A manual rescan re-publishes every cached device,
    /// otherwise a known-but-quiet trainer would never come back into the list.
    async fn scan(&mut self) -> anyhow::Result<()> {
        let mut central_events = self.adapter.events().await?;
        self.adapter.start_scan(ScanFilter::default()).await?;

        let deadline = tokio::time::Instant::now() + self.config.scan_timeout;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            match tokio::time::timeout(remaining, central_events.next()).await {
                Ok(Some(CentralEvent::DeviceDiscovered(id)))
                | Ok(Some(CentralEvent::DeviceUpdated(id))) => self.remember(id).await,
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => break,
            }
        }
        self.adapter.stop_scan().await?;

        for id in self.published.clone() {
            if let Some(info) = self.device_info(&id).await {
                self.emit(Event::Device(info)).await;
            }
        }
        self.emit(Event::ScanFinished {
            count: self.published.len(),
        })
        .await;
        Ok(())
    }

    async fn remember(&mut self, id: PeripheralId) {
        let key = id.to_string();
        let Ok(peripheral) = self.adapter.peripheral(&id).await else {
            return;
        };
        self.devices.insert(key.clone(), peripheral);
        if !self.published.contains(&key) {
            self.published.push(key.clone());
        }
        if let Some(info) = self.device_info(&key).await {
            self.emit(Event::Device(info)).await;
        }
    }

    async fn device_info(&self, key: &str) -> Option<DeviceInfo> {
        let peripheral = self.devices.get(key)?;
        describe(key, peripheral).await
    }

    /// Connect every target, then hand the group to the session loop.
    ///
    /// A device that cannot be reached is reported and skipped — the rest of the
    /// group still runs. Only a missing **trainer** ends the attempt, because
    /// without it there is nothing to shift and nothing to show.
    async fn session(&mut self, targets: Vec<Target>) -> anyhow::Result<()> {
        let wants_trainer = targets.iter().any(|target| target.role == Role::Trainer);
        if let Some(trainer) = targets.iter().find(|target| target.role == Role::Trainer) {
            self.emit(Event::Connecting(trainer.id.clone())).await;
        }

        let mut members = Vec::new();
        for target in &targets {
            match self.join(target).await {
                Ok(member) => {
                    if member.target.role == Role::Trainer {
                        self.emit(Event::Connected(Box::new(member.info.clone())))
                            .await;
                    } else {
                        self.emit(Event::Peer {
                            id: member.target.id.clone(),
                            role: member.target.role,
                            name: member.info.name.clone(),
                            battery_percent: member.info.battery_percent,
                            firmware_revision: member.info.firmware_revision.clone(),
                        })
                        .await;
                    }
                    members.push(member);
                }
                Err(err) => {
                    // A shell that will not connect is the failure a rider can fix
                    // himself — the pucks only advertise after a tap — so the line
                    // has to say how. Asking again costs one keystroke; guessing
                    // costs a ride without gears.
                    let hint = match target.role {
                        Role::Controller => " (tap the shell, then press S to rescan)",
                        _ => "",
                    };
                    self.emit(Event::Error(format!(
                        "{} {}: {err:#}{hint}",
                        target.role.as_str(),
                        target.id
                    )))
                    .await;
                }
            }
        }

        let has_trainer = members
            .iter()
            .any(|member| member.target.role == Role::Trainer);
        if wants_trainer && !has_trainer {
            disconnect_all(&members).await;
            self.emit(Event::Disconnected {
                reason: "the trainer could not be connected".into(),
                packets: 0,
            })
            .await;
            return Ok(());
        }

        self.run_group(members).await
    }

    /// Connect one device and subscribe to everything it notifies.
    async fn join(&mut self, target: &Target) -> anyhow::Result<Member> {
        let Some(peripheral) = self.resolve(&target.id).await else {
            anyhow::bail!("not found (switch it on, then rescan)");
        };
        if let Err(err) =
            connect_tolerant(&peripheral, self.config.connect_timeout, CONNECT_BUDGET).await
        {
            // A cached handle can point at a device object BlueZ has dropped;
            // re-resolve once before calling it gone.
            self.scan().await?;
            let Some(peripheral) = self.resolve(&target.id).await else {
                anyhow::bail!("connect failed ({err:#}) and the device is gone");
            };
            connect_tolerant(&peripheral, self.config.connect_timeout, CONNECT_BUDGET).await?;
        }
        self.subscribe_and_read(peripheral, target).await
    }

    async fn subscribe_and_read(
        &mut self,
        peripheral: Peripheral,
        target: &Target,
    ) -> anyhow::Result<Member> {
        let (member, notes) = subscribe_member(peripheral, target, &self.config).await?;
        for note in notes {
            self.emit(note).await;
        }
        Ok(member)
    }

    /// The session loop: one `select!` over the commands, the merged
    /// notification streams of every device and a link watchdog.
    async fn run_group(&mut self, mut members: Vec<Member>) -> anyhow::Result<()> {
        // One stream per device, tagged with its index in `members`.
        let mut streams: Vec<TaggedNotifications> = Vec::new();
        for (index, member) in members.iter().enumerate() {
            match member.peripheral.notifications().await {
                Ok(stream) => streams.push(Box::pin(stream.map(move |n| (index, n)))),
                Err(err) => {
                    self.emit(Event::Error(format!(
                        "{}: notification stream failed: {err:#}",
                        member.info.name
                    )))
                    .await;
                }
            }
        }
        let mut merged: Option<MergedNotifications> =
            (!streams.is_empty()).then(|| SelectAll::from_iter(streams));

        // Reconnect attempts run in their own tasks and report back here; one at
        // a time, because every attempt does its own scan.
        let (reconnect_tx, mut reconnect_rx) = mpsc::channel::<Reconnect>(4);

        let trainer_index = members
            .iter()
            .position(|member| member.target.role == Role::Trainer);

        // BlueZ keeps a notification stream open across a link drop, so every
        // link has to be polled; silence is a second, independent signal.
        let mut watchdog = tokio::time::interval(Duration::from_secs(1));
        watchdog.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let reason: String;

        loop {
            tokio::select! {
                command = self.commands.recv() => match command {
                    Some(Command::Riding(riding)) => {
                        // A new ride starts with a clean expectation for every member: what it heard *before*
                        // this ride does not count as having heard from it now.
                        if riding {
                            for member in members.iter_mut() {
                                member.riding_packets = member.packets;
                                member.last_packet = tokio::time::Instant::now();
                            }
                        }
                        self.riding = riding;
                    }
                    Some(Command::Disconnect) | None => {
                        // The app asked for this: a rescan (a shell that never
                        // came in) or the end of the ride. "by user" blamed the
                        // rider for our own teardown and sent a log reader
                        // looking for a click that never happened.
                        reason = "session ended by the app (stop or rescan)".into();
                        break;
                    }
                    Some(Command::Shutdown) => {
                        reason = "shutdown".into();
                        break;
                    }
                    Some(Command::Write { uuid, value }) => {
                        // The trainer is the device the UI writes to (handshake,
                        // gear frames).
                        let target = trainer_index
                            .map(|index| &members[index])
                            .or_else(|| members.first());
                        match target {
                            Some(member) => {
                                if let Err(err) = write_raw(&member.peripheral, uuid, &value).await {
                                    self.emit(Event::Error(format!("write {uuid}: {err:#}"))).await;
                                }
                            }
                            None => {
                                self.emit(Event::Error("no device to write to".into())).await;
                            }
                        }
                    }
                    Some(Command::WritePeer { id, uuid, value }) => {
                        match members.iter_mut().find(|member| member.target.id == id) {
                            Some(member) => {
                                if let Err(err) =
                                    write_raw(&member.peripheral, uuid, &value).await
                                {
                                    // Once per outage: the keep-alive fires every
                                    // 5 s, and a link that is down for twenty
                                    // seconds must not fill the log with the same
                                    // failure four times (measured: it did).
                                    if !member.write_faulted {
                                        member.write_faulted = true;
                                        self.emit(Event::Error(format!(
                                            "write {uuid} to {}: {err:#}",
                                            member.info.name
                                        )))
                                        .await;
                                    }
                                }
                            }
                            None => {
                                self.emit(Event::Error(format!("no device {id} to write to")))
                                    .await;
                            }
                        }
                    }
                    Some(Command::Connect(id)) | Some(Command::ConnectAs { id, .. }) => {
                        self.emit(Event::Error(format!(
                            "already connected to {id} — press s to rescan and reconnect"
                        )))
                        .await;
                    }
                    Some(Command::ConnectGroup { .. }) => {
                        self.emit(Event::Error(
                            "a session is already running — press s to rescan and reconnect".into(),
                        ))
                        .await;
                    }
                    Some(Command::Scan) => {
                        self.emit(Event::Error("cannot scan while connected".into())).await;
                    }
                },
                (index, notification) = next_notification(&mut merged) => {
                    let member = &mut members[index];
                    if member.dead {
                        continue;
                    }
                    member.packets += 1;
                    member.last_packet = tokio::time::Instant::now();
                    let uuid = notification.uuid;
                    let value = notification.value;
                    let decoded = decode(uuid, &value, member.target.role, &member.target.id);
                    self.emit(Event::Raw {
                        id: member.target.id.clone(),
                        uuid,
                        value,
                    })
                    .await;
                    if let Some(event) = decoded {
                        self.emit(event).await;
                    }
                }
                Some(done) = reconnect_rx.recv() => {
                    let Reconnect { index, result } = done;
                    let attempts = members[index].attempts;
                    let packets = members[index].packets;
                    match result {
                        Ok((fresh, notes)) => {
                            // The link is back. Take the new one but keep the
                            // slot: the merged stream tags everything with it.
                            let stream = fresh.peripheral.notifications().await;
                            members[index] = fresh;
                            members[index].packets = packets;
                            let member = &members[index];
                            match stream {
                                Ok(stream) => {
                                    let tagged: TaggedNotifications =
                                        Box::pin(stream.map(move |n| (index, n)));
                                    // Take the merge apart and put it back: the
                                    // borrow checker cannot see that the `None`
                                    // arm wants to replace it.
                                    let mut target = merged.take();
                                    match target.as_mut() {
                                        Some(existing) => existing.push(tagged),
                                        None => {
                                            // Every stream had failed before;
                                            // this one becomes the first.
                                            let mut fresh = MergedNotifications::new();
                                            fresh.push(tagged);
                                            target = Some(fresh);
                                        }
                                    }
                                    merged = target;
                                }
                                Err(err) => {
                                    self.emit(Event::Error(format!(
                                        "{} {}: notification stream failed: {err:#}",
                                        member.target.role.as_str(),
                                        member.info.name
                                    )))
                                    .await;
                                }
                            }
                            self.emit(Event::Peer {
                                id: member.target.id.clone(),
                                role: member.target.role,
                                name: member.info.name.clone(),
                                battery_percent: member.info.battery_percent,
                                firmware_revision: member.info.firmware_revision.clone(),
                            })
                            .await;
                            self.emit(Event::Note(format!(
                                "{} {}: reconnected on attempt {attempts}",
                                member.target.role.as_str(),
                                member.info.name
                            )))
                            .await;
                            for note in notes {
                                self.emit(note).await;
                            }
                        }
                        Err(err) => {
                            let member = &mut members[index];
                            member.reconnecting = false;
                            // `attempts` counts the attempts *started*, so the
                            // count is bumped where one is spawned, not here.
                            let delay = reconnect_delay(member.attempts.max(1));
                            member.retry_at = Some(tokio::time::Instant::now() + delay);
                            // Report the first failure, then stay quiet: a strap
                            // lying switched off must not fill the log.
                            if member.attempts == 1 {
                                self.emit(Event::Error(format!(
                                    "{} {}: reconnect failed ({err:#}), retrying",
                                    member.target.role.as_str(),
                                    member.info.name
                                )))
                                .await;
                            }
                        }
                    }
                }
                _ = watchdog.tick() => {
                    let mut trainer_reason: Option<String> = None;
                    for (index, member) in members.iter_mut().enumerate() {
                        if member.dead {
                            continue;
                        }
                        match member.peripheral.is_connected().await {
                            Ok(true) => {
                                member.down = 0;
                                member.errors = 0;
                                // The link is up: a later outage may report a
                                // write failure again.
                                member.write_faulted = false;
                            }
                            Ok(false) => {
                                member.errors = 0;
                                member.down += 1;
                            }
                            Err(_) => {
                                member.errors += 1;
                            }
                        }
                        let death = member_death(
                            member.target.role,
                            member.down,
                            member.errors,
                            member.last_packet.elapsed(),
                            self.config.data_timeout,
                            member.packets > member.riding_packets,
                            self.riding,
                        );
                        let Some(why) = death else { continue };
                        member.dead = true;
                        let note = format!(
                            "{} {}: {why} after {} packets",
                            member.target.role.as_str(),
                            member.info.name,
                            member.packets
                        );
                        if Some(index) == trainer_index {
                            // Without the trainer there is nothing to shift and
                            // nothing to show: the session ends, as it always did.
                            self.emit(Event::Error(note.clone())).await;
                            trainer_reason = Some(note);
                        } else {
                            let _ = member.peripheral.disconnect().await;
                            member.attempts = 0;
                            member.retry_at = None;
                            self.emit(Event::PeerLost {
                                id: member.target.id.clone(),
                                role: member.target.role,
                                name: member.info.name.clone(),
                                // Without the role/name prefix: the app writes
                                // those itself, and the log showed them twice.
                                reason: format!("{why} after {} packets", member.packets),
                            })
                            .await;
                        }
                    }
                    if let Some(note) = trainer_reason {
                        reason = note;
                        break;
                    }
                    // Bring the peers back on their own — one attempt at a time,
                    // each starting from a fresh scan for the device.
                    if self.config.reconnect_peers
                        && !members.iter().any(|member| member.reconnecting)
                    {
                        let now = tokio::time::Instant::now();
                        for (index, member) in members.iter_mut().enumerate() {
                            if member.target.role == Role::Trainer
                                || !member.dead
                                || member.reconnecting
                                || member.retry_at.is_some_and(|at| at > now)
                            {
                                continue;
                            }
                            member.reconnecting = true;
                            member.attempts += 1;
                            let adapter = self.adapter.clone();
                            let config = self.config.clone();
                            let target = member.target.clone();
                            // The handle the member had: tried before any scan,
                            // so a blink does not start a discovery mid-ride.
                            let cached = member.peripheral.clone();
                            let tx = reconnect_tx.clone();
                            tokio::spawn(async move {
                                let result =
                                    open_member(&adapter, &config, &target, Some(cached)).await;
                                let _ = tx.send(Reconnect { index, result }).await;
                            });
                            break;
                        }
                    }
                }
            }
        }

        disconnect_all(&members).await;
        let packets = members.iter().map(|member| member.packets).sum();
        self.emit(Event::Disconnected { reason, packets }).await;
        Ok(())
    }

    /// Look the device up in the cache, re-scanning once if its handle is stale.
    async fn resolve(&mut self, id: &str) -> Option<Peripheral> {
        if let Some(peripheral) = self.devices.get(id)
            && peripheral.properties().await.is_ok()
        {
            return Some(peripheral.clone());
        }
        self.scan().await.ok()?;
        self.devices.get(id).cloned()
    }
}

/// A finished reconnect attempt, handed back into the session loop.
struct Reconnect {
    /// The slot in `members` the attempt belongs to — the merged stream tags
    /// every notification with it, so a link that comes back has to land there.
    index: usize,
    result: anyhow::Result<(Member, Vec<Event>)>,
}

/// Find a device by its cached id in a fresh scan.
///
/// A reconnect cannot reuse a handle: BlueZ drops the device object of an
/// *unpaired* peripheral when the link ends, so the id has to be resolved again.
async fn find_peripheral(
    adapter: &Adapter,
    id: &str,
    scan_timeout: Duration,
) -> anyhow::Result<Peripheral> {
    let mut events = adapter.events().await?;
    adapter.start_scan(ScanFilter::default()).await?;
    let deadline = tokio::time::Instant::now() + scan_timeout;
    let mut found: Option<PeripheralId> = None;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, events.next()).await {
            Ok(Some(CentralEvent::DeviceDiscovered(peripheral)))
            | Ok(Some(CentralEvent::DeviceUpdated(peripheral))) => {
                if peripheral.to_string() == id {
                    found = Some(peripheral);
                    break;
                }
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    let _ = adapter.stop_scan().await;
    let peripheral =
        found.ok_or_else(|| anyhow::anyhow!("not found in a {scan_timeout:?} scan"))?;
    Ok(adapter.peripheral(&peripheral).await?)
}

/// Connect a device from scratch and subscribe to everything it notifies.
///
/// Free-standing (no `&Worker`) on purpose: a reconnect runs in its own task,
/// because a connect takes seconds and doing it inside the session loop would
/// stall every other device's stream — long enough to trip the trainer's silence
/// rule and end the whole session.
///
/// `cached` is the handle the member already had. It is tried first, and that is
/// not a shortcut but the difference between a blip and a hole: a discovery scan
/// takes seconds, and during a ride the scan competes with the streams of the
/// devices that are still connected. BlueZ only drops the device object of an
/// *unpaired* peripheral, so a scan is sometimes unavoidable — but it is the
/// second choice, and a short one.
async fn open_member(
    adapter: &Adapter,
    config: &BleConfig,
    target: &Target,
    cached: Option<Peripheral>,
) -> anyhow::Result<(Member, Vec<Event>)> {
    let started = tokio::time::Instant::now();
    let mut notes: Vec<Event> = Vec::new();

    // 1. A link that never really went (the watchdog caught it late, or BlueZ
    //    finished the connection itself): subscribe and be done.
    if let Some(peripheral) = cached.as_ref()
        && link_is_up(peripheral).await
        && let Ok((member, mut done)) = subscribe_member(peripheral.clone(), target, config).await
    {
        done.insert(
            0,
            Event::Note(back_after(
                &member,
                started.elapsed(),
                "the link it still had",
            )),
        );
        return Ok((member, done));
    }

    // 2. The handle from the last session — briefly. BlueZ only drops the device
    //    object of an *unpaired* peripheral, so it can save the discovery scan;
    //    but measured twice it spent its whole window while a scan found the
    //    device immediately, so its budget is short and its failure is only a
    //    remark.
    if let Some(peripheral) = cached {
        let attempt = connect_tolerant(
            &peripheral,
            peer_connect_timeout(config.connect_timeout),
            CACHED_TRY_BUDGET,
        )
        .await;
        match attempt {
            Ok(()) => match subscribe_member(peripheral, target, config).await {
                Ok((member, mut done)) => {
                    done.insert(
                        0,
                        Event::Note(back_after(
                            &member,
                            started.elapsed(),
                            "the handle it had",
                        )),
                    );
                    return Ok((member, done));
                }
                Err(err) => notes.push(Event::Note(format!(
                    "reconnect: the old handle connected but stayed unusable ({err:#}), looking again"
                ))),
            },
            Err(err) => notes.push(Event::Note(format!(
                "reconnect: the old handle did not connect ({err:#}), looking again"
            ))),
        }
    }

    // 3. A fresh look — short on purpose: the configured scan window is sized for
    //    waking sleeping pucks at the start of a ride, not for every reconnect.
    let scan_timeout = reconnect_scan_timeout(config.scan_timeout);
    let peripheral = find_peripheral(adapter, &target.id, scan_timeout).await?;
    connect_tolerant(
        &peripheral,
        peer_connect_timeout(config.connect_timeout),
        FRESH_TRY_BUDGET,
    )
    .await?;
    let (member, mut done) = subscribe_member(peripheral, target, config).await?;
    done.insert(
        0,
        Event::Note(back_after(&member, started.elapsed(), "a fresh scan")),
    );
    notes.append(&mut done);
    Ok((member, notes))
}

/// What a returned peer says about its way back, so the next log can tell a fast
/// recovery from a slow one — and which of the two paths did the work.
fn back_after(member: &Member, took: std::time::Duration, how: &str) -> String {
    format!(
        "reconnect: {} {} back via {how} after {:.1} s",
        member.target.role.as_str(),
        member.info.name,
        took.as_secs_f32()
    )
}

/// How long a *reconnect* may spend on one connect attempt.
///
/// A peer's link comes back in a second or two, or the peer is asleep; a 20 s
/// attempt only delays finding that out, and while it runs the gears are gone.
/// (Measured on a Click v2 that drops its link about once a minute.)
const PEER_CONNECT_MAX: Duration = Duration::from_secs(8);

fn peer_connect_timeout(configured: Duration) -> Duration {
    configured.min(PEER_CONNECT_MAX)
}

/// How long a *reconnect* may scan for a device that has to come back.
///
/// Deliberately capped even when the configured window is long: a rider who gives
/// the first scan 20 seconds (to wake sleeping pucks) does not want a 20-second
/// discovery — with the trainer's stream unread in the meantime — every time a
/// shell blinks.
const RECONNECT_SCAN_MAX: Duration = Duration::from_secs(5);

fn reconnect_scan_timeout(configured: Duration) -> Duration {
    configured.min(RECONNECT_SCAN_MAX)
}

/// How many times one `connect` may be tried when BlueZ refuses to start a third
/// one, how long to wait in between, and how long each wait for the connection
/// BlueZ is already making may last.
///
/// BlueZ connects a known device on its own the moment it advertises, and it
/// answers `org.bluez.Error.InProgress` while that (or a pairing) is under way:
/// its `dev_connect` returns InProgress when `dev->connect` is set or when the
/// device is bonding, and returns *success* instead when the link is already up.
/// So another `Connect` only repeats the same answer — the attempt being waited
/// for is ours as well (measured at the handlebar and headless: InProgress
/// persisted for tens of seconds, on the shifter shell **and** on the heart-rate
/// strap, and `is_connected()` became true by itself).
const CONNECT_ATTEMPTS: u32 = 3;
const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(800);
const CONNECT_WAIT_STEP: Duration = Duration::from_millis(250);
const CONNECT_WAIT_MAX: Duration = Duration::from_secs(12);

/// The whole tolerant connect may take this long. A link that is coming back
/// does so in seconds; past this the peer is asleep and the caller should hear
/// about it instead of blocking the reconnect queue.
const CONNECT_BUDGET: Duration = Duration::from_secs(20);

/// How long a reconnect spends on the handle from the last session before it
/// starts looking afresh — and the budget for that fresh attempt.
///
/// The old handle is worth a try (it skips a discovery scan), but not much of
/// one: measured twice, it burned its whole window while a scan found the shell
/// immediately.
const CACHED_TRY_BUDGET: Duration = Duration::from_secs(4);
const FRESH_TRY_BUDGET: Duration = Duration::from_secs(15);

/// How often a GATT operation that BlueZ is not ready for is retried, and how
/// many times.
///
/// Right after a connect BlueZ may still be resolving services, and until it is
/// done `subscribe` and even a write answer `In Progress` — or `Not connected` —
/// and then work fine a moment later. Measured on a Click v2 reconnect: seven
/// characteristics and the greeting. Reporting those as broken characteristics
/// leaves a session that shifts but is subscribed to nothing.
const GATT_ATTEMPTS: u32 = 6;
const GATT_RETRY_DELAY: Duration = Duration::from_millis(400);

/// Is this BlueZ saying "not now" rather than "no"?
pub(crate) fn bluez_busy(error: &str) -> bool {
    connecting_elsewhere(error) || error.to_ascii_lowercase().contains("not connected")
}

/// Run a GATT operation, waiting out BlueZ's "not now" answers.
///
/// Generic over the error type on purpose: `subscribe` fails with
/// `btleplug::Error`, a write with `anyhow::Error`, and both carry the same
/// D-Bus text this matches on.
pub(crate) async fn with_busy_retry<T, E, F, Fut>(what: &str, mut op: F) -> Result<T, String>
where
    E: std::fmt::Display,
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, E>>,
{
    let mut last: Option<String> = None;
    for attempt in 1..=GATT_ATTEMPTS {
        match op().await {
            Ok(value) => return Ok(value),
            Err(err) => {
                let text = format!("{err:#}");
                let busy = bluez_busy(&text);
                last = Some(text);
                if !busy || attempt == GATT_ATTEMPTS {
                    break;
                }
                tokio::time::sleep(GATT_RETRY_DELAY).await;
            }
        }
    }
    Err(format!("{what}: {}", last.unwrap_or_default()))
}

/// Is this BlueZ saying "somebody is already connecting to it"?
///
/// The D-Bus error arrives as a message, not as a typed variant
/// (`btleplug::Error::Other` wrapping the string "In Progress"), so this matches
/// the text — deliberately as a plain-string function, so the real message can
/// be pinned by a test.
fn connecting_elsewhere(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    // Both spellings: the message BlueZ sends ("In Progress") and the D-Bus
    // error name it comes from (`org.bluez.Error.InProgress`).
    lower.contains("in progress")
        || lower.contains("inprogress")
        || lower.contains("already connected")
        || lower.contains("busy")
}

/// Connect, tolerating a connection that BlueZ is already making.
///
/// Checks first: after a wait the device is often connected already, and a
/// second `Connect` on a connected device is itself an error.
async fn connect_tolerant(
    peripheral: &Peripheral,
    timeout: Duration,
    budget: Duration,
) -> anyhow::Result<()> {
    let started = tokio::time::Instant::now();
    let mut last: Option<btleplug::Error> = None;
    for attempt in 1..=CONNECT_ATTEMPTS {
        if link_is_up(peripheral).await {
            return Ok(());
        }
        let remaining = budget.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        match peripheral
            .connect_with_timeout(timeout.min(remaining))
            .await
        {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = connecting_elsewhere(&err.to_string());
                last = Some(err);
                if !retryable {
                    break;
                }
                // Wait for the connection BlueZ is already making, rather than
                // asking for another one (which would only repeat the answer).
                let left = budget.saturating_sub(started.elapsed());
                if left.is_zero() {
                    break;
                }
                if wait_until_up(peripheral, CONNECT_WAIT_MAX.min(left)).await {
                    return Ok(());
                }
                if attempt < CONNECT_ATTEMPTS {
                    tokio::time::sleep(CONNECT_RETRY_DELAY).await;
                }
            }
        }
    }
    Err(match last {
        Some(err) => anyhow::anyhow!("connect failed: {err:#}"),
        None => anyhow::anyhow!("connect failed: no attempt was made"),
    })
}

/// Poll the link until it is up, and report whether it got there.
async fn wait_until_up(peripheral: &Peripheral, max: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + max;
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(CONNECT_WAIT_STEP).await;
        if link_is_up(peripheral).await {
            return true;
        }
    }
    false
}

/// Does BlueZ consider this device connected? A failed property read counts as
/// "no" — a device object that has gone away cannot be connected.
async fn link_is_up(peripheral: &Peripheral) -> bool {
    peripheral.is_connected().await.unwrap_or(false)
}

/// Discover, subscribe to every notify/indicate characteristic, greet a
/// controller, then read what the device says about itself.
///
/// Returns the events worth showing instead of emitting them itself, so it stays
/// usable from a spawned task.
async fn subscribe_member(
    peripheral: Peripheral,
    target: &Target,
    config: &BleConfig,
) -> anyhow::Result<(Member, Vec<Event>)> {
    let mut notes = Vec::new();
    if let Err(err) = peripheral
        .discover_services_with_timeout(config.connect_timeout)
        .await
    {
        let _ = peripheral.disconnect().await;
        anyhow::bail!("service discovery failed: {err:#}");
    }

    let characteristics = peripheral.characteristics();
    // Subscribe to everything that notifies, so the probe sees the whole
    // conversation — vendor characteristics included. Each one waits out
    // BlueZ's "not now" (see `with_busy_retry`).
    let mut subscribed: Vec<Uuid> = Vec::new();
    for characteristic in &characteristics {
        // GATT's own Service Changed is the operating system's bookkeeping, not the
        // device's data: Windows owns that subscription and refuses ours with Access
        // Denied (`HRESULT(0x80070005)`), which read as a connection error on the
        // Windows build. The app discovers once, on connect, so it never needs the
        // notice — skip it instead of reporting a fault that is not one.
        if characteristic.uuid == uuids::SERVICE_CHANGED {
            continue;
        }
        if characteristic.properties.contains(CharPropFlags::NOTIFY)
            || characteristic.properties.contains(CharPropFlags::INDICATE)
        {
            match with_busy_retry(&format!("subscribe {}", characteristic.uuid), || {
                peripheral.subscribe(characteristic)
            })
            .await
            {
                Ok(()) => subscribed.push(characteristic.uuid),
                Err(err) => notes.push(Event::Error(err)),
            }
        }
    }

    // A controller that is subscribed to nothing is not back: it would look
    // connected, report no fault, and never deliver a press. Fail the attempt
    // instead, so the reconnect machinery tries again.
    if target.role == Role::Controller && subscribed.is_empty() {
        let _ = peripheral.disconnect().await;
        anyhow::bail!("nothing could be subscribed ({notes:?})");
    }

    // A Zwift controller stays mute until it is greeted — a reconnect that skips
    // this looks exactly like a dead device.
    if target.role == Role::Controller && characteristics.iter().any(|c| c.uuid == uuids::VS_WRITE)
    {
        let kind = controller_kind(&peripheral).await;
        let label = kind
            .map(|kind| kind.label().to_string())
            .unwrap_or_else(|| target.id.clone());
        // Each kind wants its own trailer after `RideOn`; a bare six-byte frame
        // is what the Click v2 shells answered with silence.
        let greeting = zwift::start_command(kind);
        match with_busy_retry("greeting the controller", || {
            write_raw(&peripheral, uuids::VS_WRITE, &greeting)
        })
        .await
        {
            Ok(()) => notes.push(Event::Note(format!(
                "greeted {label} ({} bytes: RideOn + trailer)",
                greeting.len()
            ))),
            Err(err) => notes.push(Event::Error(err)),
        }
    }

    let info = read_session_info(
        &peripheral,
        &target.id,
        &characteristics,
        &subscribed,
        target.role,
    )
    .await;
    let member = Member {
        target: target.clone(),
        peripheral,
        subscribed,
        info,
        packets: 0,
        riding_packets: 0,
        down: 0,
        errors: 0,
        last_packet: tokio::time::Instant::now(),
        dead: false,
        reconnecting: false,
        retry_at: None,
        attempts: 0,
        write_faulted: false,
    };
    Ok((member, notes))
}

/// The controller model a peripheral advertises, from its manufacturer record —
/// the reconnect task has no device list to look it up in.
async fn controller_kind(peripheral: &Peripheral) -> Option<zwift::ControllerKind> {
    let props = peripheral.properties().await.ok().flatten()?;
    let (_, payload) = props
        .manufacturer_data
        .iter()
        .find(|(company, _)| **company == zwift::ZWIFT_COMPANY_ID)?;
    payload
        .first()
        .map(|byte| zwift::ControllerKind::from_manufacturer_byte(*byte))
}

/// Unsubscribe and disconnect every member, ignoring errors: the session is
/// ending anyway, and a failure here must not stop the terminal event.
async fn disconnect_all(members: &[Member]) {
    for member in members {
        let characteristics = member.peripheral.characteristics();
        for uuid in &member.subscribed {
            if let Some(characteristic) = characteristics.iter().find(|c| c.uuid == *uuid) {
                let _ = member.peripheral.unsubscribe(characteristic).await;
            }
        }
        let _ = member.peripheral.disconnect().await;
    }
}

/// Await the next notification from any device, or wait forever when there is no
/// stream at all: a `select!` branch over an empty `SelectAll` must not resolve,
/// or it spins a core.
async fn next_notification(
    streams: &mut Option<MergedNotifications>,
) -> (usize, ValueNotification) {
    match streams.as_mut() {
        Some(streams) => match streams.next().await {
            Some(item) => item,
            None => std::future::pending().await,
        },
        None => std::future::pending().await,
    }
}

/// Decode the notifications this app knows about; everything else stays raw.
fn decode(uuid: Uuid, value: &[u8], role: Role, id: &str) -> Option<Event> {
    match role {
        Role::Strap => {
            if uuid != uuids::HRS_MEASUREMENT {
                return None;
            }
            Some(match hrs::parse_heart_rate(value) {
                Ok(heart_rate) => Event::HeartRate(Box::new(heart_rate)),
                Err(err) => Event::Error(format!("heart rate: {err}")),
            })
        }
        Role::Controller => Some(Event::Controller {
            id: id.to_string(),
            message: zwift::parse_controller_message(value)?,
        }),
        Role::Trainer => match uuid {
            uuids::CPS_MEASUREMENT => Some(match cps::parse_cycling_power(value) {
                Ok(power) => Event::Power(Box::new(power)),
                Err(err) => Event::Error(format!("cycling power: {err}")),
            }),
            uuids::FTMS_INDOOR_BIKE_DATA => Some(match ftms::parse_indoor_bike_data(value) {
                Ok(data) => Event::Bike(Box::new(data)),
                Err(err) => Event::Error(format!("indoor bike data: {err}")),
            }),
            // The shifting channel's two answer streams. Both were arriving and being dropped
            // before this arm existed — which is exactly the shape of a rider's report that the
            // gears count but nothing changes at the trainer: no evidence either way.
            uuids::VS_INDICATE => Some(match zwift::parse_answer(value) {
                Some(answer) => Event::ShiftAnswer(Box::new(answer)),
                // Not a verdict this app knows: kept as a raw frame instead of dropped, because
                // "the trainer said something else" is a finding, not noise.
                None => Event::ShiftAsync(value.to_vec()),
            }),
            uuids::VS_NOTIFY => Some(Event::ShiftAsync(value.to_vec())),
            _ => None,
        },
    }
}

/// Read what a device says about itself. The standard Device Information and the
/// battery are read for every role; the fitness-machine and cycling-power values
/// only exist on the trainer.
async fn read_session_info(
    peripheral: &Peripheral,
    id: &str,
    characteristics: &BTreeSet<Characteristic>,
    subscribed: &[Uuid],
    role: Role,
) -> SessionInfo {
    let name = peripheral
        .properties()
        .await
        .ok()
        .flatten()
        .and_then(|p| p.local_name)
        .unwrap_or_else(|| id.to_string());

    let mut info = SessionInfo {
        id: id.to_string(),
        name,
        // `mtu()` is synchronous and BlueZ reports the default (23) when no
        // larger one was negotiated — the UI has to label that honestly.
        mtu: Some(peripheral.mtu()),
        rssi: peripheral.read_rssi().await.ok(),
        subscribed: subscribed.iter().map(short_uuid).collect(),
        characteristic_uuids: characteristics
            .iter()
            .map(|c| short_uuid(&c.uuid))
            .collect(),
        ..Default::default()
    };

    for characteristic in characteristics {
        if !characteristic.properties.contains(CharPropFlags::READ) {
            continue;
        }
        let Ok(value) = peripheral.read(characteristic).await else {
            continue;
        };
        match characteristic.uuid {
            uuids::DIS_MANUFACTURER => info.manufacturer = as_text(&value),
            uuids::DIS_SERIAL_NUMBER => info.serial = as_text(&value),
            uuids::DIS_HARDWARE_REVISION => info.hardware_revision = as_text(&value),
            uuids::DIS_FIRMWARE_REVISION => info.firmware_revision = as_text(&value),
            uuids::BATTERY_LEVEL => {
                if let Some(level) = value.first() {
                    info.battery_percent = hrs::battery_percent(*level);
                }
            }
            _ if role != Role::Trainer => {}
            uuids::USER_DATA_WEIGHT => {
                if value.len() >= 2 {
                    info.weight_kg = Some(u16::from_le_bytes([value[0], value[1]]) as f64 * 0.005);
                }
            }
            uuids::FTMS_FEATURE => info.feature = FitnessMachineFeature::parse(&value).ok(),
            uuids::FTMS_SUPPORTED_RESISTANCE_RANGE => {
                info.resistance_range = SupportedRange::parse(&value).ok()
            }
            uuids::FTMS_SUPPORTED_POWER_RANGE => {
                info.power_range = SupportedRange::parse(&value).ok()
            }
            uuids::CPS_FEATURE if value.len() >= 4 => {
                info.cycling_power_feature =
                    Some(u32::from_le_bytes([value[0], value[1], value[2], value[3]]));
            }
            _ => {}
        }
    }
    info
}

async fn write_raw(peripheral: &Peripheral, uuid: Uuid, value: &[u8]) -> anyhow::Result<()> {
    let characteristic = peripheral
        .characteristics()
        .into_iter()
        .find(|c| c.uuid == uuid)
        .ok_or_else(|| anyhow::anyhow!("characteristic not present on this device"))?;
    let write_type = if characteristic
        .properties
        .contains(CharPropFlags::WRITE_WITHOUT_RESPONSE)
    {
        WriteType::WithoutResponse
    } else {
        WriteType::WithResponse
    };
    peripheral.write(&characteristic, value, write_type).await?;
    Ok(())
}

fn as_text(value: &[u8]) -> Option<String> {
    let text: String = value
        .iter()
        .filter(|b| b.is_ascii_graphic() || **b == b' ')
        .map(|b| *b as char)
        .collect();
    let trimmed = text.trim().to_string();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// `00001826-0000-1000-8000-00805f9b34fb` -> `0x1826`, everything else as-is.
/// The short form of a UUID, as the device list and the records print it: 16-bit Bluetooth UUIDs as
/// `0x1826` (upper case), everything else in full.
///
/// **One owner** — the fan's own worker used to carry a copy of this that lower-cased the hex, and the two
/// spellings met in a lookup key: the app then read the fan's advertisement perfectly and still decided it
/// was a device it could not drive. A second copy of a naming rule is a second naming rule.
pub(crate) fn short_uuid(uuid: &Uuid) -> String {
    let text = uuid.to_string();
    let short = text
        .strip_suffix("-0000-1000-8000-00805f9b34fb")
        .and_then(|short| short.strip_prefix("0000"))
        .map(|hex| format!("0x{}", hex.to_uppercase()));
    short.unwrap_or(text)
}

/// Turn the config's `[ble]` section into a worker config.
pub fn ble_config(config: &crate::config::Config) -> BleConfig {
    BleConfig {
        name_match: config.trainer.name_match.clone(),
        adapter_match: config.ble.adapter_match.clone(),
        scan_timeout: Duration::from_secs(config.ble.scan_timeout_secs),
        connect_timeout: Duration::from_secs(config.ble.connect_timeout_secs),
        data_timeout: Duration::from_secs(config.ble.data_timeout_secs),
        reconnect_peers: config.ble.reconnect_peers,
    }
}

/// What the radio answers when it has no address to give.
///
/// CoreBluetooth never hands one out: btleplug's macOS backend answers `BDAddr::default()` for
/// **every** peripheral, which reads exactly like this. Taken at face value it made every device the
/// same device.
pub const NO_ADDRESS: &str = "00:00:00:00:00:00";

/// The identity a device is listed, assigned and looked up under.
///
/// On Linux that is the adapter's own address — what a rider recognises, what `[devices.roles]`
/// holds and what BlueZ needs to reach a device without searching for it. Where the platform has
/// none ([`NO_ADDRESS`]), the peripheral's id stands in: it is unique there (a CB UUID, stable for
/// the same Mac and the same device), while the address is the same zeroes for everything. Without
/// this the settings page's list collapsed to a single row — the list is keyed by address, so every
/// device that showed up *replaced* the last one instead of standing beside it — and an assignment
/// matched whichever device came first.
pub fn device_identity(id: &str, address: &str) -> String {
    let address = address.trim();
    if address == NO_ADDRESS {
        id.to_string()
    } else {
        address.to_string()
    }
}

/// Everything a device tells the world during a scan.
///
/// Shared by the session's worker and the settings page's own short-lived scan (`crate::ble::scan`):
/// the two are allowed to differ in *why* they scan, never in what a row of the list says.
pub(crate) async fn describe(key: &str, peripheral: &Peripheral) -> Option<DeviceInfo> {
    let props = peripheral.properties().await.ok().flatten()?;
    Some(DeviceInfo {
        id: key.to_string(),
        name: props.local_name.clone().unwrap_or_else(|| key.to_string()),
        address: device_identity(key, &props.address.to_string()),
        rssi: props.rssi,
        advertises_ftms: props.services.contains(&uuids::FTMS_SERVICE),
        advertises_wahoo: props.services.contains(&uuids::WAHOO_TRAINER_SERVICE),
        advertises_hrs: props.services.contains(&uuids::HRS_SERVICE),
        services: props.services.iter().map(short_uuid).collect(),
        manufacturer_data: props
            .manufacturer_data
            .iter()
            .map(|(company, payload)| (*company, payload.clone()))
            .collect(),
        service_data: props
            .service_data
            .iter()
            .map(|(uuid, payload)| (short_uuid(uuid), payload.clone()))
            .collect(),
    })
}

/// The first device whose name contains `name_match` (case-insensitive), else
/// the first that advertises FTMS when no match is configured.
pub fn pick_trainer(devices: &[DeviceInfo], name_match: &str) -> Option<DeviceInfo> {
    let needle = name_match.trim().to_lowercase();
    if !needle.is_empty()
        && let Some(found) = devices
            .iter()
            .find(|device| device.name.to_lowercase().contains(&needle))
    {
        return Some(found.clone());
    }
    devices
        .iter()
        .find(|device| device.advertises_ftms)
        .cloned()
}

/// The first device that advertises the Heart Rate service, honouring an
/// optional name match.
pub fn pick_strap(devices: &[DeviceInfo], name_match: &str) -> Option<DeviceInfo> {
    let needle = name_match.trim().to_lowercase();
    devices
        .iter()
        .find(|device| {
            device.advertises_hrs
                && (needle.is_empty() || device.name.to_lowercase().contains(&needle))
        })
        .cloned()
}

/// Every Zwift controller in the scan (each Click shell is its own device).
pub fn pick_controllers(devices: &[DeviceInfo], trainer_id: &str) -> Vec<DeviceInfo> {
    devices
        .iter()
        .filter(|device| device.id != trainer_id && device.zwift_controller().is_some())
        .cloned()
        .collect()
}

/// The controllers to connect, honouring [`crate::config::PuckMode`].
///
/// A Click v2 pair reports through **one** shell per session and only for that
/// shell's own buttons, so which shells are taken decides which paddle works
/// (measured 2026-10-14). The left shell goes first when both are taken: the
/// reference sketch connects "the LEFT first + handshake (a signal to the
/// right), then the right".
pub fn pick_shifter(
    controllers: Vec<DeviceInfo>,
    mode: crate::config::PuckMode,
) -> Vec<DeviceInfo> {
    use crate::config::PuckMode;
    let mut ordered = controllers;
    ordered.sort_by_key(|device| match device.zwift_controller() {
        Some(zwift::ControllerKind::ClickV2Left) => 0,
        Some(zwift::ControllerKind::ClickV2Right) => 2,
        _ => 1,
    });
    let wanted = match mode {
        PuckMode::Both => return ordered,
        PuckMode::Left => zwift::ControllerKind::ClickV2Left,
        PuckMode::Right => zwift::ControllerKind::ClickV2Right,
    };
    // Keep the wanted shell when it is there; otherwise keep the single one that
    // was found, so a lone shell of the other side is still usable.
    match ordered
        .iter()
        .position(|device| device.zwift_controller() == Some(wanted))
    {
        Some(index) => vec![ordered.swap_remove(index)],
        None if ordered.len() > 1 => {
            ordered.truncate(1);
            ordered
        }
        None => ordered,
    }
}

/// The address the config assigns to a role, if it assigns one.
///
/// One place for the rule, because two readers disagreeing about an empty string is exactly how a
/// "find it by name" turns into "look for a device with no address".
pub fn assigned_address(roles: &crate::config::Roles, role: Role) -> Option<String> {
    roles
        .get(role.as_str())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        // [`NO_ADDRESS`] is not an address any device can have: it is what the settings page wrote on
        // a platform that hands none out (macOS) before the identity fix. An assignment that can never
        // match is worse than none — it keeps the role empty for good while the page says it is
        // assigned — so it reads as "nothing assigned" and the name search takes over again.
        .filter(|value| value != NO_ADDRESS)
}

/// Which device fills a role in a scan.
///
/// `search_by_name` is the search this role used before there was an assignment. An assignment
/// **replaces** it and never falls back to it: connecting *a* trainer while the rider is waiting for the
/// one he named is worse than waiting, and it is the fault this rule exists to prevent.
pub fn pick_role(
    devices: &[DeviceInfo],
    roles: &crate::config::Roles,
    role: Role,
    search_by_name: impl FnOnce() -> Option<DeviceInfo>,
) -> Option<DeviceInfo> {
    match assigned_address(roles, role) {
        Some(address) => pick_assigned(devices, &address),
        None => search_by_name(),
    }
}

/// The device that was assigned to a role, by address.
///
/// Case-insensitive, because a rider types or copies the address and nobody remembers which letters
/// were capital: the address is one value wearing whatever case it was written in.
pub fn pick_assigned(devices: &[DeviceInfo], address: &str) -> Option<DeviceInfo> {
    let wanted = address.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    devices
        .iter()
        .find(|device| device.address.to_lowercase() == wanted)
        .cloned()
}

/// A readable name for a Zwift controller.
pub fn controller_label(device: &DeviceInfo) -> String {
    device
        .zwift_controller()
        .map(|kind| kind.label().to_string())
        .unwrap_or_else(|| device.name.clone())
}

/// A readable name for a device id in the cached scan — with two Click shells
/// in one session, "which shell" is what a log line has to say, and the raw id
/// (`hci0/dev_…`) says it to nobody.
pub fn device_label(devices: &[DeviceInfo], id: &str) -> String {
    devices
        .iter()
        .find(|device| device.id == id)
        .map(controller_label)
        .unwrap_or_else(|| id.to_string())
}

/// The shifting view of a Zwift controller.
///
/// The name is all it carries: since a press is an edge and the direction comes
/// from the button bit, the shell's side decides nothing.
pub fn shift_controller(device: &DeviceInfo) -> shift::Controller {
    let kind = device.zwift_controller();
    shift::Controller {
        id: device.id.clone(),
        label: kind
            .map(|kind| kind.label().to_string())
            .unwrap_or_else(|| device.name.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The trainer's own answer on the shifting channel used to be **arriving and being dropped**:
    /// `decode` knew the two telemetry characteristics and nothing else, so a gear change could
    /// not be confirmed on any channel — which is precisely the shape of "the gears count, the
    /// resistance never changes". One frame per case is pinned here.
    #[test]
    fn the_shifting_channels_own_frames_are_decoded_not_dropped() {
        let answer = decode(
            uuids::VS_INDICATE,
            &[0x3E, 0x08, 0x00, 0x10, 0x01],
            Role::Trainer,
            "hci0/dev_x",
        );
        match answer {
            Some(Event::ShiftAnswer(answer)) => {
                assert!(
                    answer.accepted(),
                    "result 0 is the trainer taking the change"
                );
            }
            other => panic!("the trainer's verdict has to be decoded: {other:?}"),
        }

        // A frame on the same characteristic that this app cannot read yet stays visible as a raw
        // frame: "the trainer said something unexpected" is a finding, not noise.
        assert!(matches!(
            decode(uuids::VS_INDICATE, &[0x99, 0x01], Role::Trainer, "id"),
            Some(Event::ShiftAsync(_))
        ));
        assert!(matches!(
            decode(
                uuids::VS_NOTIFY,
                &[0x03, 0x08, 0xC8, 0x01],
                Role::Trainer,
                "id"
            ),
            Some(Event::ShiftAsync(_))
        ));
    }

    /// BlueZ's answer when it is already connecting to the device itself is a
    /// message, not a typed error, so the match is on text — and on the text it
    /// really gave at the handlebar (2026-10-19: "controller
    /// hci0/dev_…: connect failed: In Progress", with the shell then gone from
    /// the scan). Everything that is *not* that answer must stay a real failure,
    /// or a dead device would be retried forever.
    #[test]
    fn an_in_progress_connect_is_worth_another_try() {
        assert!(connecting_elsewhere("In Progress"));
        assert!(connecting_elsewhere("org.bluez.Error.InProgress"));
        assert!(connecting_elsewhere("Already Connected"));
        assert!(!connecting_elsewhere("Timed out after 20s"));
        assert!(!connecting_elsewhere("Device not found"));
        assert!(!connecting_elsewhere(""));
    }

    /// A GATT operation right after a connect hits the same "not now" answers as
    /// the connect itself: on a Click v2 reconnect, seven characteristics and the
    /// greeting came back like this and worked moments later. Retrying is the
    /// difference between a shell that is back and one that is subscribed to
    /// nothing.
    #[test]
    fn a_gatt_call_that_bluez_is_not_ready_for_is_retried() {
        assert!(bluez_busy("In Progress"));
        assert!(bluez_busy("Not connected"));
        assert!(bluez_busy("Device not connected"));
        // A real failure stays a failure.
        assert!(!bluez_busy("Timed out after 20s"));
        assert!(!bluez_busy("No such characteristic"));
        assert!(!bluez_busy(""));
    }

    /// A Click v2 shell with the manufacturer byte that names its kind.
    fn puck(id: &str, kind: u8) -> DeviceInfo {
        DeviceInfo {
            id: id.to_string(),
            // A made-up address: these fixtures are about which shell a frame came from, and the
            // address only has to exist for the type's sake.
            address: format!("0A:0B:0C:0D:0E:{}", id.len()),
            name: "Zwift Click".into(),
            rssi: None,
            services: Vec::new(),
            advertises_ftms: false,
            advertises_wahoo: false,
            advertises_hrs: false,
            manufacturer_data: vec![(zwift::ZWIFT_COMPANY_ID, vec![kind])],
            service_data: Vec::new(),
        }
    }

    /// Which shells are taken decides which paddle works, so the choice is
    /// pinned here: right alone is the reliable configuration, the left goes
    /// first when both are taken, and a lone shell of the other side is still
    /// usable rather than dropped.
    #[test]
    fn the_puck_mode_decides_which_shells_are_connected() {
        use crate::config::PuckMode;
        let right = puck("right", 0x0A);
        let left = puck("left", 0x0B);
        let ids = |devices: Vec<DeviceInfo>| {
            devices
                .iter()
                .map(|device| device.id.clone())
                .collect::<Vec<_>>()
        };

        // The default: exactly the right shell, whatever the scan order was.
        assert_eq!(
            ids(pick_shifter(
                vec![right.clone(), left.clone()],
                PuckMode::Right
            )),
            vec!["right"]
        );
        assert_eq!(
            ids(pick_shifter(
                vec![left.clone(), right.clone()],
                PuckMode::Right
            )),
            vec!["right"]
        );
        // The left on request, the left first when both are asked for.
        assert_eq!(
            ids(pick_shifter(
                vec![right.clone(), left.clone()],
                PuckMode::Left
            )),
            vec!["left"]
        );
        assert_eq!(
            ids(pick_shifter(
                vec![right.clone(), left.clone()],
                PuckMode::Both
            )),
            vec!["left", "right"]
        );
        // A lone shell is taken as it is, even when the other side was asked for.
        assert_eq!(ids(pick_shifter(vec![left], PuckMode::Right)), vec!["left"]);
        assert_eq!(
            ids(pick_shifter(vec![right], PuckMode::Left)),
            vec!["right"]
        );
    }

    #[test]
    fn short_uuids_are_rendered_as_16_bit() {
        assert_eq!(short_uuid(&uuids::FTMS_SERVICE), "0x1826");
        assert_eq!(
            short_uuid(&uuids::VS_WRITE),
            "00000003-19ca-4651-86e5-fa29dcdd09d1"
        );
    }

    #[test]
    fn ascii_text_ignores_trailing_zeroes() {
        assert_eq!(as_text(b"3.0.23\0"), Some("3.0.23".into()));
        assert_eq!(as_text(&[0, 0]), None);
    }

    /// The rule that cost a session today: silence kills the trainer, and only
    /// the trainer — a Click sends nothing at all while it is idle.
    #[test]
    fn silence_only_kills_a_trainer() {
        let timeout = Duration::from_secs(10);
        let silent = Duration::from_secs(30);
        assert_eq!(
            member_death(Role::Trainer, 0, 0, silent, timeout, true, true),
            Some("no data")
        );
        assert_eq!(
            member_death(Role::Controller, 0, 0, silent, timeout, true, true),
            None
        );
        assert_eq!(
            member_death(Role::Strap, 0, 0, silent, timeout, true, true),
            None
        );
        // A session that never saw a packet is not a data fault yet.
        assert_eq!(
            member_death(Role::Trainer, 0, 0, silent, timeout, false, true),
            None
        );
        // A brief gap is not silence.
        assert_eq!(
            member_death(
                Role::Trainer,
                0,
                0,
                Duration::from_secs(3),
                timeout,
                true,
                true
            ),
            None
        );
    }

    /// And silence is only a fault *while a ride is being ridden*: a trainer with nobody on the bike goes
    /// quiet on its own, and a rider standing on the start screen after `READY - GO!` must keep his
    /// connection. The link itself is still watched — that is the `down`/`errors` part of the rule.
    #[test]
    fn a_trainer_may_be_quiet_while_nobody_is_riding() {
        let timeout = Duration::from_secs(10);
        let silent = Duration::from_secs(300);
        assert_eq!(
            member_death(Role::Trainer, 0, 0, silent, timeout, true, false),
            None,
            "waiting on the start screen is not a fault"
        );
        assert_eq!(
            member_death(Role::Trainer, 0, 0, silent, timeout, true, true),
            Some("no data"),
            "the same silence mid-ride is"
        );
        // And a ride that has just begun against a trainer which is still asleep: it has not said anything
        // *this* ride, so it cannot be called silent — the rider is getting on the bike, and pedalling wakes
        // the trainer. Only a device this ride has heard from can go quiet.
        assert_eq!(
            member_death(Role::Trainer, 0, 0, silent, timeout, false, true),
            None,
            "no packet yet in this ride is not the same as gone quiet"
        );

        // A link that really went is reported whether or not anybody is riding.
        assert_eq!(
            member_death(Role::Trainer, 2, 0, silent, timeout, true, false),
            Some("link dropped")
        );
        assert_eq!(
            member_death(Role::Trainer, 0, 3, silent, timeout, true, false),
            Some("link lost")
        );
    }

    #[test]
    fn link_loss_is_debounced() {
        let timeout = Duration::from_secs(10);
        let fresh = Duration::from_secs(1);
        assert_eq!(
            member_death(Role::Trainer, 1, 0, fresh, timeout, true, true),
            None
        );
        assert_eq!(
            member_death(Role::Trainer, 2, 0, fresh, timeout, true, true),
            Some("link dropped")
        );
        assert_eq!(
            member_death(Role::Strap, 0, 2, fresh, timeout, true, true),
            None
        );
        assert_eq!(
            member_death(Role::Strap, 0, 3, fresh, timeout, true, true),
            Some("link lost")
        );
    }

    /// A reconnect must back off: the first attempt starts at once (the death
    /// tick sets no `retry_at`), the rest wait, and the gap stops growing.
    #[test]
    fn reconnect_backoff_grows_and_is_capped() {
        assert_eq!(reconnect_delay(1), Duration::from_secs(5));
        assert_eq!(reconnect_delay(2), Duration::from_secs(10));
        assert_eq!(reconnect_delay(3), Duration::from_secs(20));
        assert_eq!(reconnect_delay(4), Duration::from_secs(30));
        assert_eq!(reconnect_delay(9), RECONNECT_MAX_DELAY);
        // A strap out of range for an hour keeps being retried, at the cap.
        assert_eq!(reconnect_delay(1000), RECONNECT_MAX_DELAY);
    }

    /// The peer reason is bare: the app prefixes role and name itself, and a
    /// reason that already carried them showed up twice in the log.
    #[test]
    fn a_peer_lost_reason_carries_no_role_or_name() {
        let why = "link dropped";
        let packets = 215u64;
        let reason = format!("{why} after {packets} packets");
        assert_eq!(reason, "link dropped after 215 packets");
        assert!(!reason.contains("strap"));
        assert!(!reason.contains("H6M"));
    }

    /// The silence rule still holds for the trainer **while a ride is being ridden** — the case that ended
    /// a session when the rider left the room in the middle of one.
    #[test]
    fn a_trainer_that_goes_quiet_ends_the_ride() {
        assert!(Role::Trainer.silence_is_fatal());
        let (silent, timeout) = (Duration::from_secs(30), Duration::from_secs(10));
        assert_eq!(
            member_death(Role::Trainer, 0, 0, silent, timeout, true, true),
            Some("no data")
        );
        assert_eq!(
            member_death(Role::Trainer, 0, 0, silent, timeout, true, false),
            None,
            "but standing on the start screen is not a ride"
        );
    }

    #[test]
    fn roles_are_named_for_the_log() {
        assert_eq!(Role::from_str_lossy("Strap"), Role::Strap);
        assert_eq!(Role::from_str_lossy("click"), Role::Controller);
        assert_eq!(Role::from_str_lossy(""), Role::Trainer);
        assert_eq!(Role::Trainer.as_str(), "trainer");
        assert!(Role::Trainer.silence_is_fatal());
        assert!(!Role::Controller.silence_is_fatal());
    }

    /// A peripheral a scan or a session handed in: a name, an address, and whether it offers FTMS.
    fn seen(name: &str, address: &str, ftms: bool) -> DeviceInfo {
        DeviceInfo {
            id: format!("hci0/dev_{}", address.replace(':', "_")),
            name: name.to_string(),
            address: address.to_string(),
            advertises_ftms: ftms,
            ..Default::default()
        }
    }

    /// macOS hands out no address at all: btleplug answers `00:00:00:00:00:00` for every peripheral.
    /// Read as an address, every device became the same device — the settings list is keyed by it, so
    /// each device that showed up *replaced* the row before it (the list never grew past one row, and
    /// the device a rider wanted to assign was gone by the time he clicked), and an assignment matched
    /// whichever device came first. The id is unique there, so it is the identity.
    #[test]
    fn a_device_the_radio_gives_no_address_for_is_its_id() {
        assert_eq!(
            device_identity("hci0/dev_C8_47_8C_12_34_56", "C8:47:8C:12:34:56"),
            "C8:47:8C:12:34:56",
            "an address that is there is the identity"
        );
        assert_eq!(
            device_identity("1E4F5A23-9C1B-4F2E-8D3A-6B7C8D9E0F11", NO_ADDRESS),
            "1E4F5A23-9C1B-4F2E-8D3A-6B7C8D9E0F11",
            "and where there is none, the id is"
        );
        // The ids have to be distinct here, so the helper is not the right fixture: on a Mac it is a
        // UUID per peripheral. Two devices sharing an id would be one device, zero address or not.
        let one = DeviceInfo {
            id: "1E4F5A23-9C1B-4F2E-8D3A-6B7C8D9E0F11".to_string(),
            name: "KICKR CORE 4711".to_string(),
            address: NO_ADDRESS.to_string(),
            advertises_ftms: true,
            ..Default::default()
        };
        let other = DeviceInfo {
            id: "2A7B6C44-8D2E-4A1F-9B5C-3D4E5F6A7B8C".to_string(),
            name: "Polar H10".to_string(),
            address: NO_ADDRESS.to_string(),
            advertises_ftms: false,
            ..Default::default()
        };
        assert_ne!(
            device_identity(&one.id, &one.address),
            device_identity(&other.id, &other.address),
            "two devices that both report no address are still two devices"
        );
    }

    /// An assignment the buggy page wrote on a Mac — the all-zero address, which no device can ever
    /// have — is not an assignment: left standing it keeps the role empty for good (the app waits for
    /// a trainer that cannot exist), while read as "nothing assigned" the name search takes over again.
    #[test]
    fn an_assignment_that_names_no_address_is_not_an_assignment() {
        let mut roles = crate::config::Roles::new();
        roles.insert("trainer".to_string(), NO_ADDRESS.to_string());
        assert_eq!(assigned_address(&roles, Role::Trainer), None);
        let devices = vec![seen("KICKR CORE 4711", "C8:47:8C:12:34:56", true)];
        assert_eq!(
            pick_role(&devices, &roles, Role::Trainer, || pick_trainer(
                &devices, ""
            ))
            .map(|device| device.name),
            Some("KICKR CORE 4711".to_string()),
            "the name search decides again"
        );
    }

    /// An assigned device **is** the device for that role — and the name search is what it replaces, not
    /// something to fall back to: connecting another trainer while the rider waits for the one he named
    /// is the fault this rule exists to prevent.
    #[test]
    fn an_assigned_device_replaces_the_name_search_and_is_never_fallen_back_from() {
        let kickr = seen("KICKR CORE 4711", "C8:47:8C:12:34:56", true);
        let snap = seen("KICKR SNAP 1234", "AA:BB:CC:DD:EE:FF", true);
        let both = vec![kickr.clone(), snap.clone()];
        let mut roles = crate::config::Roles::new();

        // Nothing assigned: the name search decides, exactly as it did before there was a list.
        let by_name = pick_role(&both, &roles, Role::Trainer, || pick_trainer(&both, "CORE"));
        assert_eq!(by_name.map(|device| device.name), Some(kickr.name.clone()));

        // Assigned. The address is compared without regard to how it was written — nobody remembers
        // which letters were capitals.
        roles.insert("trainer".to_string(), "c8:47:8c:12:34:56".to_string());
        let assigned = pick_role(&both, &roles, Role::Trainer, || None);
        assert_eq!(assigned.map(|device| device.name), Some(kickr.name.clone()));

        // The assigned trainer is switched off. The role stays **empty**, even though a name search
        // would have found another trainer in the same scan.
        let asleep = pick_role(std::slice::from_ref(&snap), &roles, Role::Trainer, || {
            Some(snap.clone())
        });
        assert_eq!(asleep, None, "waiting is the answer, not the other trainer");

        // A role nothing is assigned to keeps its own search, and a blank line is not an assignment.
        assert_eq!(pick_role(&both, &roles, Role::Strap, || None), None);
        assert_eq!(assigned_address(&roles, Role::Strap), None);
        roles.insert("strap".to_string(), "   ".to_string());
        assert_eq!(assigned_address(&roles, Role::Strap), None);
        assert_eq!(
            assigned_address(&roles, Role::Trainer).as_deref(),
            Some("c8:47:8c:12:34:56")
        );
    }
}
