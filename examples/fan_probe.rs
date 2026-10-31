//! Diagnostic: talk to a SwitchBot fan headlessly.
//!
//! `cargo run --example fan_probe -- <ADDRESS> [on[:SPEED] | off]`
//!
//! Without a wish it only connects, reads what the fan's advertisement says and lets the link go again —
//! that alone answers the three questions a rider has before assigning a fan: is the address right, is
//! the radio within reach, and is this a device of a kind this app drives. With a wish it carries the
//! frames out and prints the fan's answers, byte for byte.
//!
//! It runs on [`rustbike::ble::fan`] itself — the same worker a ride uses — so what this prints is what
//! the app would do, and a wrong frame would show up here instead of in a ride.

use std::time::{Duration, Instant};

use rustbike::ble::fan::{Fan, FanConfig, Said, Wanted};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let address = match args.next() {
        Some(address) => address,
        None => {
            println!("usage: fan_probe <ADDRESS> [on[:SPEED] | off]");
            return Ok(());
        }
    };
    let wish = match args.next().as_deref() {
        None => None,
        Some("off") => Some(Wanted::Off),
        Some(text) => match text.strip_prefix("on") {
            Some(rest) => {
                let speed = rest
                    .strip_prefix(':')
                    .and_then(|speed| speed.parse::<u8>().ok())
                    .unwrap_or(60);
                Some(Wanted::On(speed))
            }
            None => {
                println!("usage: fan_probe <ADDRESS> [on[:SPEED] | off]");
                return Ok(());
            }
        },
    };

    let path = rustbike::Config::default_path();
    let config = rustbike::Config::load(&path).unwrap_or_default();
    println!("probing {address} (config: {})", path.display());

    let mut fan = Fan::start(&FanConfig::new(&config, &address));
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut asked = false;
    let mut heard_anything = false;
    while Instant::now() < deadline {
        for said in fan.poll() {
            heard_anything = true;
            match said {
                Said::Ready { name, state } => match state {
                    Some(state) => {
                        println!(
                            "-- connected to {name}: {} at {} %, mode {}, battery {} %{}",
                            if state.running { "running" } else { "stopped" },
                            state.speed,
                            state.mode_name().unwrap_or("?"),
                            state.battery,
                            if state.charging { ", charging" } else { "" }
                        );
                    }
                    None => {
                        println!("-- connected to {name}, but it says nothing about its state")
                    }
                },
                Said::Done { wanted, state } => {
                    match state {
                        Some(state) => println!(
                            "-- the fan did it: {} - and now says: {} at {} %",
                            wanted.describe(),
                            if state.running { "running" } else { "stopped" },
                            state.speed
                        ),
                        None => println!("-- the fan did it: {}", wanted.describe()),
                    }
                    return Ok(());
                }
                Said::Refused { wanted, reason } => {
                    println!("-- refused ({}) : {reason}", wanted.describe());
                    return Ok(());
                }
                Said::Lost(reason) => println!("-- lost: {reason}"),
                Said::Missing(reason) => println!("-- missing: {reason}"),
            }
            if let (Some(wish), false) = (wish, asked)
                && fan.want(wish)
            {
                println!("-- asking for {}", wish.describe());
                asked = true;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if !heard_anything {
        println!("-- nothing heard within the window");
    }
    Ok(())
}
