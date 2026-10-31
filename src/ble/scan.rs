//! A bounded scan for the settings page.
//!
//! The session's own worker owns the adapter for as long as it runs, and the settings page has no
//! session at all — so pressing *Scan* there starts this short-lived worker instead. One thread per
//! press, one window, then it is over: a scan is a bounded, explicit operation the rider asked for,
//! never a hum in the background. Two consequences that are the point rather than a compromise: a
//! device switched on while the page is open shows up on the next press, and nothing scans while a
//! ride is being ridden.
//!
//! Everything this module knows about a device comes from [`crate::ble::describe`], the same function
//! the session's worker uses — the two may differ in *why* they scan, never in what a list row says.

use std::time::Duration;

use btleplug::api::{Central, CentralEvent, Manager as _, ScanFilter};
use btleplug::platform::Manager;
use futures::StreamExt;
use tokio::sync::mpsc::{self, Receiver, Sender};

use crate::ble::{BleConfig, DeviceInfo, describe};

/// What a running scan says.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// A device the scan saw — sent as it arrives, so the list fills while the scan is still running.
    Device(Box<DeviceInfo>),
    /// The window is over, and this is how many devices it published in total.
    Finished { count: usize },
    /// The radio could not be opened at all (no adapter, no permission, no Bluetooth daemon).
    Failed(String),
}

/// A scan that is running in a thread of its own.
///
/// Dropping it does not stop the scan — the window is bounded anyway — it just stops listening.
pub struct Scan {
    found: Receiver<Found>,
}

impl Scan {
    /// Open the radio and scan for `config.scan_timeout`.
    pub fn start(config: &BleConfig) -> Self {
        let (sender, found) = mpsc::channel(64);
        let window = config.scan_timeout;
        let adapter_match = config.adapter_match.clone();
        let spawned = std::thread::Builder::new()
            .name("rustbike-scan".into())
            .spawn(move || {
                // A thread of its own, with its own runtime: `Manager::new` needs to be inside a
                // runtime, and the page that asked for this scan is an egui frame that must not wait
                // for a radio for four seconds.
                let runtime = match tokio::runtime::Runtime::new() {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        // `try_send`, not `send`: this path is here *because* there is no runtime to await on.
                        let _ = sender.try_send(Found::Failed(format!("no async runtime: {e}")));
                        return;
                    }
                };
                runtime.block_on(scan(sender, adapter_match, window));
            });
        if let Err(e) = spawned {
            // The channel is already dropped by then, so this is only for a thread that could not be
            // named (out of memory, out of threads) — the page would otherwise wait forever.
            println!("scan: cannot start the scan thread ({e})");
        }
        Self { found }
    }

    /// Everything the scan has said since the last call.
    pub fn poll(&mut self) -> Vec<Found> {
        let mut said = Vec::new();
        // `Empty` and `Disconnected` both mean "nothing more right now": a scan that ended (or a
        // thread that never started) has said its `Finished`/`Failed` by then.
        while let Ok(item) = self.found.try_recv() {
            said.push(item);
        }
        said
    }
}

/// The scan itself: one window, every device published as it appears, then stop.
async fn scan(events: Sender<Found>, adapter_match: String, window: Duration) {
    match scan_window(&events, &adapter_match, window).await {
        Ok(count) => {
            let _ = events.send(Found::Finished { count }).await;
        }
        Err(message) => {
            let _ = events.send(Found::Failed(message)).await;
        }
    }
}

async fn scan_window(
    events: &Sender<Found>,
    adapter_match: &str,
    window: Duration,
) -> Result<usize, String> {
    let manager = Manager::new().await.map_err(|e| e.to_string())?;
    let adapters = manager.adapters().await.map_err(|e| e.to_string())?;
    let wanted = adapter_match.to_lowercase();
    let mut adapter = None;
    for candidate in adapters {
        let info = candidate.adapter_info().await.unwrap_or_default();
        if wanted.is_empty() || info.to_lowercase().contains(&wanted) {
            adapter = Some((candidate, info));
            break;
        }
    }
    let (adapter, name) = adapter.ok_or_else(|| "no Bluetooth adapter found".to_string())?;

    let mut central_events = adapter.events().await.map_err(|e| e.to_string())?;
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(|e| format!("cannot scan on {name}: {e}"))?;

    let deadline = tokio::time::Instant::now() + window;
    let mut published: Vec<String> = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, central_events.next()).await {
            Ok(Some(CentralEvent::DeviceDiscovered(id)))
            | Ok(Some(CentralEvent::DeviceUpdated(id))) => {
                let key = id.to_string();
                let Ok(peripheral) = adapter.peripheral(&id).await else {
                    continue;
                };
                // The same device announces itself again and again with a fresh RSSI: publish it once
                // per appearance instead of filling the list with one device forty times. (`properties`
                // is what carries the freshest RSSI, so a re-publish would be right — but a list that
                // reorders itself under the rider's finger is not, and the value is a few dBm.)
                if published.contains(&key) {
                    continue;
                }
                if let Some(info) = describe(&key, &peripheral).await {
                    published.push(key);
                    // A closed receiver means the page is gone: stop talking to it, but let the
                    // window run out rather than leaving the adapter mid-scan.
                    let _ = events.send(Found::Device(Box::new(info))).await;
                }
            }
            // A device BlueZ already knew reports its signal strength on its own event, and a list on
            // which every paired device shows no reading is a list a rider cannot use to tell the trainer
            // in the next room from the one on his bike.
            Ok(Some(CentralEvent::RssiUpdate { id, rssi })) => {
                let key = id.to_string();
                let Ok(peripheral) = adapter.peripheral(&id).await else {
                    continue;
                };
                let Some(mut info) = describe(&key, &peripheral).await else {
                    continue;
                };
                if info.rssi.is_none() {
                    info.rssi = Some(rssi);
                }
                if !published.contains(&key) {
                    published.push(key);
                }
                let _ = events.send(Found::Device(Box::new(info))).await;
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    let _ = adapter.stop_scan().await;
    Ok(published.len())
}
