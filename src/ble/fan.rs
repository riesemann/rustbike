//! The fan: a SwitchBot fan the rider assigned, driven on its own.
//!
//! A fan is not a device of the ride. It joins no session, it contributes no watts and no heart rate, and
//! it must be able to be switched off *after* a ride whose connection is already gone — so it gets a
//! worker of its own instead of a seat in the session's device group. The app decides *what* the fan
//! should do (see [`crate::app`] for the watts behind it), this worker only carries it out and reports
//! what happened.
//!
//! **One command, one connection.** The fan is mains-powered and its radio stays awake while it is off,
//! but holding a link to it for a whole ride would cost the adapter a third or fourth connection next to
//! the trainer and the shells — and SwitchBot's own reference implementation deliberately lets the link
//! go between operations. So this worker connects when there is something to say, says it, and
//! disconnects again. What the fan is doing in between is not guessed: it broadcasts its state, and the
//! app's scan reads it (see [`crate::ble::switchbot`]).
//!
//! **A refused command is not a lost link.** The two are reported apart, because they need different
//! answers: a refusal (a device that wants a password, a frame it did not understand) is worth telling
//! the rider, a lost link is worth retrying — and only the second one makes this worker reconnect.

use std::time::Duration;

use btleplug::api::{
    Central, CentralEvent, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use tokio::sync::mpsc::{self, Receiver, Sender};
use uuid::Uuid;

use crate::ble::switchbot::{self, State};

/// The name this device is assigned under in `[devices.roles]`.
///
/// Deliberately **not** a [`crate::ble::Role`]: a role is a seat in a ride's device group, and a fan has
/// no seat — it sends nothing the ride uses, and it has to be switchable off after the ride's link is
/// gone. What the two share is the device list on the settings page, which is where a rider assigns it.
pub const ROLE: &str = "fan";

/// SwitchBot's own control service: write to `TX`, hear the answer on `RX`.
const SERVICE: Uuid = Uuid::from_u128(0xcba2_0d00_224d_11e6_9fb8_0002_a5d5_c51b);
const TX: Uuid = Uuid::from_u128(0xcba2_0002_224d_11e6_9fb8_0002_a5d5_c51b);
const RX: Uuid = Uuid::from_u128(0xcba2_0003_224d_11e6_9fb8_0002_a5d5_c51b);

/// What the app wants the fan to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// Running at this speed. One wish, two frames: a fan that is *off* reads a bare speed as a note and
    /// stays where it is, so it is switched on first.
    On(u8),
    Off,
}

impl Wanted {
    /// How the log calls it.
    pub fn describe(&self) -> String {
        match self {
            Wanted::On(speed) => format!("on at {speed} %"),
            Wanted::Off => "off".to_string(),
        }
    }
}

/// What the fan's worker reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// The link is up: the name the fan goes by, and what it says it is doing (the state it answered with,
    /// or the one its advertisement carried when the answer did not come).
    Ready { name: String, state: Option<State> },
    /// A command was carried out — the fan answered its one byte, and this is what it said it is doing
    /// now (asked again, so it is the fan's own word and not a broadcast out of a cache).
    Done {
        wanted: Wanted,
        state: Option<State>,
    },
    /// The fan said no: a device that wants a password, or an answer this app does not know.
    Refused { wanted: Wanted, reason: String },
    /// The fan was reachable and is not any more.
    Lost(String),
    /// The fan could not be reached at all (switched off, out of range, or not a fan of a kind this app
    /// drives).
    Missing(String),
}

/// Where the fan is and how patient the worker should be about it.
#[derive(Debug, Clone)]
pub struct FanConfig {
    pub address: String,
    pub adapter_match: String,
    pub scan_timeout: Duration,
    pub connect_timeout: Duration,
    /// How long the fan may take to answer one frame. The reference implementation allows five seconds.
    pub answer_timeout: Duration,
}

