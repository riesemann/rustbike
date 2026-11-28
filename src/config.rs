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
    pub difficulty: Difficulty,
    pub surface: Surface,
    pub trainer: Trainer,
    pub shifting: Shifting,
    pub heartrate: HeartRate,
    pub ble: Ble,
    pub devices: Devices,
    pub fan: Fan,
    pub record: Record,
    pub ui: Ui,
    pub paths: Paths,
    pub strava: Strava,
    pub profile: Profile,
    pub ride: Ride,
    pub map: Map,
    pub nav: Nav,
    pub tiles: Tiles,
    pub mqtt: Mqtt,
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

    /// Write the commented template to `path` if it is not there yet.
    ///
    /// The template has always claimed to be "written on first start", and it never
    /// was: a rider had no file to edit (weight, surface, paths) without writing one
    /// from scratch. Only the *default* path is created behind the user's back — a
    /// `-c` path they pointed at is theirs, not ours.
    pub fn ensure_file(path: &Path) -> Result<()> {
        if path.exists() {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        std::fs::write(path, Self::template())
            .with_context(|| format!("writing {}", path.display()))?;
        println!("wrote {}", path.display());
        Ok(())
    }

    /// Set one or more `key = value` lines in an existing config file, leaving every
    /// other line — and every comment — exactly where it is.
    ///
    /// The window writes here when a rider tunes something by feel (the difficulty, the
    /// surface's rolling resistance). Rewriting the file from the parsed [`Config`] would
    /// be one line of code and would throw away every comment the template exists to
    /// provide; a rider who has edited a line by hand must be able to see what the app
    /// changed. So only that line is replaced — with its trailing comment kept — and a key
    /// that is not there yet is added under its section header.
    pub fn set_values(path: &Path, values: &[(&str, &str, Setting)]) -> Result<()> {
        Self::ensure_file(path)?;
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read config {}", path.display()))?;
        let mut lines: Vec<String> = text.lines().map(|line| line.to_string()).collect();
        for (section, key, value) in values {
            let header = format!("[{section}]");
            // A section header may carry a comment of its own (`[surface.crr]   # ...`),
            // so compare what comes before the '#'.
            let is_header =
                |line: &str| line.split('#').next().unwrap_or("").trim() == header.as_str();
            let start = lines
                .iter()
                .position(|line| is_header(line))
                .map(|index| index + 1);
            let Some(start) = start else {
                // A section the file does not have (an older config): add it.
                if !lines.is_empty() {
                    lines.push(String::new());
                }
                lines.push(header);
                lines.push(format!("{key} = {}", value.toml()));
                continue;
            };
            let end = lines[start..]
                .iter()
                .position(|line| line.trim_start().starts_with('['))
                .map(|offset| start + offset)
                .unwrap_or(lines.len());
            let found = (start..end).find(|&index| {
                let trimmed = lines[index].trim_start();
                trimmed
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with('=') || rest.starts_with(' '))
            });
            match found {
                Some(index) => {
                    // Keep the line's own comment and indentation; replace only the value.
                    let indent = lines[index].len() - lines[index].trim_start().len();
                    let comment = lines[index]
                        .find('#')
                        .map(|at| format!("   {}", &lines[index][at..]))
                        .unwrap_or_default();
                    lines[index] =
                        format!("{}{key} = {}{comment}", " ".repeat(indent), value.toml());
                }
                None => lines.insert(start, format!("{key} = {}", value.toml())),
            }
        }
        let mut out = lines.join("\n");
        if !out.ends_with('\n') {
            out.push('\n');
        }
        std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    /// Resolved data directory (`~` expanded), the root of rides/routes/tiles/
    /// exports.
    pub fn data_dir(&self) -> PathBuf {
        expand_tilde(&self.paths.data_dir)
    }

    /// Where recorded rides are archived: the sidecars there are the index
    /// ([`crate::history::list_rides`]), and a ride's three files share a name.
    pub fn rides_dir(&self) -> PathBuf {
        self.data_dir().join("rides")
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
             cda_m2 = {}   # m2 - drag area; what the speed is computed from (0.40 hoods, 0.32 drops)\n\
             max_descent_kmh = {}   # the speed the physics stops at downhill, 0 = no cap\n\
             \n\
             [surface]\n\
             kind = \"{}\"   # street | gravel | mtb - what the ride starts on\n\
             mode = \"{}\"   # grade = extra resistance as a constant gradient; crr = FTMS Crr field\n\
             \n\
             [surface.crr]   # rolling resistance per surface; the ride costs this much more\n\
             street = {}\n\
             gravel = {}\n\
             mtb = {}\n\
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
             keep_orphan_journals_days = {}   # a journal without a sidecar goes after this many days (0 = keep)\n\
             \n\
             [ui]\n\
             theme = \"{}\"\n\
             color_scheme = \"{}\"\n\
             units = \"{}\"   # metric | imperial (storage stays SI)\n\
             follow_map = {}\n\
             emojis = {}\n\
             text_scale = {}   # multiplier for the telemetry/status text\n\
             view = \"{}\"   # map | line | arcade | glider | graph - chosen on the home screen, `v` in the ride\n\
             side_panel_width = {}  # width of the right-hand \"what is ahead\" column\n\
             keep_awake = {}   # hold the screen awake while riding\n\
             overlay_width = {}   # compact HUD (`T` in the ride, or --overlay)\n\
             overlay_height = {}  # the numbers and the profile strip under them\n\
             overlay_passthrough = {}   # mouse through the **whole window**: the HUD cannot be dragged or clicked then, and `T` is the only way out. No switch on the settings page\n\
             \n\
             [paths]\n\
             data_dir = \"{}\"\n\
             export_dir = \"{}\"   # empty = <data_dir>/exports (the end screen copies there)\n\
             \n\
             [strava]\n\
             enabled = {}   # offer the API upload in the ride list\n\
             client_id = \"{}\"\n\
             client_secret = \"\"   # a credential: this file only, never a commit\n\
             redirect_port = {}   # the local port Strava redirects to (callback domain 127.0.0.1)\n\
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
             wheel_m = {}   # m per crank turn = gear ratio x this (measured on this trainer)\n\
             bike_m = {}   # your bike's m per crank turn, for the hint in the log\n\
             send_on_connect = {}   # RideOn handshake + start gear on connect\n\
             gear_resistance_pct = {}   # % gradient per gear - the trainer ignores our gear ratios\n\
             pucks = \"{}\"   # right | left | both (Click v2: \"right\" is the reliable one)\n\
             \n\
             [devices]   # a handlebar remote the kernel already understands (not BLE)\n\
             shifter_name = \"{}\"   # input device name (substring); empty = Click pucks only\n\
             shifter_up_key = {}   # Linux key code: 115 = volume up, 163 = next track\n\
             shifter_down_key = {}   # 114 = volume down, 165 = previous track\n\
             shifter_grab = {}   # take the device exclusively, so the desktop stays quiet\n\
             \n\
             [devices.roles]   # which Bluetooth device does which job - set on the settings page\n\
             # trainer = \"AA:BB:CC:DD:EE:FF\"   # the ride's trainer\n\
             # strap = \"AA:BB:CC:DD:EE:FF\"   # the heart-rate strap\n\
             # controller = \"AA:BB:CC:DD:EE:FF\"   # a Zwift Click puck\n\
             # commented out on purpose: with no assignment the device is found by name as before\n\
             \n\
             [nav]\n\
             enabled = {}   # start in the navigation view (map turns with the course)\n\
             zoom = {}\n\
             heading_window_m = {}\n\
             tilt = {}   # 0 = flat top-down; larger leans the view to the horizon\n\
             anchor = {}   # height of the position in the view (fraction from top)\n\
             \n\
             [mqtt]   # publish the ride; Home Assistant finds the entities by discovery\n\
             enabled = {}\n\
             broker = \"{}\"\n\
             port = {}\n\
             base_topic = \"{}\"   # every topic this app owns starts here\n\
             interval_s = {}   # seconds between state messages\n\
             username = \"{}\"\n\
             password = \"{}\"   # write it here by hand; the app never prints or writes it\n\
             \n\
             [fan]   # the SwitchBot fan the app drives itself (role `fan` in [devices.roles])\n\
             enabled = {}\n\
             hold_secs = {}   # a band has to stand this long before the fan follows it\n\
             off_when_idle = {}   # switch the fan off when the ride ends or nobody pedals\n\
             curve = {}   # [watts, percent] pairs, lowest first: the highest band reached wins\n",
            d.rider.weight_kg,
            d.rider.bike_weight_kg,
            d.rider.height_cm,
            d.rider.birth_date,
            d.rider.sex,
            d.rider.ftp_w,
            d.rider.hr_max,
            d.rider.cda_m2,
            d.rider.max_descent_kmh,
            d.surface.kind.as_str(),
            d.surface.mode.as_str(),
            d.surface.crr.street,
            d.surface.crr.gravel,
            d.surface.crr.mtb,
            d.difficulty.scale,
            d.trainer.name_match,
            d.trainer.sim.cf_wind,
            d.trainer.sim.crr,
            d.heartrate.name_match,
            d.record.record_gps,
            d.record.keep_orphan_journals_days,
            d.ui.theme,
            d.ui.color_scheme,
            d.ui.units,
            d.ui.follow_map,
            d.ui.emojis,
            d.ui.text_scale,
            d.ui.view.as_str(),
            d.ui.side_panel_width,
            d.ui.keep_awake,
            d.ui.overlay_width,
            d.ui.overlay_height,
            d.ui.overlay_passthrough,
            d.paths.data_dir,
            d.paths.export_dir,
            d.strava.enabled,
            d.strava.client_id,
            d.strava.redirect_port,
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
            d.shifting.wheel_m,
            d.shifting.bike_m,
            d.shifting.send_on_connect,
            d.shifting.gear_resistance_pct,
            d.shifting.pucks.as_str(),
            d.devices.shifter_name,
            d.devices.shifter_up_key,
            d.devices.shifter_down_key,
            d.devices.shifter_grab,
            d.nav.enabled,
            d.nav.zoom,
            d.nav.heading_window_m,
            d.nav.tilt,
            d.nav.anchor,
            d.mqtt.enabled,
            d.mqtt.broker,
            d.mqtt.port,
            d.mqtt.base_topic,
            d.mqtt.interval_s,
            d.mqtt.username,
            d.mqtt.password,
            d.fan.enabled,
            d.fan.hold_secs,
            d.fan.off_when_idle,
            d.fan.curve_toml(),
        )
    }
}

