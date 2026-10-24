//! Configuration: `~/.config/rustbike/config.toml`.
//!
//! Every section has a default, so a missing file or a missing key is never
//! fatal. The file is written as a commented template on first start. Domain
//! values are always SI (W, m, kg, km/h) — the `[ui] units` setting only
//! affects how they are *displayed* (see [`crate::units`]).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// The whole configuration file.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub rider: Rider,
    pub physics: Physics,
    pub difficulty: Difficulty,
    pub trainer: Trainer,
    pub shifting: Shifting,
    pub heartrate: HeartRate,
    pub ble: Ble,
    pub record: Record,
    pub ui: Ui,
    pub paths: Paths,
    pub strava: Strava,
    pub profile: Profile,
    pub ride: Ride,
    pub map: Map,
    pub nav: Nav,
    pub tiles: Tiles,
}

impl Config {
    /// The default config path (`~/.config/rustbike/config.toml`).
    pub fn default_path() -> PathBuf {
        directories::ProjectDirs::from("", "", "rustbike")
            .map(|d| d.config_dir().join("config.toml"))
            .unwrap_or_else(|| PathBuf::from("config.toml"))
    }

    /// Read the config from disk, falling back to the defaults when the file
    /// does not exist. A file that exists but does not parse *is* an error.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("cannot parse config {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read config {}", path.display())),
        }
    }

    /// Resolved data directory (`~` expanded), the root of rides/routes/tiles/
    /// exports.
    pub fn data_dir(&self) -> PathBuf {
        expand_tilde(&self.paths.data_dir)
    }

    /// Resolved export directory: `[paths] export_dir` when it is set, else
    /// `<data_dir>/exports` — the standard target for the end screen's export.
    pub fn export_dir(&self) -> PathBuf {
        if self.paths.export_dir.trim().is_empty() {
            self.data_dir().join("exports")
        } else {
            expand_tilde(&self.paths.export_dir)
        }
    }

    /// A commented template of the defaults, for the first start.
    pub fn template() -> String {
        let d = Config::default();
        format!(
            "# rustbike configuration.\n\
             # Written on first start; every key may be omitted (defaults apply).\n\
             \n\
             [rider]\n\
             weight_kg = {}\n\
             bike_weight_kg = {}\n\
             height_cm = {}\n\
             birth_date = \"{}\"\n\
             sex = \"{}\"\n\
             ftp_w = {}\n\
             hr_max = {}   # 0 = estimate from age, later from the ride history\n\
             \n\
             [physics]   # display / fallback only\n\
             cda = {}\n\
             crr = {}\n\
             \n\
             [difficulty]\n\
             scale = {}   # 1.0 = original route, 0.5 = half the gradient\n\
             \n\
             [trainer]\n\
             name_match = \"{}\"\n\
             \n\
             [trainer.sim]   # Cw/Crr for FTMS opcode 0x11\n\
             cf_wind = {}\n\
             crr = {}\n\
             \n\
             [heartrate]\n\
             name_match = \"{}\"   # empty = first device advertising the HR service\n\
             \n\
             [record]\n\
             record_gps = {}   # write the route's real coordinates into the ride\n\
             \n\
             [ui]\n\
             theme = \"{}\"\n\
             color_scheme = \"{}\"\n\
             units = \"{}\"   # metric | imperial (storage stays SI)\n\
             follow_map = {}\n\
             emojis = {}\n\
             text_scale = {}   # multiplier for the telemetry/status text\n\
             side_panel_width = {}  # width of the right-hand \"what is ahead\" column\n\
             keep_awake = {}   # hold the screen awake while riding\n\
             \n\
             [paths]\n\
             data_dir = \"{}\"\n\
             export_dir = \"{}\"   # empty = <data_dir>/exports (the end screen copies there)\n\
             \n\
             [strava]\n\
             client_id = \"{}\"\n\
             client_secret = \"\"   # stored in a 0600 file next to the tokens\n\
             \n\
             [profile]\n\
             smoothing_m = {}\n\
             gradient_window_m = {}\n\
             steep_max_pct = {}\n\
             min_climb_m = {}\n\
             bin_size_m = {}\n\
             climb_threshold_pct = {}\n\
             climb_min_gain_m = {}\n\
             climb_end_gap_m = {}\n\
             \n\
             [ride]\n\
             grade_send_hz = {}\n\
             grade_ramp_pct_per_s = {}\n\
             autopause_kmh = {}\n\
             autopause_watts = {}\n\
             \n\
             [map]\n\
             attribution_text = \"{}\"\n\
             zoom_scroll_notches = {}\n\
             scale = {}              # magnification of the whole map (1.0 = 1:1)\n\
             \n\
             [tiles]\n\
             url_template = \"{}\"\n\
             user_agent = \"{}\"\n\
             timeout_secs = {}\n\
             min_zoom = {}\n\
             max_zoom = {}\n\
             \n\
             [ble]\n\
             adapter_match = \"{}\"   # empty = first adapter\n\
             scan_timeout_secs = {}\n\
             connect_timeout_secs = {}\n\
             data_timeout_secs = {}   # silence from the trainer that means a dead link\n\
             reconnect_peers = {}   # bring a dropped strap/controller back on its own\n\
             \n\
             [shifting]\n\
             default_gear = {}   # 1..=24; the trainer has no physical gears\n\
             send_on_connect = {}   # RideOn handshake + start gear on connect\n\
             pucks = \"{}\"   # right | left | both (Click v2: \"right\" is the reliable one)\n\
             \n\
             [nav]\n\
             enabled = {}   # start in the navigation view (map turns with the course)\n\
             zoom = {}\n\
             heading_window_m = {}\n\
             tilt = {}   # 0 = flat top-down; larger leans the view to the horizon\n\
             anchor = {}   # height of the position in the view (fraction from top)\n",
            d.rider.weight_kg,
            d.rider.bike_weight_kg,
            d.rider.height_cm,
            d.rider.birth_date,
            d.rider.sex,
            d.rider.ftp_w,
            d.rider.hr_max,
            d.physics.cda,
            d.physics.crr,
            d.difficulty.scale,
            d.trainer.name_match,
            d.trainer.sim.cf_wind,
            d.trainer.sim.crr,
            d.heartrate.name_match,
            d.record.record_gps,
            d.ui.theme,
            d.ui.color_scheme,
            d.ui.units,
            d.ui.follow_map,
            d.ui.emojis,
            d.ui.text_scale,
            d.ui.side_panel_width,
            d.ui.keep_awake,
            d.paths.data_dir,
            d.paths.export_dir,
            d.strava.client_id,
            d.profile.smoothing_m,
            d.profile.gradient_window_m,
            d.profile.steep_max_pct,
            d.profile.min_climb_m,
            d.profile.bin_size_m,
            d.profile.climb_threshold_pct,
            d.profile.climb_min_gain_m,
            d.profile.climb_end_gap_m,
            d.ride.grade_send_hz,
            d.ride.grade_ramp_pct_per_s,
            d.ride.autopause_kmh,
            d.ride.autopause_watts,
            d.map.attribution_text,
            d.map.zoom_scroll_notches,
            d.map.scale,
            d.tiles.url_template,
            d.tiles.user_agent,
            d.tiles.timeout_secs,
            d.tiles.min_zoom,
            d.tiles.max_zoom,
            d.ble.adapter_match,
            d.ble.scan_timeout_secs,
            d.ble.connect_timeout_secs,
            d.ble.data_timeout_secs,
            d.ble.reconnect_peers,
            d.shifting.default_gear,
            d.shifting.send_on_connect,
            d.shifting.pucks.as_str(),
            d.nav.enabled,
            d.nav.zoom,
            d.nav.heading_window_m,
            d.nav.tilt,
            d.nav.anchor,
        )
    }
}