impl FanConfig {
    /// The worker's config out of the app's config, for an address the rider assigned to the fan's role.
    pub fn new(config: &crate::config::Config, address: &str) -> Self {
        Self {
            address: address.to_string(),
            adapter_match: config.ble.adapter_match.clone(),
            scan_timeout: Duration::from_secs(config.ble.scan_timeout_secs),
            connect_timeout: Duration::from_secs(config.ble.connect_timeout_secs),
            answer_timeout: Duration::from_secs(5),
        }
    }
}

/// A fan worker running in a thread of its own.
///
/// Dropping it stops it: the worker ends when the channel to it is gone, so a ride that switches fans or
/// an app that quits does not leave a thread holding a radio.
pub struct Fan {
    wanted: Sender<Wanted>,
    said: Receiver<Said>,
}

impl Fan {
    /// Open the radio and start looking for the fan.
    pub fn start(config: &FanConfig) -> Self {
        let (wanted_tx, wanted) = mpsc::channel(8);
        let (said_tx, said) = mpsc::channel(32);
        let config = config.clone();
        let spawned = std::thread::Builder::new()
            .name("rustbike-fan".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Runtime::new() {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        let _ = said_tx.try_send(Said::Missing(format!("no async runtime: {e}")));
                        return;
                    }
                };
                runtime.block_on(work(said_tx, wanted, config));
            });
        if let Err(e) = spawned {
            println!("fan: cannot start the fan thread ({e})");
        }
        Self {
            wanted: wanted_tx,
            said,
        }
    }

    /// Ask the fan for something. `false` means the worker is gone and nothing was asked.
    pub fn want(&self, what: Wanted) -> bool {
        self.wanted.try_send(what).is_ok()
    }

    /// Everything the fan's worker has said since the last call.
    pub fn poll(&mut self) -> Vec<Said> {
        let mut heard = Vec::new();
        while let Ok(item) = self.said.try_recv() {
            heard.push(item);
        }
        heard
    }
}