/// A value the app writes back into the config file ([`Config::set_values`]).
///
/// Typed rather than a pre-formatted string, because TOML strings need quoting and a
/// call site that has to remember that is a call site that will forget it.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Num(f64),
    Text(String),
    /// A TOML boolean. A page that offers a switch has to write a bool: the file once got
    /// `overlay_passthrough = "true"` from a page that only knew numbers and strings, and the next
    /// start refused to run at all (`invalid type: string "true", expected a boolean`).
    Bool(bool),
    /// A value that is already TOML because it has a shape of its own — the fan's levels are
    /// `[[watts, percent], …]`. Written as it is: quoted, the next start would read a fan's curve as a
    /// string and refuse it as surely as it refused the quoted boolean.
    Toml(String),
}

impl Setting {
    /// The value as TOML.
    pub fn toml(&self) -> String {
        match self {
            Self::Num(number) => format!("{number}"),
            Self::Text(text) => format!("\"{text}\""),
            Self::Bool(flag) => format!("{flag}"),
            Self::Toml(text) => text.clone(),
        }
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
    /// Frontal area times drag coefficient, in m² — what the **speed** is computed from (see
    /// [`crate::ride::Physics`]). A gravel bike with the rider on the hoods is about 0.40; the drops sit
    /// nearer 0.32. Rolling resistance is *not* here: the surface is already in the gradient the trainer is
    /// sent (its Crr goes out as an equivalent gradient), and charging it a second time in the physics made
    /// his own ride 2–9 km/h slower than he rides it.
    pub cda_m2: f64,
    /// The speed the physics stops at on a descent, km/h (`0` = no cap). A rider brakes; without a cap the
    /// model rolls to its terminal speed — ~78 km/h at −8 % — which is nobody's gravel descent.
    pub max_descent_kmh: f64,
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
            cda_m2: 0.40,
            max_descent_kmh: 55.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Difficulty {
    pub scale: f64,
}

/// The range a difficulty may take, and the step it moves by.
///
/// **One owner**, because the same value is edited on three surfaces: the start screen's slider, its
/// `+`/`-` keys, and the slider on the settings page. A range that differs between them is a value that
/// silently changes when another screen is opened (the keys used to reach 0.1…3.0 while the settings
/// page's slider stopped at 0.5…2.0, so a ride set up high came back lower).
pub const DIFFICULTY_RANGE: (f64, f64) = (0.1, 3.0);
/// One step: what a key press moves the difficulty by, and what the sliders snap to.
pub const DIFFICULTY_STEP: f64 = 0.05;

/// A difficulty moved by `steps` steps, clamped to [`DIFFICULTY_RANGE`].
///
/// Rounded back onto the step, so that a key press and a slider drag land on the same numbers: without it
/// `0.1 + 0.05 + 0.05 …` walks off into 0.30000000000000004 and the file is written with a number the
/// rider never chose.
pub fn stepped_difficulty(current: f64, steps: i32) -> f64 {
    let moved = (current + f64::from(steps) * DIFFICULTY_STEP)
        .clamp(DIFFICULTY_RANGE.0, DIFFICULTY_RANGE.1);
    (moved / DIFFICULTY_STEP).round() * DIFFICULTY_STEP
}

impl Default for Difficulty {
    fn default() -> Self {
        Self { scale: 1.0 }
    }
}

/// Which surface the ride is on — the three the start screen offers.
///
/// It is not cosmetics: the surface is what the ride *costs*. A route file already
/// says `gravel_biking` or `mtb` in its `<type>`; the choice here is the rider's,
/// because the file is not always right and not every file has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceKind {
    Street,
    Gravel,
    Mtb,
}

impl SurfaceKind {
    /// In the order the start screen shows them.
    pub const ALL: [Self; 3] = [Self::Street, Self::Gravel, Self::Mtb];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Street => "street",
            Self::Gravel => "gravel",
            Self::Mtb => "mtb",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "street" | "road" => Some(Self::Street),
            "gravel" => Some(Self::Gravel),
            "mtb" | "mountain" | "offroad" => Some(Self::Mtb),
            _ => None,
        }
    }
}

