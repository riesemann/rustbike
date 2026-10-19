//! Diagnostic: run the GUI's BLE session headlessly and print every event.
//!
//! `cargo run --example session_probe [SCAN_SECONDS] [RUN_SECONDS]`
//!
//! No window, no ride: it scans, connects trainer + strap + the Click shell the
//! config asks for, and prints what the session says — the cheapest way to see
//! whether a puck is picked up and connected, and what BlueZ answers when it is
//! not.

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let scan_seconds = args.next().and_then(|arg| arg.parse::<u64>().ok());
    let run_seconds = args
        .next()
        .and_then(|arg| arg.parse::<u64>().ok())
        .unwrap_or(12);

    let config = rustbike::Config::default();
    println!(
        "scan window: {scan_seconds:?} (default {} s)",
        config.ble.scan_timeout_secs
    );
    let mut session = rustbike::ble::session::Session::start(&config, scan_seconds)?;
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(run_seconds) {
        for event in session.poll() {
            println!("{event:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    session.stop();
    std::thread::sleep(std::time::Duration::from_millis(500));
    Ok(())
}