/// The worker: find the fan, say what it is asked to say, and start over when the link goes.
async fn work(said: Sender<Said>, mut wanted: Receiver<Wanted>, config: FanConfig) {
    let waits = [
        Duration::from_secs(3),
        Duration::from_secs(10),
        Duration::from_secs(30),
    ];
    let mut attempt = 0;
    loop {
        let linked = match open(&config).await {
            Ok(linked) => linked,
            Err(message) => {
                if said.send(Said::Missing(message)).await.is_err() {
                    return;
                }
                // A fan that is switched off stays switched off: ask again, but not every three seconds
                // for the whole ride.
                let wait = waits[attempt.min(waits.len() - 1)];
                attempt += 1;
                if idle(&mut wanted, wait).await {
                    return;
                }
                continue;
            }
        };
        attempt = 0;
        let (peripheral, write, name, advertised) = linked;
        // What the fan *is doing* is asked of the fan itself: the advertisement is a broadcast whose copy
        // in BlueZ can be minutes old, and a state read out of a cache has no business being the first
        // thing the app says about a fan it just linked to. The advertisement stays the fallback for a fan
        // whose answer does not come.
        let state = match ask(&peripheral, &write, &config).await {
            Ok(Some(asked)) => Some(asked),
            Ok(None) => advertised,
            Err(_) => advertised,
        };
        let name = name.unwrap_or_else(|| config.address.clone());
        if said.send(Said::Ready { name, state }).await.is_err() {
            let _ = peripheral.disconnect().await;
            return;
        }
        while let Some(what) = wanted.recv().await {
            match carry_out(&peripheral, &write, &config, what).await {
                Ok(state) => {
                    if said
                        .send(Said::Done {
                            wanted: what,
                            state,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(Trouble::Refusal(reason)) => {
                    // The link is fine; the fan just did not want this. Reconnecting would change nothing.
                    if said
                        .send(Said::Refused {
                            wanted: what,
                            reason,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(Trouble::Transport(reason)) => {
                    if said.send(Said::Lost(reason)).await.is_err() {
                        break;
                    }
                    break;
                }
            }
        }
        let _ = peripheral.disconnect().await;
    }
}

/// Wait out a pause, unless the app is shutting down (or has something new to say) in the meantime.
///
/// `true` means the app is gone.
async fn idle(wanted: &mut Receiver<Wanted>, wait: Duration) -> bool {
    match tokio::time::timeout(wait, wanted.recv()).await {
        // A command that arrives while the fan is unreachable is dropped: what the fan should do is
        // decided fresh by the app every tick, and a stale wish is worse than none.
        Ok(Some(_)) => false,
        Ok(None) => true,
        Err(_) => false,
    }
}

type Linked = (Peripheral, Characteristic, Option<String>, Option<State>);

/// Find the fan, connect, and resolve its two characteristics — anything that goes wrong here is a
/// "missing", not a "lost".
async fn open(config: &FanConfig) -> Result<Linked, String> {
    let manager = Manager::new().await.map_err(|e| e.to_string())?;
    let adapters = manager.adapters().await.map_err(|e| e.to_string())?;
    let wanted = config.adapter_match.to_lowercase();
    let mut adapter: Option<Adapter> = None;
    for candidate in adapters {
        let info = candidate.adapter_info().await.unwrap_or_default();
        if wanted.is_empty() || info.to_lowercase().contains(&wanted) {
            adapter = Some(candidate);
            break;
        }
    }
    let adapter = adapter.ok_or_else(|| "no Bluetooth adapter found".to_string())?;

    let (peripheral, name, state) = reach(&adapter, config).await?;
    // The ride holds three links next door, so the adapter answers "not now" while the fan is being woken
    // up — the same answer the session waits out (`crate::ble::with_busy_retry`). Without it, a fan that is
    // asked to join a running ride looks switched off, which is exactly how it was reported.
    let addressed = config.address.clone();
    let attempts = config.connect_timeout;
    crate::ble::with_busy_retry("connect to the fan", || {
        let addressed = addressed.clone();
        let peripheral = peripheral.clone();
        async move {
            tokio::time::timeout(attempts, peripheral.connect())
                .await
                .map_err(|_| format!("{addressed} did not accept a connection in time"))?
                .map_err(|e| format!("cannot connect to {addressed}: {e}"))
        }
    })
    .await?;
    let discovering = peripheral.clone();
    crate::ble::with_busy_retry("read the fan's services", move || {
        let peripheral = discovering.clone();
        async move {
            peripheral
                .discover_services()
                .await
                .map_err(|e| format!("cannot read the fan's services: {e}"))
        }
    })
    .await?;
    if !peripheral.services().iter().any(|s| s.uuid == SERVICE) {
        return Err(format!(
            "{} does not offer SwitchBot's control service - is that address the fan?",
            config.address
        ));
    }
    let chars = peripheral.characteristics();
    let write = chars
        .iter()
        .find(|c| c.uuid == TX)
        .cloned()
        .ok_or_else(|| "the fan does not offer SwitchBot's write characteristic".to_string())?;
    let notify = chars
        .iter()
        .find(|c| c.uuid == RX)
        .cloned()
        .ok_or_else(|| "the fan does not offer SwitchBot's notify characteristic".to_string())?;
    let subscribing = peripheral.clone();
    crate::ble::with_busy_retry("subscribe to the fan's answers", move || {
        let peripheral = subscribing.clone();
        let notify = notify.clone();
        async move {
            peripheral
                .subscribe(&notify)
                .await
                .map_err(|e| format!("cannot subscribe to the fan's answers: {e}"))
        }
    })
    .await?;
    Ok((peripheral, write, name, state))
}

/// The peripheral of the assigned address, plus what its advertisement says — a device BlueZ already
/// knows is found without a scan, a sleeping one is hunted for one scan window.
async fn reach(
    adapter: &Adapter,
    config: &FanConfig,
) -> Result<(Peripheral, Option<String>, Option<State>), String> {
    let wanted = normalise(&config.address);
    if let Ok(known) = adapter.peripherals().await {
        for peripheral in known {
            // A device BlueZ already knew can be talked to without a scan — but only its *own* cached
            // advertisement says what it is doing, and that cache is empty for a device this process has
            // not scanned yet. A silent one falls through to the scan below: what the fan is doing is
            // part of the answer, not a bonus.
            if normalise(&crate::ble::device_identity(
                &peripheral.id().to_string(),
                &peripheral.address().to_string(),
            )) == wanted
                && let Some((name, state)) = advertised(&peripheral).await
            {
                return Ok((peripheral, Some(name), Some(state)));
            }
        }
    }

    let mut events = adapter.events().await.map_err(|e| e.to_string())?;
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(|e| e.to_string())?;
    let deadline = tokio::time::Instant::now() + config.scan_timeout;
    let mut found: Option<Peripheral> = None;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, events.next()).await {
            Ok(Some(CentralEvent::DeviceDiscovered(id)))
            | Ok(Some(CentralEvent::DeviceUpdated(id))) => {
                let Ok(peripheral) = adapter.peripheral(&id).await else {
                    continue;
                };
                if normalise(&crate::ble::device_identity(
                    &id.to_string(),
                    &peripheral.address().to_string(),
                )) == wanted
                {
                    found = Some(peripheral);
                    break;
                }
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    let _ = adapter.stop_scan().await;
    let peripheral = found.ok_or_else(|| {
        format!(
            "{} did not answer a {} s scan (switched off, or out of range)",
            config.address,
            config.scan_timeout.as_secs()
        )
    })?;
    let (name, state) = match advertised(&peripheral).await {
        Some((name, state)) => (Some(name), Some(state)),
        None => (None, None),
    };
    Ok((peripheral, name, state))
}

/// What the fan's advertisement says right now — `None` when it says nothing this app understands.
///
/// The address a rider assigned is the only thing the config holds; the *kind* of device behind it is
/// checked here, because a fan that is not one of the two kinds this app drives must not be talked to.
async fn advertised(peripheral: &Peripheral) -> Option<(String, State)> {
    let props = peripheral.properties().await.ok().flatten()?;
    let id = peripheral.id().to_string();
    let info = crate::ble::DeviceInfo {
        id: id.clone(),
        name: props.local_name.clone().unwrap_or_default(),
        address: crate::ble::device_identity(&id, &props.address.to_string()),
        rssi: props.rssi,
        services: Vec::new(),
        advertises_ftms: false,
        advertises_wahoo: false,
        advertises_hrs: false,
        service_data: props
            .service_data
            .iter()
            .map(|(uuid, payload)| (crate::ble::short_uuid(uuid), payload.clone()))
            .collect(),
        manufacturer_data: props
            .manufacturer_data
            .iter()
            .map(|(company, payload)| (*company, payload.clone()))
            .collect(),
    };
    let name = if info.name.trim().is_empty() {
        info.address.clone()
    } else {
        info.name.clone()
    };
    switchbot::read(&info).map(|reading| (name, reading.state))
}

/// Carry one wish out: write the frame(s), wait for the fan's answer, and say what it was.
async fn carry_out(
    peripheral: &Peripheral,
    write: &Characteristic,
    config: &FanConfig,
    what: Wanted,
) -> Result<Option<State>, Trouble> {
    let frames = match what {
        Wanted::On(speed) => vec![switchbot::turn_on(), switchbot::speed(speed)],
        Wanted::Off => vec![switchbot::turn_off()],
    };
    for frame in frames {
        let answer = exchange(peripheral, write, config, &frame).await?;
        switchbot::verdict(&answer).map_err(|refusal| {
            Trouble::Refusal(match refusal {
                switchbot::Refusal::PasswordRequired => {
                    "the fan asked for a password - this is not a plain SwitchBot fan".to_string()
                }
                switchbot::Refusal::WrongPassword => "the fan rejected the command".to_string(),
                switchbot::Refusal::Unexpected(byte) => {
                    format!("the fan answered {byte:#04x} instead of accepting")
                }
            })
        })?;
    }
    // The state after the command: the wish is only carried out if the fan's own answer says so.
    Ok(ask(peripheral, write, config).await.unwrap_or(None))
}

/// Write one frame and bring back the fan's answer.
///
/// Only the fan's answer characteristic is subscribed to, so the next notification is the answer to the
/// frame just written — every frame is acknowledged with one of its own.
async fn exchange(
    peripheral: &Peripheral,
    write: &Characteristic,
    config: &FanConfig,
    frame: &[u8],
) -> Result<Vec<u8>, Trouble> {
    let mut answers = peripheral
        .notifications()
        .await
        .map_err(|e| Trouble::Transport(format!("cannot listen to the fan: {e}")))?;
    peripheral
        .write(write, frame, WriteType::WithoutResponse)
        .await
        .map_err(|e| Trouble::Transport(format!("cannot write to the fan: {e}")))?;
    let answer = tokio::time::timeout(config.answer_timeout, answers.next())
        .await
        .map_err(|_| Trouble::Transport("the fan did not answer".to_string()))?
        .ok_or_else(|| Trouble::Transport("the fan's answers stopped".to_string()))?;
    Ok(answer.value)
}

/// Ask the fan what it is doing, and read its answer — `Ok(None)` when the answer is not one this module
/// can read as a state (a refusal is a refusal, though).
async fn ask(
    peripheral: &Peripheral,
    write: &Characteristic,
    config: &FanConfig,
) -> Result<Option<State>, Trouble> {
    let answer = exchange(peripheral, write, config, &switchbot::ask_state()).await?;
    switchbot::verdict(&answer).map_err(|refusal| {
        Trouble::Refusal(match refusal {
            switchbot::Refusal::PasswordRequired => {
                "the fan asked for a password - this is not a plain SwitchBot fan".to_string()
            }
            switchbot::Refusal::WrongPassword => "the fan rejected the question".to_string(),
            switchbot::Refusal::Unexpected(byte) => {
                format!("the fan answered {byte:#04x} to the question")
            }
        })
    })?;
    Ok(switchbot::parse_answer(&answer))
}

/// Why a command did not land.
enum Trouble {
    /// The fan understood and said no.
    Refusal(String),
    /// The link is the problem.
    Transport(String),
}

/// Addresses are compared without case and without BlueZ's spelling: a rider may have typed the
/// upper-case form out of the SwitchBot app while the kernel reports lower case.
fn normalise(address: &str) -> String {
    address.trim().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The config's address may be spelled the way the SwitchBot app shows it; the kernel's spelling is
    /// the other one, and the two have to meet.
    #[test]
    fn an_address_is_matched_whatever_its_case_is() {
        assert_eq!(
            normalise("b0:e9:fe:11:22:33"),
            normalise("B0:E9:FE:11:22:33")
        );
        assert_eq!(normalise(" B0:E9:FE:11:22:33 "), "B0:E9:FE:11:22:33");
    }

    /// A wish reads the way the log needs it.
    #[test]
    fn a_wish_says_what_it_is() {
        assert_eq!(Wanted::On(40).describe(), "on at 40 %");
        assert_eq!(Wanted::Off.describe(), "off");
    }

    /// The worker's config comes out of the app's, so the scan window and the adapter are the ones the
    /// rider set — a fan that is hunted for a different length of time than the settings page's scan
    /// would be a second truth about the radio.
    #[test]
    fn the_workers_patience_is_the_configs() {
        let mut config = crate::config::Config::default();
        config.ble.scan_timeout_secs = 7;
        config.ble.adapter_match = "hci1".to_string();
        let fan = FanConfig::new(&config, "B0:E9:FE:11:22:33");
        assert_eq!(fan.address, "B0:E9:FE:11:22:33");
        assert_eq!(fan.scan_timeout, Duration::from_secs(7));
        assert_eq!(fan.adapter_match, "hci1");
    }
}