/// Expand a leading `~` to the user's home directory.
pub fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = directories::BaseDirs::new()
    {
        return home.home_dir().join(rest);
    }
    PathBuf::from(path)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rider {
    pub weight_kg: f64,
    pub bike_weight_kg: f64,
    pub height_cm: f64,
    pub birth_date: String,
    pub sex: String,
    pub ftp_w: u16,
    pub hr_max: u16,
}

impl Default for Rider {
    fn default() -> Self {
        Self {
            weight_kg: 78.0,
            bike_weight_kg: 9.0,
            height_cm: 180.0,
            birth_date: "1985-01-01".into(),
            sex: "m".into(),
            ftp_w: 250,
            hr_max: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Physics {
    pub cda: f64,
    pub crr: f64,
}

impl Default for Physics {
    fn default() -> Self {
        Self {
            cda: 0.32,
            crr: 0.004,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Difficulty {
    pub scale: f64,
}

impl Default for Difficulty {
    fn default() -> Self {
        Self { scale: 1.0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trainer {
    pub name_match: String,
    pub sim: Sim,
}

impl Default for Trainer {
    fn default() -> Self {
        Self {
            name_match: "KICKR CORE".into(),
            sim: Sim::default(),
        }
    }
}

/// Parameters for FTMS `Set Indoor Bike Simulation Parameters` (opcode `0x11`):
/// `cf_wind` is Cw (0.01 kg/m), `crr` is the rolling-resistance coefficient
/// (0.0001).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sim {
    pub cf_wind: u8,
    pub crr: u8,
}

impl Default for Sim {
    fn default() -> Self {
        Self {
            cf_wind: 51,
            crr: 40,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HeartRate {
    pub name_match: String,
}

/// Virtual shifting (`Zwift Cog` + the `+`/`−` pucks). The trainer has no
/// physical gears, so this is what sets the effort at a given slope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shifting {
    /// 1..=24; Zwift starts in the middle.
    pub default_gear: usize,
    /// Run the `RideOn` handshake and set the start gear on connect.
    pub send_on_connect: bool,
    /// Which Zwift Click v2 shell to connect.
    pub pucks: PuckMode,
}

impl Default for Shifting {
    fn default() -> Self {
        Self {
            // Gear 8 of 24 (ratio 1.68) is a deliberately easy start: the ride
            // begins before a gear can be felt out, and starting in a hard gear
            // is what makes the first minute hurt.
            default_gear: 8,
            send_on_connect: true,
            pucks: PuckMode::default(),
        }
    }
}

/// Which shell of a Zwift Click v2 pair to connect.
///
/// A Click v2 pair delivers button events from **one** shell per session, and
/// only for that shell's own buttons. The right shell is the one Zwift never
/// locked, so it always works and it carries the `B` downshift — connecting it
/// alone is therefore the reliable configuration (measured 2026-10-14, see the
/// project notes). The left shell's paddle shifts down as well, but Zwift
/// releases its buttons only for about 24 hours after an unlock in the Zwift
/// app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PuckMode {
    /// Only the right shell: `+` shifts up, `B` shifts down.
    #[default]
    Right,
    /// Only the left shell — for a pair whose right shell is dead.
    Left,
    /// Both shells, as older builds did; which of them reports is a coin flip.
    Both,
}

impl PuckMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PuckMode::Right => "right",
            PuckMode::Left => "left",
            PuckMode::Both => "both",
        }
    }

    /// Lenient parse for the command line; `None` on an unknown word.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_lowercase().as_str() {
            "right" => Some(PuckMode::Right),
            "left" => Some(PuckMode::Left),
            "both" | "all" => Some(PuckMode::Both),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ble {
    pub adapter_match: String,
    pub scan_timeout_secs: u64,
    pub connect_timeout_secs: u64,
    pub data_timeout_secs: u64,
    pub reconnect_peers: bool,
}

impl Default for Ble {
    fn default() -> Self {
        Self {
            adapter_match: String::new(),
            // Short on purpose: while scanning, the trainer is *not* connected
            // and still holds whatever gear it last had. A long scan is a long
            // time spent pedalling in the wrong gear.
            scan_timeout_secs: 4,
            connect_timeout_secs: 20,
            data_timeout_secs: 10,
            reconnect_peers: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub record_gps: bool,
}

impl Default for Record {
    fn default() -> Self {
        Self { record_gps: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ui {
    pub theme: String,
    pub color_scheme: String,
    pub units: String,
    pub follow_map: bool,
    pub emojis: bool,
    /// Multiplier for the telemetry and status text (the numbers have to be
    /// readable from the bike, not from a desk).
    pub text_scale: f32,
    /// Width of the right-hand column (the "what is ahead" panel).
    pub side_panel_width: f32,
    /// Hold the desktop's idle timer off while a ride is running, so the screen
    /// does not go black mid-ride (see [`crate::awake`]).
    pub keep_awake: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            theme: "gruvbox".into(),
            color_scheme: "dark".into(),
            units: "metric".into(),
            follow_map: true,
            emojis: false,
            text_scale: 1.6,
            side_panel_width: 340.0,
            keep_awake: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paths {
    pub data_dir: String,
    /// Where the end screen copies a finished ride to (TCX + sidecar). Empty
    /// means `<data_dir>/exports`, which is the documented default.
    pub export_dir: String,
}

impl Default for Paths {
    fn default() -> Self {
        Self {
            data_dir: "~/.local/share/rustbike".into(),
            export_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Strava {
    pub client_id: String,
    pub client_secret: String,
}

/// Route-profile parameters: how the raw GPX is turned into a usable profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Elevation smoothing window in metres (moving average).
    pub smoothing_m: f64,
    /// Window over which the gradient is measured (not point-to-point).
    pub gradient_window_m: f64,
    /// Gradient that is drawn as fully "steep" (100 %).
    pub steep_max_pct: f64,
    /// Elevation delta that counts as a climb/descent (hysteresis).
    pub min_climb_m: f64,
    /// Distance raster for the best-time comparison.
    pub bin_size_m: f64,
    /// Gradient above which the track counts as climbing.
    pub climb_threshold_pct: f64,
    /// Minimum elevation gain for a detected climb to be kept.
    pub climb_min_gain_m: f64,
    /// A drop below the threshold longer than this ends a climb.
    pub climb_end_gap_m: f64,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            smoothing_m: 50.0,
            gradient_window_m: 100.0,
            steep_max_pct: 12.0,
            min_climb_m: 1.0,
            bin_size_m: 100.0,
            climb_threshold_pct: 3.0,
            climb_min_gain_m: 10.0,
            climb_end_gap_m: 150.0,
        }
    }
}

/// Ride-engine parameters (used from M2 on).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ride {
    pub grade_send_hz: f64,
    pub grade_ramp_pct_per_s: f64,
    pub autopause_kmh: f64,
    pub autopause_watts: f64,
}

impl Default for Ride {
    fn default() -> Self {
        Self {
            grade_send_hz: 1.0,
            grade_ramp_pct_per_s: 0.5,
            autopause_kmh: 3.0,
            autopause_watts: 0.0,
        }
    }
}

/// Visual configuration of the map, the route overlay and the profile panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Map {
    /// Overlay colour as `[r, g, b]`.
    pub route_color: [u8; 3],
    pub route_width: f32,
    /// Draw a white casing under the overlay line (far easier to read on busy
    /// tiles than a thin single line).
    pub route_casing: bool,
    /// Show the attribution line. Must stay `true` when using OSM data.
    pub attribution: bool,
    /// What that line says — it has to name the source actually in use.
    pub attribution_text: String,
    pub fit_route_on_start: bool,
    /// Wheel notches needed for one zoom step (higher = calmer).
    pub zoom_scroll_notches: f32,
    /// Height of the elevation-profile panel in points.
    pub panel_height: f32,
    /// Magnification of the whole map view (tiles, overlay, marker) around the
    /// centre. Unlike a zoom it does not change which tiles are loaded, so it
    /// makes the view readable from further away without changing what is shown.
    /// `1.0` = 1:1; adjust at runtime with `[` and `]`.
    pub scale: f32,
}

impl Default for Map {
    fn default() -> Self {
        Self {
            route_color: [230, 60, 60],
            route_width: 4.0,
            route_casing: true,
            attribution: true,
            attribution_text:
                "© OpenStreetMap contributors, SRTM | map style © OpenTopoMap (CC-BY-SA)".into(),
            fit_route_on_start: true,
            zoom_scroll_notches: 1.0,
            panel_height: 220.0,
            scale: 1.0,
        }
    }
}

/// Navigation view: the map turned so the direction of travel points up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Nav {
    /// Start with the navigation view armed.
    pub enabled: bool,
    /// Zoom of the navigation view — noticeably closer than fit-to-route.
    pub zoom: u8,
    /// Distance over which the direction of travel is measured.
    pub heading_window_m: f64,
    /// Perspective: how far the view is tipped towards the horizon (a *smaller*
    /// number is flatter; `0` is the top-down map).
    pub tilt: f32,
    /// Where the position sits vertically (fraction from the top), tilted only.
    pub anchor: f32,
}

impl Default for Nav {
    fn default() -> Self {
        Self {
            enabled: true,
            zoom: 17,
            heading_window_m: 30.0,
            tilt: 0.5,
            anchor: 0.75,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tiles {
    pub url_template: String,
    pub user_agent: String,
    pub timeout_secs: u64,
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// Disk cache for fetched tiles (raw bytes). `None` uses the default under
    /// the cache directory.
    pub cache_dir: Option<PathBuf>,
}

impl Default for Tiles {
    fn default() -> Self {
        Self {
            url_template: "https://a.tile.opentopomap.org/{z}/{x}/{y}.png".into(),
            user_agent: format!(
                "rustbike/{} (+https://github.com/riesemann)",
                env!("CARGO_PKG_VERSION")
            ),
            timeout_secs: 15,
            min_zoom: 2,
            max_zoom: 17,
            cache_dir: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_through_toml() {
        let cfg = Config::default();
        let text = toml::to_string(&cfg).expect("serialises");
        let back: Config = toml::from_str(&text).expect("parses");
        assert_eq!(cfg, back);
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let cfg: Config = toml::from_str("[rider]\nweight_kg = 70.0\n").expect("parses");
        assert_eq!(cfg.rider.weight_kg, 70.0);
        // Untouched keys keep their defaults.
        assert_eq!(cfg.rider.bike_weight_kg, 9.0);
        assert_eq!(cfg.profile.bin_size_m, 100.0);
    }

    #[test]
    fn the_template_parses_back_to_the_defaults() {
        let text = Config::template();
        let back: Config = toml::from_str(&text).expect("template must parse");
        assert_eq!(back, Config::default());
    }

    /// The export button writes where `[paths]` says: the documented default is
    /// `<data_dir>/exports`, and a directory of one's own wins (with `~` expanded,
    /// because a config file says `~/…`, not `/home/…`).
    #[test]
    fn the_export_directory_follows_the_config() {
        let mut config = Config::default();
        assert_eq!(config.export_dir(), config.data_dir().join("exports"));

        config.paths.export_dir = "~/rides-out".into();
        assert!(
            config.export_dir().ends_with("rides-out"),
            "{}",
            config.export_dir().display()
        );
        assert!(config.export_dir().is_absolute(), "the tilde is expanded");

        // Whitespace is a typo, not a directory.
        config.paths.export_dir = "   ".into();
        assert_eq!(config.export_dir(), config.data_dir().join("exports"));
    }

    #[test]
    fn tilde_is_expanded() {
        let home = directories::BaseDirs::new()
            .unwrap()
            .home_dir()
            .to_path_buf();
        assert_eq!(expand_tilde("~/x/y"), home.join("x/y"));
        assert_eq!(expand_tilde("/abs/path"), PathBuf::from("/abs/path"));
    }
}
