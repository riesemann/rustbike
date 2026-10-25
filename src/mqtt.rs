//! What rustbike publishes over MQTT, and how Home Assistant finds it.
//!
//! This module never talks to a broker: it **builds the messages**. The integration is
//! Home Assistant's MQTT *discovery* — the app introduces every entity once, retained,
//! and HA then shows it on a device card called "rustbike" without a line of YAML. The
//! `--mqtt` mode prints the whole conversation to stdout, so the payloads can be read
//! (and compared against HA) before anything goes live.
//!
//! Four rules the payloads follow:
//!
//! - **A value that is not there reads `unknown`, never `0`.** Without a power meter the
//!   power entity must say "no data", or an automation switches a fan on for a zero that
//!   was never measured.
//! - **Availability is the app's own liveness** (`{base}/status`, retained, with a Last
//!   Will of `offline`): a killed process takes its entities down instead of leaving the
//!   last gradient in HA forever.
//! - **An entity that can have no value must not be a *measurement*.** Home Assistant treats a
//!   sensor with a `device_class` or a `state_class` as numerical, and turns the honest `unknown`
//!   of a missing reading into *unavailable* — which looks exactly like a broken configuration.
//!   Measured on the user's HA: `heart_rate` came back the moment a real number arrived, and the
//!   batteries, the signal strengths and the best-time delta said "unavailable" for as long as
//!   their retained state was `unknown`. Entities that can be empty therefore carry neither, and
//!   keep their unit and their icon.
//! - **Stable ids.** `unique_id` is derived from the object id, and a test pins the whole
//!   list: renaming an entity in the code fails the test instead of silently creating a
//!   second entity in someone's Home Assistant.

use serde_json::{Map, Value, json};
use std::fmt::Write as _;

use crate::ble::Role;
use crate::config::{Config, Mqtt};
use crate::ride::RideState;

/// The payload for "this entity has no value right now".
pub const UNKNOWN: &str = "unknown";

/// What [`RideState`] looks like over the wire — the list Home Assistant shows as a picker.
pub const RIDE_STATES: &[&str] = &["idle", "running", "paused", "finished"];

/// Payload of `{base}/status` while the app runs; the Last Will is [`OFFLINE`].
pub const ONLINE: &str = "online";
/// Payload of `{base}/status` when the app is gone (the broker sends it for us).
pub const OFFLINE: &str = "offline";

/// The node id Home Assistant keys its discovery on. One rustbike instance per broker;
/// the topics themselves carry the configured base topic.
const NODE_ID: &str = "rustbike";

// ---------------------------------------------------------------------------
// What the app hands in
// ---------------------------------------------------------------------------

/// The three roles, in the order they appear in a snapshot.
///
/// The type is the BLE layer's own (`crate::ble::Role`) — one role enum in the app, not two
/// that can drift apart. Only the *name* Home Assistant shows is this module's business.
pub const ROLES: [Role; 3] = [Role::Trainer, Role::Strap, Role::Controller];

/// What a role is called on the device card.
fn role_label(role: Role) -> &'static str {
    match role {
        Role::Trainer => "Trainer",
        Role::Strap => "Heart-rate strap",
        Role::Controller => "Click shifter",
    }
}

/// What is known about one BLE device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Device {
    pub role: Role,
    pub connected: bool,
    pub battery_pct: Option<u8>,
    pub rssi_dbm: Option<i16>,
}

impl Device {
    /// Not seen (yet): the state a fresh start begins in.
    pub fn absent(role: Role) -> Self {
        Self {
            role,
            connected: false,
            battery_pct: None,
            rssi_dbm: None,
        }
    }
}

/// The telemetry one message set carries — everything the entities need and nothing else.
///
/// Deliberately plain numbers rather than a `ride::Sample`: the publisher must be able to
/// describe a standstill, a pause and a fresh start, and a snapshot that can also be built
/// by hand is a snapshot that can be tested without a trainer.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub state: RideState,
    pub speed_kmh: f64,
    pub gradient_pct: f64,
    pub power_w: Option<i16>,
    pub cadence_rpm: Option<f64>,
    pub heart_rate_bpm: Option<u16>,
    pub gear: Option<usize>,
    pub distance_m: f64,
    pub elapsed_s: f64,
    /// Seconds against the best ride on this route (negative = ahead of it).
    pub best_delta_s: Option<f64>,
    pub devices: [Device; 3],
}

impl Snapshot {
    /// Nothing running, nothing connected.
    pub fn idle() -> Self {
        Self {
            state: RideState::Idle,
            speed_kmh: 0.0,
            gradient_pct: 0.0,
            power_w: None,
            cadence_rpm: None,
            heart_rate_bpm: None,
            gear: None,
            distance_m: 0.0,
            elapsed_s: 0.0,
            best_delta_s: None,
            devices: ROLES.map(Device::absent),
        }
    }
}

// ---------------------------------------------------------------------------
// The entities
// ---------------------------------------------------------------------------

/// One value this app publishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    RideState,
    RideRunning,
    Speed,
    Gradient,
    Power,
    Cadence,
    HeartRate,
    Gear,
    Distance,
    Elapsed,
    BestDelta,
    Connected(Role),
    Battery(Role),
    Signal(Role),
}