/// Which view a ride is shown in.
///
/// Chosen on the home screen before the ride and switchable in it (`v`), because the answer to "what do I
/// want to look at for the next hour" is not the same on a climb as on a long flat, and it is not the same
/// for a rider who has a real place to look at and one who has a generated line.
///
/// A view that needs a *place* is not offered on a ride that has none: a built-in profile's track is a
/// straight line with no coordinates behind it, so a map of it would be a picture of nothing. That is the
/// whole reason this is a choice with a rule rather than a list of toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum View {
    /// The map: the route's own place, the profile strip's playhead walking it.
    #[default]
    Map,
    /// The distance bar: the ride as one line with its kilometres, which is what a profile has instead of a
    /// place — and a perfectly good way to watch a route, too.
    Line,
    /// The arcade floor: a cabinet's neon lines running under the rider, a sign every five kilometres.
    Arcade,
    /// The glider: a side-scroller whose wing is the rider's power — over the target climbs, under it sinks, and
    /// every 250 m a gate to fly through. A missed gate costs the streak, never the ride.
    ///
    /// The former name, `bird`, is still read: a `[ui] view` written before the view was renamed names it that
    /// way, and a stored choice that stops parsing is a rider's ride opening in the wrong view.
    #[serde(alias = "bird")]
    Glider,
    /// The graph: the ride's own power, heart rate and cadence as lines over time — the watts drawn
    /// strongest. A view that shows the *shape* of the effort rather than a place or an amusement: what it
    /// answers is "how hard have I been going", which nothing else on the screen does while the ride runs.
    Graph,
}

impl View {
    /// Every view, in the order the home screen offers them.
    pub const ALL: [View; 5] = [
        View::Map,
        View::Line,
        View::Arcade,
        View::Glider,
        View::Graph,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Map => "map",
            Self::Line => "line",
            Self::Arcade => "arcade",
            Self::Glider => "glider",
            Self::Graph => "graph",
        }
    }

    /// What the home screen and the ride call it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Map => "Map",
            Self::Line => "Distance",
            Self::Arcade => "Arcade",
            Self::Glider => "Glider",
            Self::Graph => "Graph",
        }
    }

    /// Whether this view needs the route to be a place.
    pub fn needs_place(self) -> bool {
        matches!(self, Self::Map)
    }

    /// The view a ride of this kind is actually shown in: the chosen one, or the nearest thing that works on
    /// it.
    ///
    /// A ride with no place behind it cannot be drawn as a map (the screen's own reason: a session has no
    /// place), and a **workout** — a load prescribed over time — has no road under it either, so the graph is
    /// the one view that means anything for it. What falls back is a fallback: the choice itself is not
    /// rewritten, so picking a route again brings the rider's own view back.
    pub fn for_ride(self, has_place: bool, workout: bool) -> Self {
        if self.reachable(has_place, workout) {
            return self;
        }
        if workout { Self::Graph } else { Self::Line }
    }

    /// Can a ride of this kind be shown in this view at all?
    ///
    /// One question with one answer, asked by the home screen's chips and by `v` in the ride, so that what
    /// the screen offers and what the key does cannot drift apart.
    pub fn reachable(self, has_place: bool, workout: bool) -> bool {
        if workout {
            // A workout has neither a place nor a road: only the graph draws something true about it.
            return self == Self::Graph;
        }
        !self.needs_place() || has_place
    }

    /// The next view the rider can actually reach from this one — what `v` in the ride does.
    pub fn next(self, has_place: bool, workout: bool) -> Self {
        let all: Vec<View> = Self::ALL
            .into_iter()
            .filter(|view| view.reachable(has_place, workout))
            .collect();
        let at = all.iter().position(|view| *view == self).unwrap_or(0);
        all[(at + 1) % all.len()]
    }
}

impl std::str::FromStr for View {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|view| view.as_str().eq_ignore_ascii_case(text.trim()))
            .ok_or(())
    }
}

/// How the surface's rolling resistance reaches the trainer.
///
/// `Grade` adds it as a constant gradient — `crr = 0.012` becomes `+1.2 %` — which
/// is the channel this app has *seen* the trainer obey. `Crr` puts it in FTMS's own
/// rolling-resistance field instead, as the specification says; whether the trainer
/// honours that field is not something this app can verify from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceMode {
    Grade,
    Crr,
}

impl SurfaceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grade => "grade",
            Self::Crr => "crr",
        }
    }
}

/// Rolling resistance per surface, as the coefficient the rider would recognise:
/// `0.005` asphalt, `0.012` gravel, `0.020` knobbly off-road.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceCrr {
    pub street: f64,
    pub gravel: f64,
    pub mtb: f64,
}

