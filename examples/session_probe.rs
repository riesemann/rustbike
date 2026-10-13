//! Diagnostic: run the GUI's BLE session headlessly and print every event.
//!
//! `cargo run --example session_probe`

fn main() -> anyhow::Result<()> {
    let config = rustbike::Config::default();
    let mut session = rustbike::ble::session::Session::start(&config)?;
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(12) {
        for event in session.poll() {
            println!("{event:?}");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    session.stop();
    std::thread::sleep(std::time::Duration::from_millis(500));
    Ok(())
}