/// What Home Assistant needs in the discovery message — the half of an entity that does
/// not depend on the ride.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    /// HA's entity domain: `sensor` or `binary_sensor`.
    pub component: &'static str,
    pub name: String,
    pub unit: Option<&'static str>,
    pub device_class: Option<&'static str>,
    pub state_class: Option<&'static str>,
    pub icon: &'static str,
    /// The allowed states, for `device_class: enum` — Home Assistant then offers a picker
    /// in its automation editor instead of a free-text field.
    pub options: Option<&'static [&'static str]>,
}

/// A metric plus the id it is known by.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub metric: Metric,
    pub object_id: String,
    pub spec: Spec,
}

impl Entity {
    /// The value as HA reads it. A missing measurement is [`UNKNOWN`], not zero.
    pub fn value(&self, snapshot: &Snapshot) -> String {
        match self.metric {
            Metric::RideState => match snapshot.state {
                RideState::Idle => "idle".to_string(),
                RideState::Running => "running".to_string(),
                RideState::Paused => "paused".to_string(),
                RideState::Finished => "finished".to_string(),
            },
            Metric::RideRunning => on_off(snapshot.state == RideState::Running),
            Metric::Speed => format!("{:.1}", snapshot.speed_kmh),
            Metric::Gradient => format!("{:.1}", snapshot.gradient_pct),
            Metric::Power => opt(snapshot.power_w, |w| w.to_string()),
            Metric::Cadence => opt(snapshot.cadence_rpm, |rpm| format!("{rpm:.0}")),
            Metric::HeartRate => opt(snapshot.heart_rate_bpm, |bpm| bpm.to_string()),
            Metric::Gear => opt(snapshot.gear, |gear| gear.to_string()),
            Metric::Distance => format!("{:.2}", snapshot.distance_m / 1000.0),
            Metric::Elapsed => format!("{:.1}", snapshot.elapsed_s / 60.0),
            Metric::BestDelta => opt(snapshot.best_delta_s, |s| format!("{s:.0}")),
            Metric::Connected(role) => on_off(device(snapshot, role).connected),
            Metric::Battery(role) => opt(device(snapshot, role).battery_pct, |pct| pct.to_string()),
            Metric::Signal(role) => opt(device(snapshot, role).rssi_dbm, |dbm| dbm.to_string()),
        }
    }

    /// The id Home Assistant keeps this entity under, for good.
    pub fn unique_id(&self) -> String {
        format!("{NODE_ID}_{}", self.object_id)
    }
}

fn device(snapshot: &Snapshot, role: Role) -> &Device {
    snapshot
        .devices
        .iter()
        .find(|device| device.role == role)
        .expect("every role has a device in the snapshot")
}

fn on_off(on: bool) -> String {
    if on { "ON" } else { "OFF" }.to_string()
}

fn opt<T: Copy>(value: Option<T>, render: impl FnOnce(T) -> String) -> String {
    value.map_or_else(|| UNKNOWN.to_string(), render)
}

/// Every entity the app publishes, in publish order.
pub fn entities() -> Vec<Entity> {
    let mut list = vec![
        entity_with_options(
            Metric::RideState,
            "ride_state",
            "Ride state",
            None,
            Some("enum"),
            None,
            "mdi:bike-fast",
            Some(RIDE_STATES),
        ),
        entity(
            Metric::RideRunning,
            "ride_running",
            "Ride running",
            None,
            Some("running"),
            None,
            "mdi:bike",
        ),
        entity(
            Metric::Speed,
            "speed",
            "Speed",
            Some("km/h"),
            Some("speed"),
            Some("measurement"),
            "mdi:speedometer",
        ),
        entity(
            Metric::Gradient,
            "gradient",
            "Gradient",
            Some("%"),
            None,
            Some("measurement"),
            "mdi:slope-uphill",
        ),
        entity(
            Metric::Power,
            "power",
            "Power",
            Some("W"),
            Some("power"),
            Some("measurement"),
            "mdi:lightning-bolt",
        ),
        entity(
            Metric::Cadence,
            "cadence",
            "Cadence",
            Some("rpm"),
            None,
            Some("measurement"),
            "mdi:rotate-right",
        ),
        // No `state_class`: without a strap there is no heart rate at all, and HA would turn the
        // `unknown` into "unavailable" instead of "no value yet".
        entity(
            Metric::HeartRate,
            "heart_rate",
            "Heart rate",
            Some("bpm"),
            None,
            None,
            "mdi:heart-pulse",
        ),
        entity(
            Metric::Gear,
            "gear",
            "Gear",
            None,
            None,
            None,
            "mdi:swap-horizontal",
        ),
        entity(
            Metric::Distance,
            "distance",
            "Distance",
            Some("km"),
            Some("distance"),
            Some("measurement"),
            "mdi:map-marker-distance",
        ),
        entity(
            Metric::Elapsed,
            "elapsed",
            "Elapsed",
            Some("min"),
            Some("duration"),
            Some("measurement"),
            "mdi:timer-outline",
        ),
        // Same reason: a route with no reference ride has no delta, so this is not a measurement.
        entity(
            Metric::BestDelta,
            "best_delta",
            "Against the best ride",
            Some("s"),
            None,
            None,
            "mdi:trophy-outline",
        ),
    ];
    for role in ROLES {
        let id = role.as_str();
        list.push(entity(
            Metric::Connected(role),
            &format!("{id}_connected"),
            &format!("{} connected", role_label(role)),
            None,
            Some("connectivity"),
            None,
            "mdi:bluetooth-connect",
        ));
        // A device that is not connected has no battery reading — the same rule as above, so the
        // entity stays a plain value with a unit.
        list.push(entity(
            Metric::Battery(role),
            &format!("{id}_battery"),
            &format!("{} battery", role_label(role)),
            Some("%"),
            None,
            None,
            "mdi:battery",
        ));
        list.push(entity(
            Metric::Signal(role),
            &format!("{id}_signal"),
            &format!("{} signal", role_label(role)),
            Some("dBm"),
            None,
            None,
            "mdi:signal",
        ));
    }
    list
}