impl Default for SurfaceCrr {
    fn default() -> Self {
        Self {
            street: 0.005,
            gravel: 0.012,
            mtb: 0.020,
        }
    }
}

/// What surface this rider is on, and what each surface costs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Surface {
    /// The surface the ride starts on; `--surface` overrides it, and the start
    /// screen offers all three without writing anything back to this file.
    pub kind: SurfaceKind,
    pub mode: SurfaceMode,
    pub crr: SurfaceCrr,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            kind: SurfaceKind::Gravel,
            mode: SurfaceMode::Grade,
            crr: SurfaceCrr::default(),
        }
    }
}

impl Surface {
    pub fn crr_of(&self, kind: SurfaceKind) -> f64 {
        match kind {
            SurfaceKind::Street => self.crr.street,
            SurfaceKind::Gravel => self.crr.gravel,
            SurfaceKind::Mtb => self.crr.mtb,
        }
    }

    /// The rolling resistance of the surface this ride is on.
    pub fn current_crr(&self) -> f64 {
        self.crr_of(self.kind)
    }

    /// The constant gradient a `crr` is worth, in percent — the force is the same
    /// (`crr · m · g` is `grade · m · g` when `grade = crr`).
    pub fn grade_pct_of(crr: f64) -> f64 {
        100.0 * crr
    }

    /// What a ride on `kind` is scaled with. `difficulty` is already resolved (the
    /// config's `[difficulty] scale`, `--difficulty`, or the start screen's `+`/`-`).
    ///
    /// In `Grade` mode the surface rides as a constant gradient; in `Crr` mode it goes
    /// into the FTMS frame instead and adds *no* gradient — never both, or the trainer
    /// would count the same resistance twice.
    pub fn resistance(&self, kind: SurfaceKind, difficulty: f64) -> crate::ride::Resistance {
        let surface_pct = match self.mode {
            SurfaceMode::Grade => Self::grade_pct_of(self.crr_of(kind)),
            SurfaceMode::Crr => 0.0,
        };
        crate::ride::Resistance {
            difficulty,
            surface_pct,
            // The gear is the app's own business (the trainer does not take our ratios), so a
            // surface never carries one.
            gear_pct: 0.0,
        }
    }

