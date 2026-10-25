//! What rustbike publishes over MQTT, and how Home Assistant finds it.
//!
//! This module never talks to a broker: it **builds the messages**. The integration is
//! Home Assistant's MQTT *discovery* — the app introduces every entity once, retained,
//! and HA then shows it on a device card called "rustbike" without a line of YAML. The
//! `--mqtt` mode prints the whole conversation to stdout, so the payloads can be read
//! (and compared against HA) before anything goes live.
//!
//! Three rules the payloads follow:
//!
//! - **A value that is not there reads `unknown`, never `0`.** Without a power meter the
//!   power entity must say "no data", or an automation switches a fan on for a zero that
//!   was never measured.
//! - **Availability is the app's own liveness** (`{base}/status`, retained, with a Last
//!   Will of `offline`): a killed process takes its entities down instead of leaving the
//!   last gradient in HA forever.
//! - **Stable ids.** `unique_id` is derived from the object id, and a test pins the whole
//!   list: renaming an entity in the code fails the test instead of silently creating a
//!   second entity in someone's Home Assistant.

use serde_json::{Map, Value, json};
use std::fmt::Write as _;

use crate::config::Config;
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

/// One of the three BLE roles the app knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Trainer,
    Strap,
    Controller,
}

impl Role {
    pub const ALL: [Self; 3] = [Self::Trainer, Self::Strap, Self::Controller];

    pub fn id(self) -> &'static str {
        match self {
            Self::Trainer => "trainer",
            Self::Strap => "strap",
            Self::Controller => "controller",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Trainer => "Trainer",
            Self::Strap => "Heart-rate strap",
            Self::Controller => "Click shifter",
        }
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
            devices: Role::ALL.map(Device::absent),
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
        entity(
            Metric::HeartRate,
            "heart_rate",
            "Heart rate",
            Some("bpm"),
            None,
            Some("measurement"),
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
        entity(
            Metric::BestDelta,
            "best_delta",
            "Against the best ride",
            Some("s"),
            Some("duration"),
            Some("measurement"),
            "mdi:trophy-outline",
        ),
    ];
    for role in Role::ALL {
        let id = role.id();
        list.push(entity(
            Metric::Connected(role),
            &format!("{id}_connected"),
            &format!("{} connected", role.label()),
            None,
            Some("connectivity"),
            None,
            "mdi:bluetooth-connect",
        ));
        list.push(entity(
            Metric::Battery(role),
            &format!("{id}_battery"),
            &format!("{} battery", role.label()),
            Some("%"),
            Some("battery"),
            None,
            "mdi:battery",
        ));
        list.push(entity(
            Metric::Signal(role),
            &format!("{id}_signal"),
            &format!("{} signal", role.label()),
            Some("dBm"),
            Some("signal_strength"),
            Some("measurement"),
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