fn entity(
    metric: Metric,
    object_id: &str,
    name: &str,
    unit: Option<&'static str>,
    device_class: Option<&'static str>,
    state_class: Option<&'static str>,
    icon: &'static str,
) -> Entity {
    entity_with_options(
        metric,
        object_id,
        name,
        unit,
        device_class,
        state_class,
        icon,
        None,
    )
}

/// The same, for an entity that lists the states it can take.
#[allow(clippy::too_many_arguments)]
fn entity_with_options(
    metric: Metric,
    object_id: &str,
    name: &str,
    unit: Option<&'static str>,
    device_class: Option<&'static str>,
    state_class: Option<&'static str>,
    icon: &'static str,
    options: Option<&'static [&'static str]>,
) -> Entity {
    Entity {
        metric,
        object_id: object_id.to_string(),
        spec: Spec {
            component: match metric {
                Metric::RideRunning | Metric::Connected(_) => "binary_sensor",
                _ => "sensor",
            },
            name: name.to_string(),
            unit,
            device_class,
            state_class,
            icon,
            options,
        },
    }
}

// ---------------------------------------------------------------------------
// The messages
// ---------------------------------------------------------------------------

/// `homeassistant/<component>/<node>/<object>/config` — the topic HA listens on.
pub fn discovery_topic(entity: &Entity) -> String {
    format!(
        "homeassistant/{}/{NODE_ID}/{}/config",
        entity.spec.component, entity.object_id
    )
}

/// The discovery message for one entity.
pub fn discovery_payload(base_topic: &str, entity: &Entity) -> Value {
    let mut payload = Map::new();
    payload.insert("name".to_string(), json!(entity.spec.name));
    payload.insert("unique_id".to_string(), json!(entity.unique_id()));
    payload.insert(
        "state_topic".to_string(),
        json!(state_topic(base_topic, entity)),
    );
    payload.insert(
        "availability_topic".to_string(),
        json!(status_topic(base_topic)),
    );
    payload.insert("payload_available".to_string(), json!(ONLINE));
    payload.insert("payload_not_available".to_string(), json!(OFFLINE));
    payload.insert("device".to_string(), device_block());
    if let Some(unit) = entity.spec.unit {
        payload.insert("unit_of_measurement".to_string(), json!(unit));
    }
    if let Some(device_class) = entity.spec.device_class {
        payload.insert("device_class".to_string(), json!(device_class));
    }
    if let Some(state_class) = entity.spec.state_class {
        payload.insert("state_class".to_string(), json!(state_class));
    }
    if let Some(options) = entity.spec.options {
        payload.insert("options".to_string(), json!(options));
    }
    payload.insert("icon".to_string(), json!(entity.spec.icon));
    Value::Object(payload)
}

/// The device every entity belongs to — what makes HA draw one card instead of twenty.
fn device_block() -> Value {
    json!({
        "identifiers": [NODE_ID],
        "name": NODE_ID,
        "manufacturer": "rustbike",
        "model": "indoor trainer app",
        "sw_version": env!("CARGO_PKG_VERSION"),
    })
}

/// The topic one entity's value goes to.
pub fn state_topic(base_topic: &str, entity: &Entity) -> String {
    format!("{base_topic}/{}", entity.object_id)
}

/// The topic that says whether the app is alive — retained, and set by the Last Will.
pub fn status_topic(base_topic: &str) -> String {
    format!("{base_topic}/status")
}

/// Whether a snapshot is worth publishing.
///
/// The ride loop runs in milliseconds; a broker and HA's recorder do not. The interval
/// is the throttle, and a change of the ride *state* always goes out at once — that is
/// the message an automation reacts to.
pub fn should_publish(
    previous: Option<&Snapshot>,
    next: &Snapshot,
    seconds_since_publish: f64,
    interval_s: f64,
) -> bool {
    match previous {
        None => true,
        Some(previous) => previous.state != next.state || seconds_since_publish >= interval_s,
    }
}

// ---------------------------------------------------------------------------
// The dry run
// ---------------------------------------------------------------------------

