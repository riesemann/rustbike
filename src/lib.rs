//! rustbike — indoor cycling app.
//!
//! The core lives in this library so the logic is testable without a window or
//! a trainer; the binary in `main.rs` is a thin shell around it.

pub mod app;
pub mod awake;
pub mod ble;
pub mod card;
pub mod cli;
pub mod compare;
pub mod config;
pub mod desktop;
pub mod erg;
pub mod fan;
pub mod geo;
pub mod history;
pub mod input;
pub mod library;
pub mod mqtt;
pub mod pick;
pub mod profiles;
pub mod record;
pub mod ride;
pub mod route;
pub mod strava;
pub mod training;
pub mod ui;
pub mod units;

pub use config::Config;
