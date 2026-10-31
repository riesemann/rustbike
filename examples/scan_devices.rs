//! Diagnostic: run the settings page's Bluetooth scan headlessly and print what it sees.
//!
//! `cargo run --example scan_devices [SCAN_SECONDS]`
//!
//! This is the scan behind the *Bluetooth devices* group on the settings page — the same worker, the
//! same `describe()`, one bounded window. It needs no window and no ride, which is the point: whether
//! the radio opens at all, what a device is called and which address BlueZ gives it are the three
//! things a rider needs before he can assign anything, and this prints all three.

fn main() -> anyhow::Result<()> {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|arg| arg.parse::<u64>().ok());

    // The rider's own config when there is one: the scan window and the adapter choice come from it.
    let path = rustbike::Config::default_path();
    let config = rustbike::Config::load(&path).unwrap_or_default();
    let mut ble = rustbike::ble::ble_config(&config);
    if let Some(seconds) = seconds {
        ble.scan_timeout = std::time::Duration::from_secs(seconds.max(1));
    }
    println!(
        "scanning for {} s on adapter {:?} (config: {})",
        ble.scan_timeout.as_secs(),
        ble.adapter_match,
        path.display()
    );

    let mut scan = rustbike::ble::scan::Scan::start(&ble);
    // By address, like the settings page: a device announces itself and its signal strength again and
    // again, and the list is about the device, not about the announcements.
    let mut found: Vec<rustbike::ble::DeviceInfo> = Vec::new();
    let deadline = std::time::Instant::now() + ble.scan_timeout + std::time::Duration::from_secs(2);
    let print = |found: &[rustbike::ble::DeviceInfo]| {
        println!("-- {} device(s)", found.len());
        for (index, device) in found.iter().enumerate() {
            let services = if device.services.is_empty() {
                String::new()
            } else {
                format!("  services: {}", device.services.join(","))
            };
            println!(
                "{:>3}. {:<28} {:>17}  {:>9}  ftms={} hrs={} zwift={:?}{services}",
                index + 1,
                device.name,
                device.address,
                device
                    .rssi
                    .map_or("?".to_string(), |rssi| format!("{rssi} dBm")),
                device.advertises_ftms,
                device.advertises_hrs,
                device.zwift_controller(),
            );
        }
    };
    while std::time::Instant::now() < deadline {
        for said in scan.poll() {
            match said {
                rustbike::ble::scan::Found::Device(device) => {
                    match found.iter_mut().find(|seen| seen.address == device.address) {
                        Some(seen) => *seen = *device,
                        None => found.push(*device),
                    }
                }
                rustbike::ble::scan::Found::Finished { .. } => {
                    print(&found);
                    return Ok(());
                }
                rustbike::ble::scan::Found::Failed(message) => {
                    println!("-- the scan could not run: {message}");
                    return Ok(());
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    println!("-- the scan did not report an end within its window");
    Ok(())
}