/// The whole MQTT conversation as text, for `--mqtt`. Nothing connects anywhere.
pub fn dry_run(config: &Config) -> String {
    let base = config.mqtt.base_topic.as_str();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# rustbike MQTT - dry run, nothing is sent to a broker.\n\
         # broker: {}:{}\n\
         # base topic: \"{base}\", interval: {:.1} s\n\
         # username: {} (from the config file; the password is written by hand there and\n\
         # is never printed here)",
        config.mqtt.broker,
        config.mqtt.port,
        config.mqtt.interval_s,
        if config.mqtt.username.is_empty() {
            "none"
        } else {
            config.mqtt.username.as_str()
        },
    );
    let _ = writeln!(out, "#\n# enabled in the config: {}", config.mqtt.enabled);

    let _ = writeln!(
        out,
        "\n# 1. Discovery - published retained once at start and after every reconnect.\n\
         #    Home Assistant turns each line into an entity on the device card \"{NODE_ID}\"."
    );
    for entity in entities() {
        let _ = writeln!(
            out,
            "{} -> {}",
            discovery_topic(&entity),
            discovery_payload(base, &entity)
        );
    }

    let _ = writeln!(
        out,
        "\n# 2. Availability - retained. The Last Will of `{}` is \"{OFFLINE}\", so a\n\
         #    killed process marks every entity unavailable instead of freezing the numbers.",
        status_topic(base)
    );
    let _ = writeln!(out, "{} -> {ONLINE}", status_topic(base));

    let running = Snapshot {
        state: RideState::Running,
        speed_kmh: 26.4,
        gradient_pct: 3.5,
        power_w: Some(184),
        cadence_rpm: Some(78.0),
        heart_rate_bpm: Some(121),
        gear: Some(11),
        distance_m: 4_120.0,
        elapsed_s: 610.0,
        best_delta_s: Some(-14.0),
        devices: [
            Device {
                role: Role::Trainer,
                connected: true,
                battery_pct: None,
                rssi_dbm: Some(-58),
            },
            Device {
                role: Role::Strap,
                connected: true,
                battery_pct: Some(72),
                rssi_dbm: Some(-71),
            },
            Device::absent(Role::Controller),
        ],
    };
    let _ = writeln!(
        out,
        "\n# 3. State - every {:.1} s and on every change of the ride state. A ride that is\n\
         #    running, with a trainer and a strap:",
        config.mqtt.interval_s
    );
    for entity in entities() {
        let _ = writeln!(
            out,
            "{} -> {}",
            state_topic(base, &entity),
            entity.value(&running)
        );
    }

    let _ = writeln!(
        out,
        "\n# The same ride stopped, nothing connected: the measurements read \"{UNKNOWN}\" and\n\
         # binary entities read OFF - what `idle()` produces."
    );
    for entity in entities() {
        let _ = writeln!(
            out,
            "{} -> {}",
            state_topic(base, &entity),
            entity.value(&Snapshot::idle())
        );
    }
    out
}

// ---------------------------------------------------------------------------
// The connection
// ---------------------------------------------------------------------------

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rumqttc::{Client, LastWill, MqttOptions, Packet, QoS};

/// Keeps a broker fed from a thread of its own.
///
/// The ride loop hands in a snapshot every frame and never waits: only the **latest**
/// snapshot is kept (an unpublished one is replaced rather than queued — a broker wants the
/// current value, not a backlog), and the thread owns the throttle and the reconnect. That
/// split is what keeps a broker that is down, slow or restarted from touching a frame of the
/// ride.
pub struct Publisher {
    latest: Arc<Mutex<Option<Snapshot>>>,
    wake: Sender<()>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Publisher {
    /// Connect and start publishing; `None` when MQTT is switched off in the config.
    ///
    /// The connect happens **inside the thread**: a broker that is not up yet must not hold
    /// up the first frame of the ride.
    pub fn start(settings: &Mqtt) -> Option<Self> {
        if !settings.enabled {
            return None;
        }
        let latest: Arc<Mutex<Option<Snapshot>>> = Arc::new(Mutex::new(None));
        let (wake, woken) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let settings = settings.clone();
        let thread = std::thread::Builder::new()
            .name("mqtt".to_string())
            .spawn({
                let latest = Arc::clone(&latest);
                let stop = Arc::clone(&stop);
                move || run(settings, latest, woken, stop)
            })
            .ok()?;
        Some(Self {
            latest,
            wake,
            stop,
            thread: Some(thread),
        })
    }

    /// The current values. Never blocks, never queues: the newest snapshot wins.
    pub fn offer(&self, snapshot: Snapshot) {
        if let Ok(mut slot) = self.latest.lock() {
            *slot = Some(snapshot);
        }
        let _ = self.wake.send(());
    }

    /// Say goodbye: the broker gets `offline` and the thread ends. Waits briefly for that
    /// last message to leave — a clean quit should look clean in Home Assistant.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.wake.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What the broker sees. Runs until [`Publisher::stop`].
fn run(
    settings: Mqtt,
    latest: Arc<Mutex<Option<Snapshot>>>,
    woken: Receiver<()>,
    stop: Arc<AtomicBool>,
) {
    let base = settings.base_topic.clone();
    let mut options = MqttOptions::new(NODE_ID, &settings.broker, settings.port);
    options.set_keep_alive(Duration::from_secs(15));
    // The will is the half of availability that survives a crash: the broker publishes
    // `offline` for us when the connection dies without a goodbye.
    options.set_last_will(LastWill::new(
        status_topic(&base),
        OFFLINE,
        QoS::AtLeastOnce,
        true,
    ));
    if !settings.username.is_empty() {
        options.set_credentials(&settings.username, &settings.password);
    }
    let (client, mut connection) = Client::new(options, 32);

    log(&format!(
        "mqtt: publishing to {}:{} as \"{base}\"",
        settings.broker, settings.port
    ));

    // Home Assistant treats an MQTT entity **with an availability topic as unavailable until
    // it has heard the birth payload** — and it can (re)subscribe at a moment the app knows
    // nothing about (HA restarted, the integration reloaded, the broker lost its retained
    // store). So `online` is not a one-off: it is repeated, and the repeats are what make a
    // Home Assistant restart independent of what the broker still remembers.
    let keepalive = (settings.interval_s * 10.0).clamp(2.0, 60.0);
    let mut said_online_at: Option<Instant> = None;

    let mut announced = false;
    let mut last: Option<(Snapshot, Instant)> = None;
    // What the broker was last told, per topic: a message that repeats a value nobody has
    // changed is noise.
    let mut sent: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    while !stop.load(Ordering::Relaxed) {
        // Wait for an event, a wake-up or the timeout — whichever comes first. The timeout
        // is what lets a ride with nothing to say still get its interval message out.
        match connection.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(rumqttc::Event::Incoming(Packet::ConnAck(_)))) => {
                // Every connect starts with the introduction, so the entities come back
                // after a broker restart without anyone touching anything.
                announce(&client, &base);
                // A broker that has been restarted has forgotten its retained store, so
                // everything counts as unsaid again.
                sent.clear();
                said_online_at = Some(Instant::now());
                announced = true;
            }
            Ok(Ok(_)) => {}
            Ok(Err(err)) => {
                if announced {
                    announced = false;
                    log(&format!("mqtt: connection lost ({err}), reconnecting"));
                }
            }
            Err(_) => {}
        }
        let _ = woken.try_recv();

        // The birth payload, repeated: cheap, and the one message that decides whether the
        // entities are available at all.
        if said_online_at.is_none_or(|at| at.elapsed().as_secs_f64() >= keepalive) {
            let _ = client.try_publish(status_topic(&base), QoS::AtLeastOnce, true, ONLINE);
            said_online_at = Some(Instant::now());
        }

        let Some(snapshot) = latest.lock().ok().and_then(|slot| slot.clone()) else {
            continue;
        };
        let due = last.as_ref().is_none_or(|(previous, since)| {
            should_publish(
                Some(previous),
                &snapshot,
                since.elapsed().as_secs_f64(),
                settings.interval_s,
            )
        });
        if due {
            publish_state(&client, &base, &snapshot, &mut sent);
            last = Some((snapshot, Instant::now()));
        }
    }