    /// The rolling resistance the FTMS frame carries for a ride on `kind`.
    pub fn crr_for_trainer(&self, kind: SurfaceKind) -> f64 {
        match self.mode {
            // The surface rides as an extra gradient, so the frame keeps the baseline
            // `[trainer.sim] crr` every ride so far has used.
            SurfaceMode::Grade => self.crr.street,
            SurfaceMode::Crr => self.crr_of(kind),
        }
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
    /// The rider's own bike, in metres of ground per crank turn — the number a gear is
    /// compared against in the log, so "too fast" has a size. `0` switches the hint off.
    ///
    /// Measured the same way as the trainer's: `speed / cadence` over an outdoor file of the
    /// same rider (5.5 m for a gravel bike at a touring pace).
    pub bike_m: f64,
    /// The trainer's implied wheel, in metres: what one unit of gear ratio is worth as
    /// ground per crank turn. Metres per turn = gear ratio × this.
    ///
    /// It is the one empirical constant in the virtual drivetrain, and it is what makes a
    /// gear choosable by feel: measured on this rider's KICKR CORE (gear 13/24 = ratio 2.61
    /// gave 7.11 m per crank turn at 24 km/h and 58 rpm, so 2.72). A real gravel bike is
    /// around 2.1, which is the number to aim for if the ride should feel like the bike
    /// outside — see the README.
    pub wheel_m: f64,
    /// Run the `RideOn` handshake and set the start gear on connect.
    pub send_on_connect: bool,
    /// Which Zwift Click v2 shell to connect.
    pub pucks: PuckMode,
    /// Extra gradient per gear step, in percent — how a shift is made **felt**.
    ///
    /// The trainer does not apply the gear ratios this app sends (measured 2026-10-31), so a gear is
    /// sent as a constant extra gradient instead: `0.4` makes a step worth 0.4 % of slope, the
    /// starting gear is the neutral point, and `0` leaves the gear as a number in the log only.
    pub gear_resistance_pct: f64,
}

impl Default for Shifting {
    fn default() -> Self {
        Self {
            bike_m: 5.5,
            wheel_m: 2.72,
            // Gear 8 of 24 (ratio 1.68) is a deliberately easy start: the ride
            // begins before a gear can be felt out, and starting in a hard gear
            // is what makes the first minute hurt.
            default_gear: 8,
            send_on_connect: true,
            pucks: PuckMode::default(),
            // Measured against this rider's own calibration: 1.4 % of extra gradient (his gravel
            // setting) cost him 3.1 km/h and 8 rpm, so a gear step of 0.4 % is felt without being
            // a kick. Tune it to taste; the ride logs what each gear is worth.
            gear_resistance_pct: 0.4,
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

/// Which Bluetooth device fills which role, by **address**.
///
/// A device a scan found is remembered by its address rather than its name: the address is what
/// BlueZ needs to reach it without scanning for it again, and a name is neither unique nor always
/// present. An empty value (or a missing key) means "find this one by name", which is how the app
/// looked for its devices before there was a list — so a config written earlier keeps working.
pub type Roles = std::collections::BTreeMap<String, String>;

/// The rider's own hardware that the kernel understands — a handlebar remote.
///
/// Not every button on the bike arrives over BLE. The remote measured for this app
/// ("QXS-001", 2026-10-31) is a **Classic-Bluetooth HID keyboard**: it offers AVRCP,
/// Handsfree and HID over BR/EDR and **no** GATT service at all, so `btleplug` cannot see a
/// single button of it. The desktop pairs it, `hidp` turns it into an ordinary input device
/// and the kernel hands out its key events — which is what [`crate::input`] reads.
///
/// The device is named, not numbered: its event node was `event20` when it was measured and
/// moves with every reconnect, while the name the kernel gives it stays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Devices {
    /// The input device to read for shifting, matched against the kernel's name
    /// (case-insensitive substring). Empty = no remote; the Click pucks are the only shifter.
    pub shifter_name: String,
    /// The key code that shifts up, and the one that shifts down.
    ///
    /// Measured on this remote: its five buttons send `115` volume up, `114` volume down,
    /// `163` next track, `165` previous track and `164` play/pause — the same codes any
    /// media keyboard sends, because that is what the device is. The pair is configured
    /// rather than guessed, since the descriptor declares a whole keyboard template.
    pub shifter_up_key: u16,
    pub shifter_down_key: u16,
    /// Take the input device **exclusively** while the app runs (`EVIOCGRAB`).
    ///
    /// Without it the desktop sees the remote's keys as well, and a shift also moves the
    /// system volume (or skips a track) — the ride would be audible. Grabbing means the
    /// remote belongs to the ride for as long as it runs; the grab ends with the process.
    pub shifter_grab: bool,
    /// Which Bluetooth device does which job — `[devices.roles]`, keyed by role name
    /// ([`crate::ble::Role::as_str`]) and valued with the device's Bluetooth address.
    pub roles: Roles,
}

impl Default for Devices {
    fn default() -> Self {
        Self {
            // Off unless the rider names a device: nothing about a ride should change
            // because a remote happens to be lying on the desk.
            shifter_name: String::new(),
            shifter_up_key: crate::input::VOLUME_UP,
            shifter_down_key: crate::input::VOLUME_DOWN,
            shifter_grab: true,
            // Nothing assigned: the app looks for its devices the way it always did.
            roles: Roles::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub record_gps: bool,
    /// How long a **journal without a sidecar** is kept, in days. `0` keeps them forever.
    ///
    /// A ride that is not saved leaves its journal behind — the raw samples are on disk from the
    /// moment it started, and the README's promise is that nothing is lost *silently*. Those journals
    /// are the one thing in `rides/` that nothing else refers to: the sidecar is the archive's index,
    /// so a journal without one belongs to no listed ride, is offered nowhere, and cannot be turned
    /// into a ride again (the route it was ridden on was never written down). Left alone they
    /// accumulate for good — a hundred and sixteen of them had collected before this existed. The age
    /// is measured from the file's own timestamp, so a ride that is **running** right now (its journal
    /// is seconds old, its sidecar not written until the end) is never a candidate.
    pub keep_orphan_journals_days: u32,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            record_gps: true,
            keep_orphan_journals_days: 30,
        }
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
    /// Which view a ride is shown in; the home screen sets it, and `v` in the ride changes it. `map` falls
    /// back to `line` on a ride with no place behind it (a built-in profile), see [`View::for_ride`].
    pub view: View,
    /// Width of the right-hand column (the "what is ahead" panel).
    pub side_panel_width: f32,
    /// Hold the desktop's idle timer off while a ride is running, so the screen
    /// does not go black mid-ride (see [`crate::awake`]).
    pub keep_awake: bool,
    /// The compact HUD's window, in logical pixels (`T` in the ride view, or `--overlay`).
    /// Small on purpose: it is read at a glance over something else, and the plate fills it
    /// edge to edge — the height is the status line, the row of big numbers with their small
    /// line under it, and the margin the numbers keep from the plate's edge.
    pub overlay_width: f32,
    pub overlay_height: f32,
    /// Let the mouse through to whatever is underneath the HUD. **The whole window, not
    /// just the transparent parts**, and once it is on the HUD's own way back cannot be
    /// clicked any more — `T` is then the way out, and the plate is no longer a drag
    /// handle. Off by default, and set by hand: the settings page deliberately does not
    /// offer it.
    pub overlay_passthrough: bool,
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
            view: View::default(),
            side_panel_width: 340.0,
            // The seven cells on **one** row: 690 px of them at the overlay's own cell floor plus
            // the plate's margin. A narrower default would wrap the seventh to a second row on the
            // very first start, and the HUD is a glance — one row is what it is for.
            overlay_width: 780.0,
            // The one row of numbers and a strip of profile below it. It is the overlay mode's own
            // minimum, deliberately: a default *below* it would be a config the mode has to overrule
            // on every start (the window would open taller than the file says). At 210 the strip gets
            // its full 90 px.
            overlay_height: 210.0,
            overlay_passthrough: false,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Strava {
    /// Whether the ride list offers an upload at all. On by default: the way a rider finds out the app can
    /// upload is the button, and pressing it is what asks for permission.
    pub enabled: bool,
    /// From the API application on Strava's own site (`https://www.strava.com/settings/api`).
    pub client_id: String,
    /// The other half of that pair. It is a credential: it lives in this file and nowhere else — not in a
    /// note, not in a test, not in a commit.
    pub client_secret: String,
    /// The port the local listener binds while the browser is out. The **domain** the registered
    /// application names as its callback domain (`127.0.0.1`) is what has to answer, and the port is free.
    pub redirect_port: u16,
}

impl Default for Strava {
    fn default() -> Self {
        Self {
            enabled: true,
            client_id: String::new(),
            client_secret: String::new(),
            redirect_port: 8731,
        }
    }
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

/// Publishing the ride over MQTT, so Home Assistant can automate around it.
///
/// The app introduces its entities there by discovery (see [`crate::mqtt`]), which is why
/// the only thing this section carries is the connection plus the throttle.
///
/// **The credentials are hand-written here and never touch the settings page.** A password
/// in a config file the user edits himself is one thing; a password typed into a form that
/// then rewrites the whole file (and could end up in a screenshot, a log or a commit) is
/// another. `username` and `password` are therefore written by the user, and the app only
/// ever reads them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mqtt {
    /// Publish at all. Off by default: an app that talks to a broker unasked is a surprise.
    pub enabled: bool,
    pub broker: String,
    pub port: u16,
    /// Prefix of every topic this app owns.
    pub base_topic: String,
    /// Seconds between two state messages. The ride loop runs in milliseconds, the broker
    /// and Home Assistant's recorder do not.
    pub interval_s: f64,
    pub username: String,
    pub password: String,
}

impl Default for Mqtt {
    fn default() -> Self {
        Self {
            enabled: false,
            broker: "localhost".to_string(),
            port: 1883,
            base_topic: "rustbike".to_string(),
            interval_s: 1.0,
            username: String::new(),
            password: String::new(),
        }
    }
}

/// The fan the app drives by itself.
///
/// The same watt curve and the same rules the Home Assistant automation in [`docs/home-assistant.md`] uses,
/// brought into the app for the riders who have no Home Assistant: watts into bands, a band into a speed, and
/// the ride's own state deciding when the fan runs at all. That automation's **second** curve, the ridden
/// speed, has no counterpart here — this fan follows the watts. The one thing the app does *not* do is talk to
/// a broker — this is the app holding the fan's own Bluetooth link, see [`crate::ble::fan`].
///
/// Three things about a fan make the shape of this: it is a machine with a motor, so letting it follow
/// every wobble of the watts would make it hum up and down all ride (`hold_secs`); it has no idea what a
/// ride is, so somebody has to switch it off (`off_when_idle`); and its own remote stays usable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fan {
    /// Drive the assigned fan at all. A fan is driven when a `fan` role in `[devices.roles]` names its
    /// address — with no fan assigned this setting has nothing to act on.
    pub enabled: bool,
    /// How long a band has to stand before the fan follows it, in seconds. The damping of the watt
    /// wobble: five seconds is what the automation uses.
    pub hold_secs: f64,
    /// Switch the fan off when the ride is over, before it starts, and while nobody pedals.
    ///
    /// A ride that is only *paused* leaves the fan where it is: someone who stops for a drink does not
    /// want to lose the airflow.
    pub off_when_idle: bool,
    /// The bands, as `[watts, percent]` pairs, lowest first: the highest band whose watts are reached
    /// wins. Below the first band's watts the fan is off; above the last band is the last band's speed.
    pub curve: Vec<[f64; 2]>,
}

impl Default for Fan {
    fn default() -> Self {
        Self {
            enabled: true,
            hold_secs: 5.0,
            off_when_idle: true,
            // The automation's six bands, unchanged (10/50/100/150/200/250 W -> 15/25/40/60/80/100 %).
            curve: vec![
                [10.0, 15.0],
                [50.0, 25.0],
                [100.0, 40.0],
                [150.0, 60.0],
                [200.0, 80.0],
                [250.0, 100.0],
            ],
        }
    }
}

impl Fan {
    /// The speed this many watts ask for, or `None` below the first band (the fan's business is to be
    /// off, then).
    ///
    /// The bands are walked as they are given and the highest one reached wins, so a curve a rider typed
    /// out of order still does something sensible instead of being an error to read at the roadside.
    pub fn speed_for(&self, watts: f64) -> Option<u8> {
        let mut speed: Option<u8> = None;
        for [band_watts, percent] in &self.curve {
            if watts >= *band_watts {
                speed = Some(percent.round().clamp(1.0, 100.0) as u8);
            }
        }
        speed
    }

    /// The curve the way the template writes it.
    pub fn curve_toml(&self) -> String {
        let bands: Vec<String> = self
            .curve
            .iter()
            .map(|[watts, percent]| format!("[{watts}, {percent}]"))
            .collect();
        format!("[{}]", bands.join(", "))
    }
}

#[cfg(test)]
mod tests {

    /// The difficulty moves in steps and stops where the range says — on every surface that edits it
    /// (the start screen's slider, its keys, the settings page), because they all read the same pair.
    #[test]
    fn the_difficulty_steps_and_stops_at_the_shared_bounds() {
        assert!((stepped_difficulty(1.0, 1) - 1.05).abs() < 1e-12);
        assert!((stepped_difficulty(1.0, -2) - 0.9).abs() < 1e-12);
        // A walk up from the bottom stays on the grid instead of drifting into 0.30000000000000004.
        let mut value = DIFFICULTY_RANGE.0;
        for _ in 0..4 {
            value = stepped_difficulty(value, 1);
        }
        assert!(
            (value - 0.3).abs() < 1e-12,
            "the steps stay on the grid: {value}"
        );
        // The ends, which are the numbers the screens share.
        assert_eq!(
            stepped_difficulty(DIFFICULTY_RANGE.1, 3),
            DIFFICULTY_RANGE.1
        );
        assert_eq!(
            stepped_difficulty(DIFFICULTY_RANGE.0, -3),
            DIFFICULTY_RANGE.0
        );
        // A value written by hand, off the grid, lands on it rather than creating a fourth decimal.
        assert!((stepped_difficulty(1.13, 0) - 1.15).abs() < 1e-12);
    }

    use super::*;

    /// A `[fan]` block that holds *only* what a rider changed has to load.
    ///
    /// The settings page writes one line per key it changed, so the first time a rider sets a fan level the
    /// file gets a section with a single key in it — and every other section of this file is `#[serde(default)]`
    /// for exactly that reason. Without it the app refused to start with `missing field \`enabled\``, which is
    /// how this was reported.
    #[test]
    fn a_fan_section_with_only_a_curve_loads() {
        let dir = std::env::temp_dir().join(format!("rustbike-fan-partial-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("config.toml");
        std::fs::write(&path, "[fan]\ncurve = [[10, 15], [300, 100]]\n").expect("the partial file");

        let config = Config::load(&path).expect("a partial fan section loads");
        assert_eq!(config.fan.curve, vec![[10.0, 15.0], [300.0, 100.0]]);
        assert!(
            config.fan.enabled,
            "the keys that are not there keep their default"
        );
        assert_eq!(config.fan.hold_secs, 5.0);
        assert!(config.fan.off_when_idle);
    }

    /// A curve written through the config's own writer comes back as the same bands — the one thing a
    /// page that edits levels must not get wrong, since the file is what the next start reads.
    #[test]
    fn a_curve_written_through_the_writer_reads_back_the_same() {
        let dir = std::env::temp_dir().join(format!("rustbike-fan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("config.toml");
        let mut config = Config::default();
        Config::ensure_file(&path).expect("the template");

        config.fan.curve = vec![[120.0, 55.0], [300.0, 100.0]];
        config.fan.hold_secs = 3.0;
        Config::set_values(
            &path,
            &[
                ("fan", "hold_secs", Setting::Num(config.fan.hold_secs)),
                ("fan", "curve", Setting::Toml(config.fan.curve_toml())),
            ],
        )
        .expect("the writer works");

        let read = Config::load(&path).expect("still loads");
        assert_eq!(read.fan.curve, config.fan.curve);
        assert_eq!(read.fan.hold_secs, 3.0);
    }

    /// The default curve is the Home Assistant automation's, number for number: the two are the same
    /// promise, and a rider who switches from one to the other should not feel a step.
    #[test]
    fn the_default_curve_is_the_automations() {
        let fan = Fan::default();
        assert_eq!(
            fan.speed_for(4.0),
            None,
            "below the first band the fan is off"
        );
        assert_eq!(fan.speed_for(10.0), Some(15));
        assert_eq!(fan.speed_for(60.0), Some(25));
        assert_eq!(fan.speed_for(120.0), Some(40));
        assert_eq!(fan.speed_for(160.0), Some(60));
        assert_eq!(fan.speed_for(210.0), Some(80));
        assert_eq!(fan.speed_for(260.0), Some(100));
        assert_eq!(
            fan.speed_for(400.0),
            Some(100),
            "the top band is the top speed"
        );
    }

    /// A curve a rider typed himself is walked as it is given, and a nonsense speed is clamped rather
    /// than sent: nobody wants a 300 % command on a fan.
    #[test]
    fn a_hand_written_curve_is_walked_and_clamped() {
        let fan = Fan {
            curve: vec![[50.0, 0.0], [100.0, 250.0]],
            ..Fan::default()
        };
        assert_eq!(fan.speed_for(40.0), None);
        assert_eq!(
            fan.speed_for(60.0),
            Some(1),
            "0 % is clamped to the lowest speed"
        );
        assert_eq!(fan.speed_for(150.0), Some(100), "and 250 % to the highest");
    }

    /// The credentials are the user's: hand-written into the file, and they have to survive
    /// every write the app does afterwards (another setting, a new HUD size, anything).
    #[test]
    fn a_hand_written_mqtt_password_survives_a_write() {
        let dir = std::env::temp_dir().join(format!("rustbike-mqtt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("config.toml");
        let mut text = Config::template();
        text = text.replace("username = \"\"", "username = \"bike\"");
        text = text.replace("password = \"\"", "password = \"secret-from-hand\"");
        std::fs::write(&path, &text).expect("write the hand-edited file");

        let before = Config::load(&path).expect("loads");
        assert!(before.mqtt.username == "bike" && before.mqtt.password == "secret-from-hand");
        assert!(!before.mqtt.enabled, "off unless asked for");

        // The app writes an unrelated setting...
        Config::set_values(&path, &[("ui", "text_scale", Setting::Num(1.4))])
            .expect("the writer works");

        // ...and the credentials are still there, byte for byte.
        let after = Config::load(&path).expect("still loads");
        assert_eq!(after.mqtt.username, "bike");
        assert_eq!(after.mqtt.password, "secret-from-hand");
        assert_eq!(after.ui.text_scale, 1.4, "and the write landed");

        let raw = std::fs::read_to_string(&path).expect("read back");
        assert!(
            raw.contains("password = \"secret-from-hand\""),
            "the password line is untouched in the file"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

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

    /// Writing a value back keeps the file's shape: other lines, indentation and every
    /// comment stay where they are, and the key's own comment travels with it.
    #[test]
    fn setting_a_value_leaves_the_rest_of_the_file_alone() {
        let dir = std::env::temp_dir().join("rustbike-config-set");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        Config::ensure_file(&path).expect("template");

        Config::set_values(
            &path,
            &[
                ("difficulty", "scale", Setting::Num(1.15)),
                ("surface.crr", "gravel", Setting::Num(0.018)),
                ("surface", "kind", Setting::Text("mtb".into())),
            ],
        )
        .expect("writes");

        let text = std::fs::read_to_string(&path).expect("readable");
        // The values are in, the comments survived, and the file still parses.
        let back: Config = toml::from_str(&text).expect("still parses");
        assert!((back.difficulty.scale - 1.15).abs() < 1e-9);
        assert!((back.surface.crr.gravel - 0.018).abs() < 1e-9);
        assert_eq!(back.surface.kind, SurfaceKind::Mtb);
        assert!(text.contains("# 1.0 = original route"), "comment kept");
        assert!(text.contains("[surface.crr]"), "section kept");
        assert!(text.contains("street = 0.005"), "neighbours kept");

        // Running it again is idempotent, and a section the file does not have is added.
        Config::set_values(&path, &[("difficulty", "scale", Setting::Num(1.15))]).expect("again");
        let again: Config = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!((again.difficulty.scale - 1.15).abs() < 1e-9);
        Config::set_values(&path, &[("nonexistent", "key", Setting::Num(3.0))]).expect("added");
        let with_section: Config =
            toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            with_section, again,
            "an unknown section must not change the config"
        );
    }

    /// The first start leaves something to edit, and never overwrites what is there.
    #[test]
    fn the_first_start_writes_the_template_once() {
        let dir = std::env::temp_dir().join("rustbike-config-first-start");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        assert!(!path.exists());

        Config::ensure_file(&path).expect("writes the template");
        let text = std::fs::read_to_string(&path).expect("readable");
        let back: Config = toml::from_str(&text).expect("the template parses");
        assert_eq!(back, Config::default());
        assert!(text.contains("[surface]"), "the surface section is in it");

        // An edited file is left alone: a second start must not undo the rider's work.
        std::fs::write(&path, "[rider]\nweight_kg = 80.0\n").unwrap();
        Config::ensure_file(&path).expect("nothing to do");
        let edited = Config::load(&path).expect("loads");
        assert_eq!(edited.rider.weight_kg, 80.0);
    }

    /// The surface is what the ride costs, and the two ways of charging for it are
    /// mutually exclusive: the gradient term *or* the FTMS frame, never both.
    #[test]
    fn the_surface_turns_a_crr_into_resistance() {
        let surface = Surface::default();
        assert_eq!(surface.kind, SurfaceKind::Gravel);
        assert_eq!(surface.mode, SurfaceMode::Grade);

        // Gravel at difficulty 1.0: crr 0.012 rides as +1.2 % constant.
        let gravel = surface.resistance(SurfaceKind::Gravel, 1.0);
        assert!((gravel.difficulty - 1.0).abs() < 1e-9);
        assert!((gravel.surface_pct - 1.2).abs() < 1e-9);
        // The surface does not care about the difficulty; the two add up.
        let hard = surface.resistance(SurfaceKind::Gravel, 1.5);
        assert!((hard.surface_pct - 1.2).abs() < 1e-9);
        assert!((hard.sent_pct(4.0) - 7.2).abs() < 1e-9, "1.5 x 4 % + 1.2 %");

        // Street costs less, mtb more.
        assert!(surface.resistance(SurfaceKind::Street, 1.0).surface_pct < 1.2);
        assert!(surface.resistance(SurfaceKind::Mtb, 1.0).surface_pct > 1.2);

        // In `Crr` mode the surface goes into the frame instead, and adds no gradient:
        // sending both would make the trainer count the same resistance twice.
        let as_field = Surface {
            mode: SurfaceMode::Crr,
            ..surface
        };
        let resistance = as_field.resistance(SurfaceKind::Mtb, 1.0);
        assert_eq!(resistance.surface_pct, 0.0);
        assert!((as_field.crr_for_trainer(SurfaceKind::Mtb) - 0.020).abs() < 1e-9);
        // In grade mode the frame keeps the baseline the app has always sent.
        assert!((surface.crr_for_trainer(SurfaceKind::Gravel) - surface.crr.street).abs() < 1e-9);
    }

    /// The names on the start screen and `--surface` are the same three, and a name
    /// nobody knows is refused rather than guessed at.
    #[test]
    fn surface_names_round_trip_and_reject_nonsense() {
        for kind in SurfaceKind::ALL {
            assert_eq!(SurfaceKind::from_name(kind.as_str()), Some(kind));
        }
        assert_eq!(SurfaceKind::from_name(" MTB "), Some(SurfaceKind::Mtb));
        assert_eq!(SurfaceKind::from_name("road"), Some(SurfaceKind::Street));
        assert_eq!(SurfaceKind::from_name("swimming"), None);
    }

    /// The HUD's size goes into the config under `[ui]`: the keys the code writes have to be the
    /// ones the template carries, and the value has to come back out of the file.
    #[test]
    fn the_hud_size_is_written_back_under_ui() {
        let dir = std::env::temp_dir().join("rustbike-config-overlay-size");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        Config::ensure_file(&path).expect("template");

        Config::set_values(
            &path,
            &[
                ("ui", "overlay_width", Setting::Num(700.0)),
                ("ui", "overlay_height", Setting::Num(150.0)),
            ],
        )
        .expect("writes");

        let text = std::fs::read_to_string(&path).expect("readable");
        let back: Config = toml::from_str(&text).expect("parses");
        assert_eq!(back.ui.overlay_width, 700.0);
        assert_eq!(back.ui.overlay_height, 150.0);
        // In place: the template's own comment stays with the value it describes.
        assert!(text.contains("overlay_width = 700"), "{text}");
    }

    /// The view is a stored choice like the surface: written by name, read back by name, and a file that
    /// predates it keeps the default (`map`) instead of refusing to load.
    #[test]
    fn the_view_round_trips_and_defaults_to_the_map() {
        let config: Config = toml::from_str("[ui]\nview = \"arcade\"\n").expect("the view parses");
        assert_eq!(config.ui.view, View::Arcade);
        assert_eq!(config.ui.view.as_str(), "arcade");
        let old: Config =
            toml::from_str("[ui]\ntext_scale = 1.4\n").expect("a file without a view");
        assert_eq!(
            old.ui.view,
            View::Map,
            "a config written before the view existed opens on the map"
        );
        assert_eq!("line".parse::<View>(), Ok(View::Line));
        assert_eq!("graph".parse::<View>(), Ok(View::Graph), "the new view");
        assert!("outrun".parse::<View>().is_err(), "no invented views");
        let renamed: Config =
            toml::from_str("[ui]\nview = \"bird\"\n").expect("the view's former name still parses");
        assert_eq!(
            renamed.ui.view,
            View::Glider,
            "a config written before the rename keeps the rider in the view he chose"
        );
        assert_eq!(
            renamed.ui.view.as_str(),
            "glider",
            "and is written back by its name"
        );
    }

    /// The map needs a place behind the route, so a session that has none falls back to the line — and `v`
    /// only ever cycles through what can actually be drawn.
    #[test]
    fn the_map_is_only_offered_where_there_is_a_place() {
        assert_eq!(View::Map.for_ride(true, false), View::Map);
        assert_eq!(View::Map.for_ride(false, false), View::Line);
        assert_eq!(View::Arcade.for_ride(false, false), View::Arcade);
        assert_eq!(
            View::Graph.for_ride(false, false),
            View::Graph,
            "the graph needs no place: it draws the ride's own numbers, not its road"
        );
        assert_eq!(
            View::Map.next(true, false),
            View::Line,
            "with a place, `v` goes map → line"
        );
        assert_eq!(View::Line.next(true, false), View::Arcade);
        assert_eq!(View::Arcade.next(true, false), View::Glider);
        assert_eq!(View::Glider.next(true, false), View::Graph);
        assert_eq!(View::Graph.next(true, false), View::Map, "and round again");
        assert_eq!(
            View::Line.next(false, false),
            View::Arcade,
            "without a place, the map is skipped"
        );
        assert_eq!(View::Arcade.next(false, false), View::Glider);
        assert_eq!(View::Glider.next(false, false), View::Graph);
        assert_eq!(
            View::Graph.next(false, false),
            View::Line,
            "and round again without ever meeting the map"
        );
    }

    /// A **workout** is a load prescribed over time: no place, no road, no gradient. The graph is the one view
    /// that draws something true about it, so every other one falls back to it and `v` has nowhere else to go.
    #[test]
    fn a_workout_is_drawn_as_the_graph_and_nowhere_else() {
        for view in View::ALL {
            assert_eq!(
                view.reachable(true, true),
                view == View::Graph,
                "{view:?} on a workout"
            );
            assert_eq!(
                view.for_ride(true, true),
                View::Graph,
                "{view:?} on a workout falls back to the graph"
            );
            assert_eq!(
                view.next(true, true),
                View::Graph,
                "`v` on a workout has nowhere to go from {view:?}"
            );
            // And the graph is *chosen* as it stands: no fallback, so the screen's line can say "this is the
            // view it has" rather than "this is what it cannot draw".
            assert!(View::Graph.reachable(true, true));
        }
        // A plain ride with no place is unchanged by all of this: it still cycles through four views.
        assert_eq!(View::Line.next(false, false), View::Arcade);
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

    /// The `[devices]` block has to be in the template, and it has to name the codes:
    /// a rider cannot guess that "next track" is 163, and the file is the only place the
    /// two codes are written down. The whole block also has to parse back into the defaults,
    /// or the first start writes a file the second start refuses.
    #[test]
    fn the_template_carries_the_device_keys_and_they_parse_back() {
        let text = Config::template();
        for line in [
            "[devices]",
            "shifter_name = \"\"   # input device name (substring); empty = Click pucks only",
            "shifter_up_key = 115",
            "shifter_down_key = 114",
            "shifter_grab = true",
        ] {
            assert!(text.contains(line), "missing from the template: {line}");
        }
        let back: Config = toml::from_str(&text).expect("the template parses");
        assert_eq!(back.devices, Devices::default());
        // And the feature is off until a device is named: a ride must not change because a
        // remote happens to be lying on the desk.
        assert!(back.devices.shifter_name.is_empty());
    }
}