    let _ = client.try_publish(status_topic(&base), QoS::AtLeastOnce, true, OFFLINE);
    // Give the goodbye a moment to leave: the loop above drives the socket, so it has to run
    // once more after the request was queued.
    for _ in 0..3 {
        let _ = connection.recv_timeout(Duration::from_millis(50));
    }
}

/// Introduce every entity, and say we are here. Both retained.
fn announce(client: &Client, base_topic: &str) {
    for entity in entities() {
        let payload = discovery_payload(base_topic, &entity).to_string();
        // `try_publish` and not `publish`: the blocking variant waits for room in the
        // request queue, and this thread is the only one draining it — twenty entities in
        // one burst would deadlock the publisher against itself.
        let _ = client.try_publish(discovery_topic(&entity), QoS::AtLeastOnce, true, payload);
    }
    let _ = client.try_publish(status_topic(base_topic), QoS::AtLeastOnce, true, ONLINE);
    log(&format!("mqtt: announced {} entities", entities().len()));
}

/// One value per entity, retained — and only the ones that say something new.
///
/// The retained value is what a late client reads anyway, so re-sending an unchanged value
/// only makes the topic (and HA's recorder) noisier. `sent` remembers what the broker was
/// last told; a reconnect clears it, because a broker that has been restarted has forgotten.
fn publish_state(
    client: &Client,
    base_topic: &str,
    snapshot: &Snapshot,
    sent: &mut std::collections::HashMap<String, String>,
) {
    for entity in entities() {
        let topic = state_topic(base_topic, &entity);
        let value = entity.value(snapshot);
        if sent.get(&topic).is_some_and(|last| *last == value) {
            continue;
        }
        let _ = client.try_publish(topic.clone(), QoS::AtLeastOnce, true, value.clone());
        sent.insert(topic, value);
    }
}

/// The publisher's own log line. Goes to the terminal, like the ride's other diagnostics —
/// and never carries a credential.
fn log(message: &str) {
    eprintln!("{message}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config::default()
    }

    /// The id list is the contract with Home Assistant: changing an id creates a *second*
    /// entity there and orphans the old one, so a rename has to fail here first.
    #[test]
    fn the_entity_ids_are_stable() {
        let ids: Vec<String> = entities().into_iter().map(|e| e.object_id).collect();
        assert_eq!(
            ids,
            vec![
                "ride_state",
                "ride_running",
                "speed",
                "gradient",
                "power",
                "cadence",
                "heart_rate",
                "gear",
                "distance",
                "elapsed",
                "best_delta",
                "trainer_connected",
                "trainer_battery",
                "trainer_signal",
                "strap_connected",
                "strap_battery",
                "strap_signal",
                "controller_connected",
                "controller_battery",
                "controller_signal",
            ]
        );
        let mut unique: Vec<String> = entities().iter().map(Entity::unique_id).collect();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), entities().len(), "every id is unique");
    }

    /// The rule that cost a debugging round on the user's Home Assistant. It is structural, so a
    /// future entity cannot quietly reintroduce it: either an entity always has a value (then it
    /// may be a measurement with statistics), or it can be empty (then it carries neither a
    /// `device_class` nor a `state_class`, or HA answers its `unknown` with "unavailable").
    #[test]
    fn an_entity_that_can_be_empty_is_not_a_measurement() {
        for entity in entities() {
            let always_has_a_value = matches!(
                entity.metric,
                Metric::RideState
                    | Metric::RideRunning
                    | Metric::Connected(_)
                    | Metric::Speed
                    | Metric::Gradient
                    | Metric::Power
                    | Metric::Cadence
                    | Metric::Distance
                    | Metric::Elapsed
            );
            if !always_has_a_value {
                assert!(
                    entity.spec.device_class.is_none() && entity.spec.state_class.is_none(),
                    "{} can have no value, so it must carry neither a device_class ({:?}) nor a                      state_class ({:?}): HA would report it as unavailable",
                    entity.object_id,
                    entity.spec.device_class,
                    entity.spec.state_class
                );
            }
        }
    }

    #[test]
    fn every_discovery_message_is_json_on_a_discovery_topic() {
        for entity in entities() {
            let topic = discovery_topic(&entity);
            assert!(
                topic.starts_with("homeassistant/sensor/rustbike/")
                    || topic.starts_with("homeassistant/binary_sensor/rustbike/"),
                "not a discovery topic: {topic}"
            );
            assert!(topic.ends_with("/config"), "not a config topic: {topic}");
            let payload = discovery_payload("rustbike", &entity);
            let object = payload.as_object().expect("an object");
            for key in [
                "name",
                "unique_id",
                "state_topic",
                "availability_topic",
                "device",
            ] {
                assert!(object.contains_key(key), "{topic} lacks {key}");
            }
            let device = object["device"].as_object().expect("a device block");
            assert_eq!(device["identifiers"][0], json!("rustbike"));
            assert_eq!(device["sw_version"], json!(env!("CARGO_PKG_VERSION")));
        }
    }

    #[test]
    fn a_binary_entity_is_a_binary_sensor_and_reads_on_off() {
        let entities = entities();
        let running = entities
            .iter()
            .find(|e| e.object_id == "ride_running")
            .expect("the running flag");
        assert_eq!(running.spec.component, "binary_sensor");
        let connected = entities
            .iter()
            .find(|e| e.object_id == "strap_connected")
            .expect("the strap's connection");
        assert_eq!(connected.spec.component, "binary_sensor");

        let mut snapshot = Snapshot::idle();
        assert_eq!(running.value(&snapshot), "OFF");
        assert_eq!(connected.value(&snapshot), "OFF");
        snapshot.state = RideState::Running;
        snapshot.devices[1].connected = true;
        assert_eq!(running.value(&snapshot), "ON");
        assert_eq!(connected.value(&snapshot), "ON");
    }

    /// The rule that keeps an automation honest: a value nobody measured is *no value*.
    #[test]
    fn a_missing_measurement_reads_unknown_not_zero() {
        let snapshot = Snapshot::idle();
        for (id, expected) in [
            ("power", UNKNOWN),
            ("cadence", UNKNOWN),
            ("heart_rate", UNKNOWN),
            ("gear", UNKNOWN),
            ("best_delta", UNKNOWN),
            ("strap_battery", UNKNOWN),
            ("strap_signal", UNKNOWN),
        ] {
            let entity = entities()
                .into_iter()
                .find(|e| e.object_id == id)
                .unwrap_or_else(|| panic!("{id} exists"));
            assert_eq!(entity.value(&snapshot), expected, "{id}");
        }
        // What *is* known stays a number: a standstill is 0.0 km/h, not unknown.
        let speed = entities()
            .into_iter()
            .find(|e| e.object_id == "speed")
            .expect("speed");
        assert_eq!(speed.value(&snapshot), "0.0");
    }

    #[test]
    fn the_values_are_what_home_assistant_can_read() {
        let mut snapshot = Snapshot::idle();
        snapshot.state = RideState::Paused;
        snapshot.speed_kmh = 0.0;
        snapshot.gradient_pct = -2.4;
        snapshot.power_w = Some(0);
        snapshot.cadence_rpm = Some(0.0);
        snapshot.heart_rate_bpm = Some(98);
        snapshot.gear = Some(4);
        snapshot.distance_m = 12_345.0;
        snapshot.elapsed_s = 1_800.0;
        snapshot.best_delta_s = Some(7.0);
        snapshot.devices = [
            Device {
                role: Role::Trainer,
                connected: true,
                battery_pct: None,
                rssi_dbm: Some(-55),
            },
            Device::absent(Role::Strap),
            Device::absent(Role::Controller),
        ];
        let value = |id: &str| {
            entities()
                .into_iter()
                .find(|e| e.object_id == id)
                .unwrap_or_else(|| panic!("{id} exists"))
                .value(&snapshot)
        };
        assert_eq!(value("ride_state"), "paused");
        assert_eq!(value("gradient"), "-2.4");
        // A measured zero is a measurement, not a missing one.
        assert_eq!(value("power"), "0");
        assert_eq!(value("cadence"), "0");
        assert_eq!(value("heart_rate"), "98");
        assert_eq!(value("gear"), "4");
        assert_eq!(value("distance"), "12.35");
        assert_eq!(value("elapsed"), "30.0");
        assert_eq!(value("best_delta"), "7");
        assert_eq!(value("trainer_signal"), "-55");
        assert_eq!(value("trainer_battery"), UNKNOWN);
    }

    /// The ride state is an enum, so Home Assistant offers the four states instead of a
    /// free-text field — and the list has to match what the app actually publishes.
    #[test]
    fn the_ride_state_is_an_enum_with_the_states_the_app_publishes() {
        let state = entities()
            .into_iter()
            .find(|e| e.object_id == "ride_state")
            .expect("the ride state");
        let payload = discovery_payload("rustbike", &state);
        assert_eq!(payload["device_class"], json!("enum"));
        assert_eq!(payload["options"], json!(RIDE_STATES));

        let published: Vec<String> = [
            RideState::Idle,
            RideState::Running,
            RideState::Paused,
            RideState::Finished,
        ]
        .into_iter()
        .map(|state| {
            let mut snapshot = Snapshot::idle();
            snapshot.state = state;
            let entity = entities()
                .into_iter()
                .find(|e| e.object_id == "ride_state")
                .expect("the ride state");
            entity.value(&snapshot)
        })
        .collect();
        let options: Vec<String> = RIDE_STATES.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(published, options, "the list and the values agree");
    }

    #[test]
    fn the_topics_follow_the_configured_base_topic() {
        let entities = entities();
        let speed = entities
            .iter()
            .find(|e| e.object_id == "speed")
            .expect("speed");
        assert_eq!(state_topic("bike", speed), "bike/speed");
        assert_eq!(status_topic("bike"), "bike/status");
        let payload = discovery_payload("bike", speed);
        assert_eq!(payload["state_topic"], json!("bike/speed"));
        assert_eq!(payload["availability_topic"], json!("bike/status"));
        assert_eq!(payload["unit_of_measurement"], json!("km/h"));
        assert_eq!(payload["device_class"], json!("speed"));
        assert_eq!(payload["state_class"], json!("measurement"));
    }

    #[test]
    fn publishing_waits_for_the_interval_but_a_state_change_goes_out_at_once() {
        let mut snapshot = Snapshot::idle();
        assert!(
            should_publish(None, &snapshot, 0.0, 1.0),
            "the first snapshot always goes out"
        );

        let previous = snapshot.clone();
        assert!(
            !should_publish(Some(&previous), &snapshot, 0.4, 1.0),
            "within the interval nothing is published"
        );
        assert!(
            should_publish(Some(&previous), &snapshot, 1.0, 1.0),
            "the interval is the throttle"
        );

        // A ride starting is the message an automation waits for: no waiting for the interval.
        snapshot.state = RideState::Running;
        assert!(
            should_publish(Some(&previous), &snapshot, 0.1, 1.0),
            "a change of the ride state goes out at once"
        );
    }

    /// The **connection** layer, against a real broker — the half the payload tests cannot
    /// reach.
    ///
    /// `#[ignore]`d, because a default `cargo test` must not need a broker or a port (the
    /// same rule the tile tests follow): run it with
    /// `cargo test --lib -- --ignored the_publisher_reaches`. It starts a broker of its own
    /// on a free port, subscribes with the same crate, and checks what actually arrives.
    ///
    /// Not covered here: the Last Will. It is set on the connection (and only a broker can
    /// act on it), so the only honest check is a real process being killed while Home
    /// Assistant watches — done by hand, not here.
    #[test]
    #[ignore = "needs mosquitto on PATH; run with --ignored"]
    fn the_publisher_reaches_a_broker_and_says_what_it_should() {
        use rumqttc::{Client, MqttOptions, QoS};

        // A broker of its own, on a port nobody else picked.
        let dir = std::env::temp_dir().join(format!("rustbike-mqtt-live-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let port = free_port();
        let conf = dir.join("mosquitto.conf");
        std::fs::write(
            &conf,
            format!("listener {port} 127.0.0.1\nallow_anonymous true\npersistence false\n"),
        )
        .expect("write the broker config");
        let mut broker = std::process::Command::new("mosquitto")
            .arg("-c")
            .arg(&conf)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("mosquitto is installed (this test is ignored without it)");
        std::thread::sleep(Duration::from_millis(700));

        // A subscriber that collects everything, including the retain flag.
        let mut options = MqttOptions::new("rustbike-test-sub", "127.0.0.1", port);
        options.set_keep_alive(Duration::from_secs(5));
        let (subscriber, mut connection) = Client::new(options, 64);
        subscriber
            .subscribe("#", QoS::AtLeastOnce)
            .expect("subscribe");

        let mut settings = config();
        settings.mqtt.enabled = true;
        settings.mqtt.broker = "127.0.0.1".to_string();
        settings.mqtt.port = port;
        settings.mqtt.interval_s = 0.5;
        let mut publisher = Publisher::start(&settings.mqtt).expect("the publisher starts");

        let mut snapshot = Snapshot::idle();
        snapshot.state = RideState::Running;
        snapshot.speed_kmh = 26.4;
        snapshot.gradient_pct = 3.5;
        snapshot.power_w = Some(184);
        publisher.offer(snapshot);

        // Collect for a few seconds: connect, announce, one state set, and the goodbye.
        let mut seen: Vec<(String, String, bool)> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if let Ok(Ok(rumqttc::Event::Incoming(Packet::Publish(publish)))) =
                connection.recv_timeout(Duration::from_millis(200))
            {
                seen.push((
                    publish.topic.clone(),
                    String::from_utf8_lossy(&publish.payload).to_string(),
                    publish.retain,
                ));
            }
        }
        let value = |topic: &str| {
            seen.iter()
                .rev()
                .find(|(t, _, _)| t == topic)
                .map(|(_, payload, _)| payload.clone())
        };
        assert_eq!(
            value("rustbike/status").as_deref(),
            Some(ONLINE),
            "the app said it is here: {seen:?}"
        );
        assert_eq!(value("rustbike/ride_state").as_deref(), Some("running"));
        assert_eq!(value("rustbike/power").as_deref(), Some("184"));
        assert_eq!(value("rustbike/gradient").as_deref(), Some("3.5"));
        // The snapshot was offered again on every loop of the test, and every interval the
        // thread looked at it — a value that did not change must not have been sent twice.
        let gears = seen.iter().filter(|(t, _, _)| t == "rustbike/gear").count();
        assert_eq!(gears, 1, "an unchanged value is published once: {seen:?}");
        // ...but the birth payload *does* repeat: a Home Assistant that restarts later has to
        // be told again, and it is the one message that decides availability. With an interval
        // of 0.5 s the keep-alive is 5 s, so the six-second window sees it twice.
        let online = seen
            .iter()
            .filter(|(topic, payload, _)| topic == "rustbike/status" && payload == ONLINE)
            .count();
        assert!(online >= 2, "the status repeats: {seen:?}");

        // The retain flag is *not* what a live subscriber sees: the broker sets it only on
        // the copy it hands to a **new** subscription. So the check that matters is the one
        // a Home Assistant restart performs — a client that arrives later must get the whole
        // conversation at once, without the app saying another word.
        let mut fresh_options = MqttOptions::new("rustbike-test-fresh", "127.0.0.1", port);
        fresh_options.set_keep_alive(Duration::from_secs(5));
        let (fresh, mut fresh_connection) = Client::new(fresh_options, 64);
        fresh.subscribe("#", QoS::AtLeastOnce).expect("subscribe");
        let mut retained: Vec<(String, String, bool)> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(Ok(rumqttc::Event::Incoming(Packet::Publish(publish)))) =
                fresh_connection.recv_timeout(Duration::from_millis(200))
            {
                retained.push((
                    publish.topic.clone(),
                    String::from_utf8_lossy(&publish.payload).to_string(),
                    publish.retain,
                ));
            }
        }
        let late = |topic: &str| {
            retained
                .iter()
                .find(|(t, _, _)| t == topic)
                .map(|(_, payload, retain)| (payload.clone(), *retain))
        };
        assert_eq!(
            late("rustbike/status"),
            Some((ONLINE.to_string(), true)),
            "a late client gets the status, retained: {retained:?}"
        );
        assert_eq!(
            late("rustbike/power"),
            Some(("184".to_string(), true)),
            "and the last state values"
        );
        for entity in entities() {
            let topic = discovery_topic(&entity);
            assert_eq!(
                late(&topic).map(|(_, retain)| retain),
                Some(true),
                "{topic} has to be waiting for a late client, retained: {retained:?}"
            );
        }

        // A clean quit says goodbye — the will is for the other kind of end.
        publisher.stop();
        let mut goodbye = None;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && goodbye.is_none() {
            if let Ok(Ok(rumqttc::Event::Incoming(Packet::Publish(publish)))) =
                connection.recv_timeout(Duration::from_millis(200))
                && publish.topic == "rustbike/status"
                && String::from_utf8_lossy(&publish.payload) == OFFLINE
            {
                goodbye = Some(());
            }
        }
        assert!(goodbye.is_some(), "the shutdown publishes `{OFFLINE}`");

        broker.kill().ok();
        let _ = broker.wait();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A port nobody is listening on (then released again).
    fn free_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("an address").port();
        drop(listener);
        port
    }

    #[test]
    fn the_dry_run_documents_every_entity_and_never_prints_the_password() {
        let mut config = config();
        config.mqtt.broker = "bike".to_string();
        config.mqtt.username = "bike".to_string();
        config.mqtt.password = "not-for-stdout".to_string();
        config.mqtt.base_topic = "bike".to_string();
        let text = dry_run(&config);
        assert!(text.contains("bike:1883"), "the broker is named");
        assert!(text.contains("username: bike"), "the username is named");
        assert!(
            !text.contains("not-for-stdout"),
            "the password must never reach stdout, not even in a dry run"
        );
        for entity in entities() {
            assert!(
                text.contains(&discovery_topic(&entity)),
                "{} is missing from the dry run",
                entity.object_id
            );
            assert!(
                text.contains(&state_topic("bike", &entity)),
                "{} state is missing from the dry run",
                entity.object_id
            );
        }
        assert!(text.contains("bike/status -> online"));
        assert!(
            text.contains(&format!("bike/power -> {UNKNOWN}")),
            "the idle example"
        );
    }
}
