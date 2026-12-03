//! The settings page: the constants a rider changes once, on the screen where they pick a route.
//!
//! The config file stays the honest home of these numbers — they survive, they keep their comments,
//! and a hand-edited setup keeps working — but a rider should not have to open an editor to change
//! his weight. So this page edits a **draft** of the config and writes back **only what changed**,
//! through the same in-place writer the tuned resistance and the HUD's size use: the file keeps its
//! shape and its comments, and an untouched page writes nothing at all.
//!
//! What belongs here is what a rider changes: himself, what the ride costs, how it is displayed, the
//! gearing the trainer is told about, and where routes come from. Not the tile server, the BLE match
//! strings or the Strava client — those are file-and-forget.

use std::path::PathBuf;

use egui::{RichText, Ui};

use crate::config::{Config, Setting};
use crate::ui::style::TITLE_PT;

/// What the page wants the window to do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    None,
    /// Back to the home screen.
    Back,
    /// Quit (the same as on the home screen).
    Quit,
    /// Import new routes out of the configured directory.
    ///
    /// The page does not import itself: the library belongs to the screen that owns this page, so the
    /// page only *asks* — which is what keeps one owner for the files and one place the answer is
    /// printed.
    Import,
    /// Put the shipped routes back that are missing.
    ///
    /// The same shape as the import: the page asks, the screen owns the folder and answers in a box. What
    /// made it necessary is the one thing deleting a shipped route costs — it does not come back on its own.
    Restore,
    /// The rider pressed *Save* on the page's foot.
    ///
    /// The page does not answer by itself either: **the answer to a save is a box**, and a box belongs to
    /// the screen that owns this page — [`crate::ui::dialog::Dialog::keys`] has to take `enter`/`escape`
    /// out of the frame *before* the page behind it is drawn, which is not something a page can do for
    /// itself. So the page only *asks*, the screen calls [`SettingsScreen::save`] and shows what came
    /// back — the same shape as the import above, and both ways to save (`s` and the button) end in that
    /// one call.
    Save,
}

/// How long a key capture waits for a press. Generous on purpose: the rider reads the button's
/// name on the screen and then reaches for the handlebar.
const LEARN_WINDOW: std::time::Duration = std::time::Duration::from_secs(20);

/// Which of the two codes a capture is teaching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LearnDirection {
    Up,
    Down,
}

impl LearnDirection {
    fn word(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
        }
    }
}

/// A key capture in progress: the next press on the remote's node becomes the code.
///
/// The page cannot lean on a ride's reader — there is no ride here — so it opens the device
/// itself, and **exclusively** for the same reason a ride does: teaching the app a button must
/// not also turn the system's volume down. The grab lasts exactly as long as the capture: the
/// reader thread owns the open device and ends when the receiver is dropped, which happens when
/// this struct goes away.
///
/// A media remote sends the same codes a keyboard does, so there is no way to tell a rider
/// "press the button whose code is 163" — they press it and the app takes the number.
struct Learn {
    direction: LearnDirection,
    events: std::sync::mpsc::Receiver<crate::input::KeyEvent>,
    started: std::time::Instant,
    /// Let the reader go when the capture ends.
    ///
    /// The node is opened **exclusively** here (that is the point — the page waits for the remote's
    /// own key), so a capture that is cancelled without a key press would keep the node open: the
    /// reader thread only ends when the *next* key arrives, and until then every other reader is
    /// refused with "held by another process". Same rule as [`crate::input::Remote`].
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Learn {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The groups the page is made of, in the order its menu lists them — **one picked at a time**.
///
/// The page was one long form with all ten of them under each other: a rider scrolled through it to find
/// the one thing he came for, and the scroll bar he scrolled with is the line the form ran into. One group
/// at a time fits the window beside the menu, so no bar is needed to reach any of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Rider,
    Costs,
    Display,
    Gearing,
    Devices,
    Remote,
    Fan,
    Strava,
    Routes,
    Mqtt,
}

impl Group {
    /// Every group, in the menu's own order.
    const ALL: [Group; 10] = [
        Group::Rider,
        Group::Costs,
        Group::Display,
        Group::Gearing,
        Group::Devices,
        Group::Remote,
        Group::Fan,
        Group::Strava,
        Group::Routes,
        Group::Mqtt,
    ];

    /// What the menu calls it, and the heading over its rows. It is the **heading the page used before the
    /// split**, so nothing a rider read is gone — and one owner for the words, or a menu item and a heading
    /// could come to disagree about what an group is called.
    fn title(self) -> &'static str {
        match self {
            Group::Rider => "RIDER",
            Group::Costs => "WHAT THE RIDE COSTS",
            Group::Display => "DISPLAY",
            Group::Gearing => "GEARING",
            Group::Devices => "BLUETOOTH DEVICES",
            Group::Remote => "HANDLEBAR REMOTE",
            Group::Fan => "FAN",
            Group::Strava => "STRAVA",
            Group::Routes => "ROUTES",
            Group::Mqtt => "MQTT (HOME ASSISTANT)",
        }
    }

    /// The group `delta` places on from this one, with the **ends kept**: a menu whose first entry follows
    /// its last has lost the one thing a list of ten says, which is where it begins.
    fn step(self, delta: i32) -> Group {
        let index = Group::ALL.iter().position(|it| *it == self).unwrap_or(0) as i32;
        let last = Group::ALL.len() as i32 - 1;
        Group::ALL[(index + delta).clamp(0, last) as usize]
    }
}

/// What the groups ask for while they are drawn, applied **after** the frame's form is laid out.
///
/// A row borrows the draft while it is built (`row(ui, label, |ui| …)`), so assigning a device or starting a
/// scan in the middle of one would borrow it twice: the groups collect what they want and the page does it
/// once the form is off its hands.
#[derive(Debug)]
struct Asked {
    /// The *Bluetooth devices* group wants a scan.
    start_scan: bool,
    /// A device and the purpose that was pressed for it (`None` = take the purpose away).
    pick: Option<(String, Option<Purpose>)>,
    /// The action one of the rows itself asks for (import, restore the shipped routes).
    action: SettingsAction,
    /// The *Fan* group wants one more level of its curve.
    add_level: bool,
    /// The *Fan* group wants the level at this index dropped.
    drop_level: Option<usize>,
}

impl Default for Asked {
    fn default() -> Self {
        Self {
            start_scan: false,
            pick: None,
            action: SettingsAction::None,
            add_level: false,
            drop_level: None,
        }
    }
}

/// The page's state: the config as opened, the rider's edits, and what the last save said.
pub struct SettingsScreen {
    /// The rider's edits. Everything the page writes comes from here.
    draft: Config,
    /// What the file said when the page was opened: only differences from this are written.
    original: Config,
    path: PathBuf,
    status: Option<String>,
    /// Whether that status is a **fault**.
    ///
    /// The difference keeps the foot honest: a fault stays until the rider does something about it, while
    /// a "saved …" is about a moment the next edit has already overtaken — so the unsaved reminder takes
    /// its place as soon as the draft moves again ("ändere ich wieder was bleibt der text aber so stehen
    /// => bitte den Status immer korrekt anzeigen").
    status_fault: bool,
    /// How tall the foot of the page was last time it was drawn — the shared settle check
    /// ([`crate::ui::style::foot_panel`]) reads it.
    foot_height: f32,
    /// The machine's own input devices, as the DEVICES section offers them.
    ///
    /// Read when the page is opened and on `rescan`, not per frame: the list is a file of its own
    /// (`/proc/bus/input/devices`) and a form redraws sixty times a second.
    input_devices: Vec<crate::input::InputDevice>,
    /// A key capture, while one is running (`Learn`).
    learn: Option<Learn>,
    /// What the chosen remote would do right now, and the name it was decided for.
    ///
    /// Kept with its name so the page recomputes it when the *choice* changes rather than on every
    /// frame: the verdict costs an `open` with an exclusive grab ([`crate::input::readiness`]), and
    /// sixty of those a second are not a display, they are a fight over the device.
    shifter_state: (String, crate::input::Readiness),
    /// The Bluetooth scan the rider asked for on this page.
    ///
    /// One bounded run per press of *scan* (`crate::ble::scan`), started here because this page has no
    /// session: the session's worker owns the adapter for the length of a ride, and a settings page that
    /// borrowed it would fight the ride for the radio. `None` = nothing is running.
    scan: Option<crate::ble::scan::Scan>,
    /// What that scan has found, in the order the devices appeared.
    found: Vec<crate::ble::DeviceInfo>,
    /// What the last scan came to, as the page says it.
    scan_note: Option<String>,
    /// How the Strava connection stands, as the STRAVA group reports it.
    ///
    /// Read when the page is **opened**, like the library count and the input devices: a token is a file,
    /// and this form redraws sixty times a second. Nothing on this page changes it either — an upload that
    /// found no token closes the page and puts its own box up (`StartScreen::ask_to_authorize`), so by the
    /// time the page is next up the state is re-read.
    strava: crate::strava::Connection,
    /// How many routes the library holds, as the ROUTES group reports it.
    ///
    /// Read when the page is opened and after an import
    /// ([`SettingsScreen::refresh_library_count`]) — never per frame: it looks at the library directory,
    /// and a form redraws sixty times a second.
    library_count: usize,
    /// Whether this desktop offers a file dialog at all ([`crate::pick::portal_available`]).
    ///
    /// Decided once, with the page: it is a question about the machine, not about the frame — and it is
    /// asked so that the import button can say why it cannot work here instead of doing nothing.
    portal: bool,
    /// Which group is on show, picked in the menu on the left.
    ///
    /// Kept for the life of the page and **not** written to the config: which group a rider last looked at
    /// is a fact about a moment, not a setting — and a page that opened on the last one edited would hide
    /// the first thing the manual's *Settings* page names.
    group: Group,
}

impl SettingsScreen {
    pub fn new(config: &Config, path: &std::path::Path) -> Self {
        Self {
            draft: config.clone(),
            original: config.clone(),
            path: path.to_path_buf(),
            status: None,
            status_fault: false,
            foot_height: 0.0,
            input_devices: crate::input::read(),
            learn: None,
            shifter_state: (
                config.devices.shifter_name.clone(),
                crate::input::readiness(&crate::input::read(), &config.devices.shifter_name),
            ),
            scan: None,
            found: Vec::new(),
            scan_note: None,
            strava: crate::strava::connection(&crate::strava::Client::from_config(config)),
            library_count: crate::library::count_routes(&config.data_dir().join("routes")),
            portal: crate::pick::portal_available(),
            group: Group::Rider,
        }
    }

    /// The config as the page has it now, so the route list can pick up what was saved.
    pub fn config(&self) -> &Config {
        &self.draft
    }

    /// Whether anything was changed but not saved yet.
    pub fn unsaved(&self) -> bool {
        !self.changed().is_empty()
    }

    /// Start a scan for the Bluetooth list.
    ///
    /// The list is cleared first: what a rider sees after pressing *scan* has to be what is in range
    /// **now**, not what was in range five minutes ago — a device that went away would otherwise stay
    /// on the page looking connectable.
    fn start_scan(&mut self) {
        self.found.clear();
        self.scan_note = None;
        let config = crate::ble::ble_config(&self.draft);
        let seconds = config.scan_timeout.as_secs();
        self.scan = Some(crate::ble::scan::Scan::start(&config));
        println!("scanning for Bluetooth devices ({seconds} s) …");
    }

    /// Follow the scan the rider started: this is where its devices arrive.
    fn poll_scan(&mut self) {
        let Some(scan) = self.scan.as_mut() else {
            return;
        };
        let mut finished = false;
        for said in scan.poll() {
            match said {
                crate::ble::scan::Found::Device(device) => {
                    // A device announces itself again and again; the list is by address, so a second
                    // appearance updates the row it is about instead of adding one.
                    match self
                        .found
                        .iter_mut()
                        .find(|seen| seen.address == device.address)
                    {
                        Some(seen) => *seen = *device,
                        None => self.found.push(*device),
                    }
                }
                crate::ble::scan::Found::Finished { count } => {
                    self.scan_note = Some(match count {
                        0 => "nothing in range".to_string(),
                        1 => "1 device in range".to_string(),
                        many => format!("{many} devices in range"),
                    });
                    finished = true;
                }
                crate::ble::scan::Found::Failed(message) => {
                    // No adapter, no permission, no bluetoothd: said on the page, because "the button
                    // did nothing" is the one report this page must never produce.
                    self.scan_note = Some(message);
                    finished = true;
                }
            }
        }
        if finished {
            self.scan = None;
        }
    }

    /// Give a device a purpose, or take its purpose away again (`None`).
    ///
    /// One device serves one purpose: an address is removed from every other purpose's line first, so
    /// the file can never say that the trainer and the strap are the same device.
    fn assign(&mut self, address: &str, role: Option<Purpose>) {
        for (other, _) in PURPOSES {
            let key = other.key();
            let already = self
                .draft
                .devices
                .roles
                .get(key)
                .is_some_and(|value| value.trim().eq_ignore_ascii_case(address));
            if already {
                self.draft.devices.roles.remove(key);
            }
        }
        if let Some(role) = role {
            self.draft
                .devices
                .roles
                .insert(role.key().to_string(), address.to_string());
        }
    }

    /// One level more, above the last one: the same curve carried half a band further.
    ///
    /// The point of the button is the rider who found the fan too weak when he was riding hard — the way
    /// out is a level *above* the top one, and typing it by hand in a TOML array is not a way out.
    fn add_level(&mut self) {
        let next = match self.draft.fan.curve.last() {
            Some([watts, percent]) => [watts + 50.0, percent.min(100.0)],
            None => [50.0, 25.0],
        };
        self.draft.fan.curve.push(next);
    }

    /// Drop one level — the last one is not droppable: a fan with no level is a fan that never runs, and
    /// *that* is what the switch above it is for.
    fn remove_level(&mut self, index: usize) {
        if self.draft.fan.curve.len() > 1 {
            self.draft.fan.curve.remove(index);
        }
    }

    /// Say something in the foot, and say whether it is a fault.
    fn note(&mut self, text: String, fault: bool) {
        self.status = Some(text);
        self.status_fault = fault;
    }

    /// Ask the library directory again how many routes are in it — after an import has put some there.
    ///
    /// The page cannot count them from what it imported: the files land in the library, and a rider who
    /// dropped a file in by hand while the page was open is the same case. One question to the disk
    /// answers both.
    pub fn refresh_library_count(&mut self) {
        self.library_count = crate::library::count_routes(&self.draft.data_dir().join("routes"));
    }

    /// What the foot says under the page's buttons.
    ///
    /// The order is the point: while something is unsaved, *that* is the truth about the page — a "saved
    /// …" from before the last edit would be a line about a state the page is not in any more. A fault is
    /// the exception: the rider has not undone it by typing, so it stays until an action replaces it.
    fn foot_note(&self) -> Option<String> {
        if self.unsaved() && !self.status_fault {
            return Some("unsaved changes - s writes them, esc leaves them alone".to_string());
        }
        self.status.clone()
    }

    /// Decide the chosen device's state again, and remember which name it was decided for.
    fn refresh_shifter_state(&mut self) {
        self.shifter_state = (
            self.draft.devices.shifter_name.clone(),
            crate::input::readiness(&self.input_devices, &self.draft.devices.shifter_name),
        );
    }

    /// Start teaching one of the two codes: the next key the remote sends becomes it.
    ///
    /// Everything that can go wrong here is said on the page rather than swallowed: no device
    /// chosen, a chosen device that is not in the kernel's list, or a node that cannot be
    /// opened (`root:input 0660`). A capture button that silently does nothing is
    /// indistinguishable from a dead remote — the same rule the ride's held-back slope follows.
    fn start_learn(&mut self, direction: LearnDirection) {
        self.learn = None;
        let devices = crate::input::read();
        let Some(device) = crate::input::find(&devices, &self.draft.devices.shifter_name) else {
            self.status =
                Some("choose a shifter device first - it is the name the kernel gives it".into());
            return;
        };
        let (label, node) = (device.name.clone(), device.node());
        let Some(node) = node else {
            self.note(format!("{label} has no event node to read"), true);
            return;
        };
        match crate::input::open(&node, true) {
            Ok(file) => {
                let (sender, events) = std::sync::mpsc::channel();
                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let reader_stop = stop.clone();
                let _ = crate::input::spawn_reader(file, sender, reader_stop);
                self.learn = Some(Learn {
                    direction,
                    events,
                    started: std::time::Instant::now(),
                    stop,
                });
                self.note(
                    format!(
                        "press the {} button on {label} now - the code is taken as it arrives",
                        direction.word()
                    ),
                    false,
                );
            }
            Err(err) => {
                self.note(crate::input::classify(&err, &node).text(), true);
            }
        }
    }

    /// Take whatever the running capture caught, and end it in time.
    fn poll_learn(&mut self) {
        let Some(learn) = self.learn.take() else {
            return;
        };
        let mut taken = None;
        while let Ok(event) = learn.events.try_recv() {
            // Only a press: the kernel repeats a held key, and a release is not a button.
            if event.state == crate::input::KeyState::Pressed {
                taken = Some(event.code);
                break;
            }
        }
        if taken.is_some() || learn.started.elapsed() >= LEARN_WINDOW {
            // The capture is over either way: the grab goes with the dropped reader, and the row
            // has to stop claiming the device is busy.
            self.refresh_shifter_state();
        }
        match taken {
            Some(code) => {
                match learn.direction {
                    LearnDirection::Up => self.draft.devices.shifter_up_key = code,
                    LearnDirection::Down => self.draft.devices.shifter_down_key = code,
                }
                self.note(
                    format!(
                        "key {code} is now the {} gear - save with s",
                        learn.direction.word()
                    ),
                    false,
                );
            }
            None if learn.started.elapsed() >= LEARN_WINDOW => {
                self.note(
                    "no key arrived - is the remote awake and connected? (the app took it \
                     exclusively for those seconds)"
                        .into(),
                    true,
                );
            }
            None => self.learn = Some(learn),
        }
    }

    /// The keys that differ from the config the page opened with — the whole of what a save writes.
    pub fn changed(&self) -> Vec<Setting_> {
        let (now, before) = (&self.draft, &self.original);
        let mut out: Vec<Setting_> = Vec::new();

        // The rider.
        number(
            &mut out,
            "rider",
            "weight_kg",
            now.rider.weight_kg,
            before.rider.weight_kg,
        );
        number(
            &mut out,
            "rider",
            "bike_weight_kg",
            now.rider.bike_weight_kg,
            before.rider.bike_weight_kg,
        );
        text(
            &mut out,
            "rider",
            "birth_date",
            &now.rider.birth_date,
            &before.rider.birth_date,
        );
        number(
            &mut out,
            "rider",
            "hr_max",
            now.rider.hr_max as f64,
            before.rider.hr_max as f64,
        );
        number(
            &mut out,
            "rider",
            "cda_m2",
            now.rider.cda_m2,
            before.rider.cda_m2,
        );
        number(
            &mut out,
            "rider",
            "max_descent_kmh",
            now.rider.max_descent_kmh,
            before.rider.max_descent_kmh,
        );

        // What the ride costs.
        number(
            &mut out,
            "surface.crr",
            "street",
            now.surface.crr.street,
            before.surface.crr.street,
        );
        number(
            &mut out,
            "surface.crr",
            "gravel",
            now.surface.crr.gravel,
            before.surface.crr.gravel,
        );
        number(
            &mut out,
            "surface.crr",
            "mtb",
            now.surface.crr.mtb,
            before.surface.crr.mtb,
        );
        number(
            &mut out,
            "difficulty",
            "scale",
            now.difficulty.scale,
            before.difficulty.scale,
        );

        // How it is displayed.
        text(&mut out, "ui", "units", &now.ui.units, &before.ui.units);
        number(
            &mut out,
            "ui",
            "text_scale",
            now.ui.text_scale as f64,
            before.ui.text_scale as f64,
        );
        number(
            &mut out,
            "ui",
            "overlay_width",
            now.ui.overlay_width as f64,
            before.ui.overlay_width as f64,
        );
        number(
            &mut out,
            "ui",
            "overlay_height",
            now.ui.overlay_height as f64,
            before.ui.overlay_height as f64,
        );

        // `ui.overlay_passthrough` is deliberately *not* here: the page no longer offers it. It cost
        // the rider the drag handle and the way back — passthrough is whole-window, so with it on
        // nothing on the HUD can be clicked or dragged — and nobody ever confirmed it does anything
        // on this desktop. The key keeps working for a hand-edited config, and `--overlay-passthrough`
        // still implies it; there is just no switch for it on a page.

        // The fan that follows the watts. The levels are one value with a shape, so they are written as
        // TOML and not as a string ([`Setting::Toml`]).
        if now.fan.enabled != before.fan.enabled {
            out.push(("fan", "enabled", Setting::Bool(now.fan.enabled)));
        }
        number(
            &mut out,
            "fan",
            "hold_secs",
            now.fan.hold_secs,
            before.fan.hold_secs,
        );
        if now.fan.off_when_idle != before.fan.off_when_idle {
            out.push(("fan", "off_when_idle", Setting::Bool(now.fan.off_when_idle)));
        }
        if now.fan.curve != before.fan.curve {
            out.push(("fan", "curve", Setting::Toml(now.fan.curve_toml())));
        }

        // Publishing the ride. The credentials are deliberately *not* here: this page never writes a
        // password, so there is nothing to diff.
        if now.mqtt.enabled != before.mqtt.enabled {
            out.push(("mqtt", "enabled", Setting::Bool(now.mqtt.enabled)));
        }

        // The upload. One flag and nothing else: the client id and the secret are values the rider entered
        // into the file himself (a page that wrote them would have to show them), the token is the app's
        // own file, which this page never touches, and the trainer flag is a constant
        // ([`crate::strava::TRAINER`]) rather than a setting.
        if now.strava.enabled != before.strava.enabled {
            out.push(("strava", "enabled", Setting::Bool(now.strava.enabled)));
        }
        text(
            &mut out,
            "mqtt",
            "broker",
            &now.mqtt.broker,
            &before.mqtt.broker,
        );
        number(
            &mut out,
            "mqtt",
            "port",
            now.mqtt.port as f64,
            before.mqtt.port as f64,
        );
        text(
            &mut out,
            "mqtt",
            "base_topic",
            &now.mqtt.base_topic,
            &before.mqtt.base_topic,
        );
        number(
            &mut out,
            "mqtt",
            "interval_s",
            now.mqtt.interval_s,
            before.mqtt.interval_s,
        );

        // The gearing the trainer is told about.
        if now.shifting.default_gear != before.shifting.default_gear {
            out.push((
                "shifting",
                "default_gear",
                Setting::Num(now.shifting.default_gear as f64),
            ));
        }
        number(
            &mut out,
            "shifting",
            "wheel_m",
            now.shifting.wheel_m,
            before.shifting.wheel_m,
        );
        number(
            &mut out,
            "shifting",
            "bike_m",
            now.shifting.bike_m,
            before.shifting.bike_m,
        );
        number(
            &mut out,
            "shifting",
            "gear_resistance_pct",
            now.shifting.gear_resistance_pct,
            before.shifting.gear_resistance_pct,
        );

        // The rider's own hardware. An empty name is how the section says "the Click pucks are the
        // only shifter", so the key is written as soon as a device is picked — and a name that came
        // back out of the file is what the ride later matches against the kernel's device list.
        text(
            &mut out,
            "devices",
            "shifter_name",
            &now.devices.shifter_name,
            &before.devices.shifter_name,
        );
        number(
            &mut out,
            "devices",
            "shifter_up_key",
            now.devices.shifter_up_key as f64,
            before.devices.shifter_up_key as f64,
        );
        number(
            &mut out,
            "devices",
            "shifter_down_key",
            now.devices.shifter_down_key as f64,
            before.devices.shifter_down_key as f64,
        );
        if now.devices.shifter_grab != before.devices.shifter_grab {
            out.push((
                "devices",
                "shifter_grab",
                Setting::Bool(now.devices.shifter_grab),
            ));
        }

        // Which Bluetooth device does which job. A purpose that was taken away is written as an empty
        // value rather than deleted: the file keeps its shape, and "empty" is what "not assigned"
        // means everywhere else in it.
        for (role, _) in PURPOSES {
            let key = role.key();
            let now_value = now.devices.roles.get(key).cloned().unwrap_or_default();
            let before_value = before.devices.roles.get(key).cloned().unwrap_or_default();
            if now_value != before_value {
                out.push(("devices.roles", key, Setting::Text(now_value)));
            }
        }

        out
    }

    /// Write what changed, in place, and say what happened — as the **box** the screen puts over the page:
    /// its title, and the line under it.
    ///
    /// The answer is a box and not a line in this page's own foot, because it answers a keystroke rather
    /// than describing a state: a rider presses Save and is owed the file's name and what was written into
    /// it. What the foot keeps is the page's **state** ("something is unsaved") and what a key capture has
    /// to say. The path travels in the box — it used to stand under the buttons as small print, one line a
    /// rider had to *find* the one time he needed it, and "only what you change is written, in place" is
    /// gone with it.
    pub fn save(&mut self) -> (String, String) {
        let path = self.path.display().to_string();
        let values = self.changed();
        if values.is_empty() {
            println!("nothing changed - the file was left alone");
            return (
                "Nothing to save".to_string(),
                format!("the file was left alone\n{path}"),
            );
        }
        match Config::set_values(&self.path, &values) {
            Ok(()) => {
                let what = values
                    .iter()
                    .map(|(section, key, _)| format!("{section}.{key}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                println!("saved {what} in {path}");
                let line = format!("saved {what}");
                self.original = self.draft.clone();
                ("Settings saved".to_string(), format!("{line}\n{path}"))
            }
            Err(err) => {
                let line = format!("could not save the settings: {err:#}");
                println!("{line}");
                ("Settings not saved".to_string(), format!("{line}\n{path}"))
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) -> SettingsAction {
        // The whole page runs under the Bootstrap-shaped style — controls, fields, the lot. It is
        // narrowed to this page (`ui.scope` keeps it out of the rest of the app), which is the point
        // of doing it here first: one screen to look at before the shape goes everywhere.
        crate::ui::style::scoped(ui, crate::ui::style::ROOT_PT, |ui| {
            crate::ui::style::padded(ui, |ui| self.body(ui))
        })
    }

    fn body(&mut self, ui: &mut Ui) -> SettingsAction {
        let mut action = SettingsAction::None;
        self.poll_learn();
        self.poll_scan();
        // A scan is a radio and a channel: without this the devices that arrive would sit in the
        // channel until the rider happens to move the mouse.
        if self.scan.is_some() {
            ui.ctx().request_repaint();
        }
        // A capture reads a channel, and nothing on this page changes by itself: without a repaint
        // the code that arrives would sit in the draft until the rider happens to move the mouse
        // — the same repaint duty the ride's BLE poll has.
        if self.learn.is_some() {
            ui.ctx().request_repaint();
        }
        // The verdict follows the choice: picking another device in the picker has to re-ask.
        if self.shifter_state.0 != self.draft.devices.shifter_name {
            self.refresh_shifter_state();
        }
        let scale = self.draft.ui.text_scale.clamp(0.6, 4.0);

        // The page's controls live in its foot, in the same corner as every other page's: what the page
        // does (save) beside the way back. Reserved **before** anything else is laid out, so it
        // is the scroll area above that gives way, not the corner that moves — the same shape the home
        // screen and a picker keep, through the same helper.
        // What the foot has to say this frame. The foot is laid out **before** the form (so the form gives
        // way to it, not the other way round), which means this is the state from before the page handled
        // the keystroke that is being handled right now — hence the repaint request below.
        let note = self.foot_note();
        let (save, back) =
            crate::ui::style::foot_panel(ui, "settings-footnote", &mut self.foot_height, |ui| {
                foot(ui, scale, note.as_deref())
            });
        if save {
            // The screen writes the file and shows the answer: a save answers with a box, and a box has to
            // take the keys out of the frame before this page is drawn — see `SettingsAction::Save`.
            action = SettingsAction::Save;
        }
        if back {
            action = SettingsAction::Back;
        }

        // The header is the page's name and nothing else: a control up here would be a second place a
        // page's actions live.
        ui.horizontal(|ui| {
            ui.label(RichText::new("Settings").size(TITLE_PT * scale).strong());
        });
        ui.add_space(crate::ui::style::TITLE_GAP_PT * scale);

        // The form's geometry, before any row is laid out: the label column right-aligned against a fixed
        // column width, the control after it — which is what makes the second column read as one line down
        // the page, the way Bootstrap's horizontal form does it. Manual rows rather than an `egui::Grid`,
        // because the column widths have to be *known* and a grid sizes itself to its widest cell.
        ui.spacing_mut().slider_width = FORM_SLIDER_W;
        // What the groups ask for, collected while they are drawn — see [`Asked`].
        let mut asked = Asked::default();

        // The page is a **menu of its groups beside the one that is picked** ("links ein Menü der Bereiche,
        // und bei Klick nur die Konfiguration dieses Bereichs"): all ten of them under each other was a page
        // a rider scrolled through to find the one thing he came for — and the bar he scrolled with is
        // painted over the scroll area's own right edge, which is the line the form then ran into.
        //
        // The arrow keys pick, while no field has the keyboard ([`egui::Context::text_edit_focused`]): the
        // menu is the one control of this page a rider reaches without knowing where it is.
        if !ui.ctx().text_edit_focused() {
            ui.input(|input| {
                if input.key_pressed(egui::Key::ArrowDown) {
                    self.group = self.group.step(1);
                }
                if input.key_pressed(egui::Key::ArrowUp) {
                    self.group = self.group.step(-1);
                }
            });
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = MENU_GAP;
            menu(ui, &mut self.group, scale);
            // What the menu leaves: the form is laid out in the room that is left, with the page's own inset
            // kept free on the right, and its control column gives way before the window does — so the scroll
            // bar, which the form used to run into, always has that air between it and the controls. **One**
            // column, however wide the window is: two of them would be the same form twice beside itself
            // ("Menü | Config", not "Menü | Config Config").
            let room = (ui.available_width() - crate::ui::style::PAGE_PAD).max(0.0);
            let control = control_column(room);
            let column = FORM_LABEL_W + FORM_GAP + control;
            ui.spacing_mut().slider_width = (control - VALUE_BOX_W).clamp(120.0, FORM_SLIDER_W);
            // A line that is longer than the room it has **wraps** rather than being cut off at the space
            // taken off: a hint that stops in the middle of a word is worse than one on two lines.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            let above = ui.available_height();
            // The heading **and** the columns, one under the other: the page's own row is a horizontal one, so
            // without this the heading would be laid out as a column beside the form.
            ui.vertical(|ui| {
                // The group's name, in the **options' own column** ("die Bereichsüberschrift ... über den Options
                // ausgerichtet"): the labels read down a column of their own, and a heading at the page's left edge
                // belongs to nothing on the page. It is drawn in the shape of a row — the label column, then the
                // name — so its x *is* the x of the controls under it, and the name sits in a row of its own
                // because [`crate::ui::style::section_label`] opens with *air*: air goes the way the layout goes,
                // and inside this horizontal one it would push the name to the side.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = FORM_GAP;
                    form_label(ui, "");
                    ui.vertical(|ui| section(ui, self.group.title(), scale));
                });
                ui.allocate_ui_with_layout(
                    egui::vec2(column, above),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        // One scroll area per group (`id_salt`), so a long group opens at its top and the offset
                        // of the group before is not what a rider lands on.
                        egui::ScrollArea::vertical()
                            .id_salt(("settings-form", self.group as usize))
                            .show(ui, |ui| {
                                self.group_ui(ui, scale, &mut asked);
                                ui.add_space(10.0);
                            });
                    },
                );
            });
        });

        if asked.start_scan {
            self.start_scan();
        }
        if let Some((address, role)) = asked.pick {
            self.assign(&address, role);
        }
        if asked.add_level {
            self.add_level();
        }
        if let Some(index) = asked.drop_level {
            self.remove_level(index);
        }
        // A row of the form asked for something (import, restore the shipped routes) — unless the strip under
        // the page did, whose own answer comes first.
        if action == SettingsAction::None {
            action = asked.action;
        }
        // The foot drew the state from before this frame's save/import, so one more frame is drawn at once
        // when it changed: the line under the buttons is the page's answer to the keystroke being handled
        // now, and an answer that arrives only on the next mouse move is not an answer.
        if note != self.foot_note() {
            ui.ctx().request_repaint();
        }
        action
    }

    /// The rows of the group that is picked, in the form beside the menu.
    ///
    /// One method for the ten groups, each behind its own guard: the page draws **one group at a time**, and
    /// what is not drawn is not built — which is the point, since a row that is not on show has no widget to
    /// write through either.
    fn group_ui(&mut self, ui: &mut Ui, scale: f32, asked: &mut Asked) {
        // How long a scan listens, as the scan row says it.
        let window = self.draft.ble.scan_timeout_secs.clamp(1, 60);
        if self.group == Group::Rider {
            row(ui, "Weight", |ui| {
                ui.add(
                    egui::Slider::new(&mut self.draft.rider.weight_kg, 40.0..=150.0).suffix(" kg"),
                );
            });
            row(ui, "Bike", |ui| {
                ui.add(
                    egui::Slider::new(&mut self.draft.rider.bike_weight_kg, 5.0..=25.0)
                        .suffix(" kg"),
                );
            });
            row(ui, "Born", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.draft.rider.birth_date)
                        .margin(crate::ui::style::field_margin(ui))
                        .desired_width(150.0)
                        .hint_text("1985-01-01"),
                );
            });
            row(ui, "Max HR", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.rider.hr_max)
                        .range(0..=220)
                        .speed(1.0),
                );
                help(ui, "0 = from the birth date", scale);
            });
            // The two numbers the **speed** is computed from. They sit with the rider because that is
            // whose they are: how much of him the wind sees, and how fast he dares come down.
            row(ui, "Drag area", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.rider.cda_m2)
                        .range(0.20..=0.80)
                        .speed(0.01)
                        .max_decimals(2),
                );
                help(
                    ui,
                    "m2 the speed is computed from: 0.40 hoods, 0.32 drops",
                    scale,
                );
            });
            row(ui, "Brakes at", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.rider.max_descent_kmh)
                        .range(0.0..=80.0)
                        .speed(5.0)
                        .max_decimals(0),
                );
                help(ui, "km/h downhill; 0 = roll on undisturbed", scale);
            });
        }
        if self.group == Group::Costs {
            row(ui, "Rolling resistance", |ui| {
                for (label, value) in [
                    ("street", &mut self.draft.surface.crr.street),
                    ("gravel", &mut self.draft.surface.crr.gravel),
                    ("mtb", &mut self.draft.surface.crr.mtb),
                ] {
                    ui.label(label);
                    ui.add(
                        egui::DragValue::new(value)
                            .range(0.0..=0.050)
                            .speed(0.0005)
                            .max_decimals(4),
                    );
                }
            });
            row(ui, "Difficulty", |ui| {
                // The same bounds the start screen's slider and keys use — one owner for the range
                // (`config::DIFFICULTY_RANGE`), or the two pages disagree about what a difficulty is.
                let (least, most) = crate::config::DIFFICULTY_RANGE;
                ui.add(
                    egui::Slider::new(&mut self.draft.difficulty.scale, least..=most)
                        .step_by(crate::config::DIFFICULTY_STEP)
                        .fixed_decimals(2)
                        .suffix(" x"),
                );
            });
        }
        if self.group == Group::Display {
            row(ui, "Units", |ui| {
                for (label, name) in [("metric", "metric"), ("imperial", "imperial")] {
                    crate::ui::style::toggle_value(
                        ui,
                        &mut self.draft.ui.units,
                        name.to_string(),
                        label,
                    );
                }
            });
            row(ui, "Text size", |ui| {
                ui.add(
                    egui::Slider::new(&mut self.draft.ui.text_scale, 0.8..=3.0).fixed_decimals(2),
                );
            });
            row(ui, "Compact HUD", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.ui.overlay_width)
                        .range(260.0..=1600.0)
                        .speed(2.0)
                        .max_decimals(0),
                );
                ui.label("x");
                ui.add(
                    egui::DragValue::new(&mut self.draft.ui.overlay_height)
                        .range(96.0..=600.0)
                        .speed(2.0)
                        .max_decimals(0),
                );
            });
        }
        if self.group == Group::Gearing {
            row(ui, "Start gear", |ui| {
                ui.add(egui::Slider::new(
                    &mut self.draft.shifting.default_gear,
                    1..=24,
                ));
            });
            row(ui, "Trainer's wheel", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.shifting.wheel_m)
                        .range(0.0..=4.0)
                        .speed(0.01)
                        .max_decimals(2),
                );
                help(ui, "m per crank turn / gear ratio", scale);
            });
            row(ui, "Gear resistance", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.shifting.gear_resistance_pct)
                        .range(0.0..=1.5)
                        .speed(0.05)
                        .max_decimals(2),
                );
                help(ui, "% gradient per gear (0 = off)", scale);
            });
            row(ui, "Your bike", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.shifting.bike_m)
                        .range(0.0..=10.0)
                        .speed(0.05)
                        .max_decimals(2),
                );
                help(ui, "m per crank turn, 0 = no hint", scale);
            });
        }
        if self.group == Group::Devices {
            row(ui, "Scan", |ui| {
                // A scan is the bounded, explicit operation a rider asked for — never a hum in the
                // background, and never one running while a ride is being ridden. A device that is
                // switched on while this page is open shows up on the next press.
                if ui
                    .add_enabled(self.scan.is_none(), egui::Button::new("scan"))
                    .clicked()
                {
                    asked.start_scan = true;
                }
                match (&self.scan, &self.scan_note) {
                    (Some(_), _) => {
                        ui.spinner();
                        help(ui, &format!("listening for {} s …", window), scale);
                    }
                    (None, Some(note)) => help(ui, note, scale),
                    (None, None) => help(ui, "what can the radio see?", scale),
                }
            });
            for listed in listed_devices(&self.found, &self.draft.devices.roles) {
                let current = assigned_role(&self.draft.devices.roles, &listed.address);
                // Two lines per device: the name over the row that assigns it, its address
                // under it. The address is what a config holds and what a rider checks when a
                // device is switched off — the name is what he recognises.
                row(ui, &listed.name, |ui| {
                    let offered = PURPOSES
                        .iter()
                        .filter(|(role, _)| listed.serves.contains(role) || current == Some(*role))
                        .copied();
                    let mut any = false;
                    for (role, name) in offered {
                        any = true;
                        let chosen = current == Some(role);
                        if crate::ui::style::toggle(ui, chosen, name).clicked() {
                            // The purpose a device already has, pressed again, takes it away:
                            // one control, and no second way of saying "none".
                            asked.pick = Some((
                                listed.address.clone(),
                                if chosen { None } else { Some(role) },
                            ));
                        }
                    }
                    if !any {
                        // Honest rather than tidy: a phone, a headset and the handlebar remote
                        // all show up in a Bluetooth scan and none of them can do a job here.
                        help(ui, "no purpose this app can use", scale);
                    }
                });
                row(ui, "", |ui| {
                    let mut said = listed.address.clone();
                    if let Some(rssi) = listed.rssi {
                        said.push_str(&format!("   {rssi} dBm"));
                    }
                    if !listed.in_range {
                        said.push_str("   not in range");
                    }
                    help(ui, &said, scale);
                });
            }
        }
        if self.group == Group::Remote {
            row(ui, "Shifter", |ui| {
                // The rider's own hardware, named the way the *kernel* names it: a remote
                // that is not a BLE peripheral (this one is a Classic-Bluetooth keyboard)
                // arrives as an ordinary input device, and the event node (`event20`) moves
                // with every reconnect while the name stays.
                let chosen = self.draft.devices.shifter_name.clone();
                egui::ComboBox::from_id_salt("devices-shifter")
                    // Pinned, because the form's control column is a fixed width: a combo
                    // that sizes itself to whatever its selected text happens to say makes
                    // the row's geometry depend on the device's name.
                    .width(250.0)
                    .selected_text(if chosen.is_empty() {
                        "(the Click pucks only)".to_string()
                    } else {
                        chosen.clone()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.draft.devices.shifter_name,
                            String::new(),
                            "(none)",
                        );
                        for device in &self.input_devices {
                            let label = match &device.event {
                                Some(event) => format!("{}  -  {event}", device.name),
                                None => device.name.clone(),
                            };
                            ui.selectable_value(
                                &mut self.draft.devices.shifter_name,
                                device.name.clone(),
                                label,
                            );
                        }
                    });
                if ui.button("rescan").clicked() {
                    self.input_devices = crate::input::read();
                    self.refresh_shifter_state();
                }
            });
            row(ui, "Ready?", |ui| {
                // The one thing a rider cannot see otherwise: whether the device they
                // picked is there, readable, and not held by something else. Without it,
                // "the buttons do nothing" has three different causes and no symptom.
                let state = &self.shifter_state.1;
                let colour = if state.usable() {
                    crate::ui::style::GREEN
                } else if matches!(
                    state,
                    crate::input::Readiness::Off | crate::input::Readiness::Missing
                ) {
                    crate::ui::style::GREY
                } else {
                    crate::ui::style::FAULT
                };
                ui.label(RichText::new(state.text()).size(12.0 * scale).color(colour));
            });
            row(ui, "Its keys", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.devices.shifter_up_key)
                        .range(0..=767)
                        .speed(1.0),
                );
                ui.label("up /");
                ui.add(
                    egui::DragValue::new(&mut self.draft.devices.shifter_down_key)
                        .range(0..=767)
                        .speed(1.0),
                );
                ui.label("down");
            });
            row(ui, "Learn the keys", |ui| {
                if ui.button("learn up").clicked() {
                    self.start_learn(LearnDirection::Up);
                }
                if ui.button("learn down").clicked() {
                    self.start_learn(LearnDirection::Down);
                }
                help(ui, "then press that button", scale);
            });
            row(ui, "Exclusive", |ui| {
                crate::ui::style::toggle_value(
                    ui,
                    &mut self.draft.devices.shifter_grab,
                    false,
                    "no",
                );
                crate::ui::style::toggle_value(
                    ui,
                    &mut self.draft.devices.shifter_grab,
                    true,
                    "yes",
                );
                help(ui, "so the desktop does not also see its keys", scale);
            });
            // Short on purpose: the form's control column is 404 px, and a help line
            // that runs past it takes the whole page past the window's edge (measured:
            // this sentence at full length reached x=1437 in a 1200 px window).
            row(ui, "Buttons here", |ui| {
                help(ui, "115/114 volume, 163/165 track; not BLE", scale);
            });
        }
        if self.group == Group::Fan {
            let count = self.draft.fan.curve.len();
            row(ui, "Follow the watts", |ui| {
                ui.checkbox(&mut self.draft.fan.enabled, "");
                help(ui, "drive the fan assigned under Bluetooth devices", scale);
            });
            row(ui, "Damping", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.fan.hold_secs)
                        .range(0.0..=60.0)
                        .speed(0.5)
                        .max_decimals(1),
                );
                help(
                    ui,
                    "seconds a level has to hold before the fan follows",
                    scale,
                );
            });
            row(ui, "When idle", |ui| {
                ui.checkbox(&mut self.draft.fan.off_when_idle, "");
                help(
                    ui,
                    "off before a ride, after one, and while nobody pedals",
                    scale,
                );
            });
            // One row per level, in the page's own shape — the watts that reach it and the speed
            // it asks for. The highest level the watts have reached is the one the fan runs at,
            // which is what makes a fan's strength a rider can plan.
            row(ui, "Levels", |ui| {
                if crate::ui::style::tip(
                    ui.button("+ level"),
                    "one step higher, keeping the speed",
                    crate::ui::style::TIP_PT * scale,
                )
                .clicked()
                {
                    asked.add_level = true;
                }
                help(ui, "watts to speed; the highest level reached wins", scale);
            });
            for (index, level) in self.draft.fan.curve.iter_mut().enumerate() {
                let label = format!("Level {}", index + 1);
                row(ui, &label, |ui| {
                    ui.add(
                        egui::DragValue::new(&mut level[0])
                            .range(0.0..=2000.0)
                            .speed(5.0)
                            .max_decimals(0),
                    );
                    help(ui, "W at", scale);
                    ui.add(
                        egui::DragValue::new(&mut level[1])
                            .range(1.0..=100.0)
                            .speed(1.0)
                            .max_decimals(0),
                    );
                    help(ui, "%", scale);
                    // The last level is not droppable: a fan with no level never runs, and that is
                    // what the switch at the top of this group is for.
                    if crate::ui::style::tip(
                        ui.add_enabled(count > 1, egui::Button::new("-")),
                        "drop this level",
                        crate::ui::style::TIP_PT * scale,
                    )
                    .clicked()
                    {
                        asked.drop_level = Some(index);
                    }
                });
            }
        }
        if self.group == Group::Strava {
            // What the group shows before its rows are drawn: the two things a rider cannot enter
            // here. The client id belongs in the config file (and the secret *must* stay there — a
            // value that reaches a screen has been shown), and the state of the token is the app's.
            let app = self.draft.strava.client_id.trim().to_string();
            let app_line = if app.is_empty() {
                "none yet - see [strava] in the config file".to_string()
            } else {
                format!("{app} (the secret stays in the config file)")
            };
            let connection_line = self.strava.describe();
            row(ui, "Upload", |ui| {
                crate::ui::style::toggle_value(ui, &mut self.draft.strava.enabled, false, "off");
                crate::ui::style::toggle_value(ui, &mut self.draft.strava.enabled, true, "on");
                help(ui, "offer the API upload square in the ride list", scale);
            });
            row(ui, "Application", |ui| {
                help(ui, &app_line, scale);
            });
            row(ui, "Connection", |ui| {
                help(ui, &connection_line, scale);
            });
        }
        if self.group == Group::Routes {
            // The library is a **directory**, so what a rider wants from this group is a way to
            // put files into it and how many are in it — not a path to type. The directory is
            // chosen in the desktop's own dialog when the button is pressed (see
            // [`crate::pick`]), which is why there is no field for it any more.
            row(ui, "Library", |ui| {
                help(
                    ui,
                    &format!(
                        "{}{}",
                        match self.library_count {
                            0 => "no routes yet".to_string(),
                            1 => "1 route".to_string(),
                            many => format!("{many} routes"),
                        },
                        if self.portal {
                            ""
                        } else {
                            " - this desktop has no file dialog to import with"
                        }
                    ),
                    scale,
                );
                if crate::ui::style::shortcut(
                    crate::ui::style::plain_with_icon(
                        ui,
                        crate::ui::icons::IMPORT,
                        "Import routes",
                    ),
                    "i",
                    scale,
                )
                .clicked()
                {
                    asked.action = SettingsAction::Import;
                }
                // The way back for a file that came with the app and was deleted: the routes **and** the
                // workouts live in the binary, so the page can be told to put the missing ones back.
                if crate::ui::style::plain_with_icon(
                    ui,
                    crate::ui::icons::RESTORE,
                    "Restore the shipped files",
                )
                .clicked()
                {
                    asked.action = SettingsAction::Restore;
                }
            });
        }
        if self.group == Group::Mqtt {
            row(ui, "Publish", |ui| {
                crate::ui::style::toggle_value(ui, &mut self.draft.mqtt.enabled, false, "off");
                crate::ui::style::toggle_value(ui, &mut self.draft.mqtt.enabled, true, "on");
                help(ui, "every value also goes to the broker below", scale);
            });
            row(ui, "Broker", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.draft.mqtt.broker)
                        .margin(crate::ui::style::field_margin(ui))
                        .desired_width(220.0)
                        .hint_text("192.168.1.10"),
                );
                help(ui, "name or address, without a protocol", scale);
            });
            row(ui, "Port", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.mqtt.port)
                        .range(1..=65535)
                        .speed(1.0),
                );
            });
            row(ui, "Base topic", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.draft.mqtt.base_topic)
                        .margin(crate::ui::style::field_margin(ui))
                        .desired_width(180.0),
                );
            });
            row(ui, "Every", |ui| {
                ui.add(
                    egui::DragValue::new(&mut self.draft.mqtt.interval_s)
                        .range(0.2..=60.0)
                        .speed(0.1)
                        .max_decimals(1)
                        .suffix(" s"),
                );
                help(
                    ui,
                    "between two state messages; a change goes at once",
                    scale,
                );
            });
            // The credentials are the one thing this page does not offer. They are written into
            // the file by hand, and a password typed into a form is a password that ends up in a
            // screenshot, a log line or a commit. Saying so on the page is part of the feature:
            // a form that is silently missing a field reads as an unfinished form.
            row(ui, "Credentials", |ui| {
                help(
                    ui,
                    "username and password stay in config.toml, written by hand",
                    scale,
                );
            });
        }
    }
}

/// The page's foot: what the page does (save, import), the way out, and the one small line the page
/// has to say about itself.
///
/// Drawn inside the shared [`crate::ui::style::foot_panel`], in the same corner as every other page's
/// controls, at the same size; the line is smaller than everything else on purpose — it is the page's
/// **state**, not an answer (an answer is the box the screen puts over the page, see
/// [`SettingsScreen::save`]). The file's own path used to stand here as small print; it belongs in that
/// box, where a rider sees it when he asks for it. The two bools are `true` when the rider pressed that
/// button this frame.
///
/// The **Import routes** button used to stand at the right end of this strip; it lives in the *Routes*
/// group of the form now ("Der `Import Routes` Button muss in die Config (zu Routes) wandern — da steht eh
/// schon ein Text, der damit ersetzt werden kann"), beside the library it fills.
fn foot(ui: &mut Ui, scale: f32, note: Option<&str>) -> (bool, bool) {
    let mut save = false;
    let mut back = false;
    ui.horizontal(|ui| {
        // The way out on the left, the page's own action at the right end — the two ends swapped
        // ("Save und Back tauschen"), which is where the home screen keeps them too: leaving is what a
        // rider reaches for first, and what writes the file stands where the hand lands after the form.
        back = crate::ui::style::back_button(ui, "esc", scale);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            save = crate::ui::style::shortcut(
                crate::ui::style::action_button_with_icon(
                    ui,
                    true,
                    crate::ui::icons::SAVE,
                    "Save",
                    scale,
                ),
                "s",
                scale,
            )
            .clicked();
        });
    });
    ui.add_space(4.0);
    // The page's own answer — what a key capture took, and the reminder that something is still unsaved —
    // sits **here**, in the foot with the controls that produced it, small. The answer to a *save* is not
    // here: that is a box over the page (see [`SettingsScreen::save`]).
    if let Some(note) = note {
        crate::ui::style::status_line(ui, note, scale);
    }
    (save, back)
}

/// A group heading on the page. The air around it comes from [`crate::ui::style::section_label`], which
/// every page uses — one number for every heading in the app, so the form's groups breathe like the home
/// screen's sections.
/// The purposes a Bluetooth device can be assigned to, and what the page calls them.
///
/// Only purposes the app **acts on** are offered: an assignment nothing reads is a knob with no wire,
/// and the rider is then right when he says the app ignores him. The fan (SwitchBot) joins this list
/// when there is a decoder that can drive it — not before.
/// What a scanned device can be assigned to: one of the ride's roles, or the fan.
///
/// The fan is deliberately not a [`crate::ble::Role`]: a role is a seat in a ride's device group, and a
/// fan has no seat — it sends nothing the ride uses and it has to be switchable off after the ride's link
/// is gone ([`crate::ble::fan`]). What the two share is this page, because this is where a rider assigns
/// his devices: a fan he assigned here is a fan the app may switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Ride(crate::ble::Role),
    Fan,
}

impl Purpose {
    /// The key this purpose is stored under in `[devices.roles]`.
    fn key(self) -> &'static str {
        match self {
            Purpose::Ride(role) => role.as_str(),
            Purpose::Fan => crate::ble::fan::ROLE,
        }
    }
}

const PURPOSES: [(Purpose, &str); 4] = [
    (Purpose::Ride(crate::ble::Role::Trainer), "trainer"),
    (Purpose::Ride(crate::ble::Role::Strap), "strap"),
    (Purpose::Ride(crate::ble::Role::Controller), "pucks"),
    (Purpose::Fan, "fan"),
];

/// One row of the Bluetooth section.
#[derive(Debug, Clone, PartialEq)]
struct ListedDevice {
    /// The Bluetooth address — the thing an assignment stores.
    address: String,
    /// What the device is called, or its address when nothing ever gave a name.
    name: String,
    rssi: Option<i16>,
    /// Whether the scan saw it. An assignment whose device is switched off stays listed without it.
    in_range: bool,
    /// The purposes this device could actually serve, from what it advertises.
    ///
    /// A row that offered every purpose regardless would let a rider assign his headphones as the
    /// trainer, and the app would then try and fail to connect to them. An assignment that cannot work
    /// has no business being offered — and a device the scan did not see serves *nothing* as far as this
    /// page knows, which is why its own assignment is still offered separately.
    serves: Vec<Purpose>,
}

/// The rows the Bluetooth section shows: every device the scan found, plus every device the file
/// remembers but the scan did not see.
///
/// An assignment whose device is asleep has to stay on the page: "is the trainer properly assigned?"
/// is a question a rider opens this page to answer, and a row that disappears with the device answers
/// it with silence.
fn listed_devices(
    found: &[crate::ble::DeviceInfo],
    roles: &crate::config::Roles,
) -> Vec<ListedDevice> {
    let mut listed: Vec<ListedDevice> = found
        .iter()
        .map(|device| ListedDevice {
            address: device.address.clone(),
            name: if device.name.trim().is_empty() {
                device.address.clone()
            } else {
                device.name.clone()
            },
            rssi: device.rssi,
            in_range: true,
            serves: served_by(device),
        })
        .collect();
    for address in roles.values() {
        let address = address.trim();
        if address.is_empty()
            || listed
                .iter()
                .any(|row| row.address.eq_ignore_ascii_case(address))
        {
            continue;
        }
        listed.push(ListedDevice {
            address: address.to_string(),
            name: address.to_string(),
            rssi: None,
            in_range: false,
            // Nothing was advertised to us: the device is asleep, so all this page can say is which
            // address the file remembers.
            serves: Vec::new(),
        });
    }
    // Nearest first. The radio reports devices in the order it happens to hear them, and a rider looking
    // for the thing on his handlebar should not have to read sixteen rows to find it — the one on his bike
    // is the one with the strongest signal. What the scan did not see has no signal to be sorted by and
    // goes last: it is the row a rider checks that an assignment is still there, not one he assigns from.
    listed.sort_by(|left, right| match (left.in_range, right.in_range) {
        (true, true) => right
            .rssi
            .unwrap_or(i16::MIN)
            .cmp(&left.rssi.unwrap_or(i16::MIN)),
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (false, false) => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
    });
    listed
}

/// The purposes a device advertises it could serve.
///
/// Read from the advertisement rather than guessed: FTMS says trainer, the Heart Rate service says
/// strap, Zwift's manufacturer record says puck. Everything else — a headset, a phone, a handlebar
/// remote whose dual-mode chip advertises without offering a GATT service at all — serves no purpose
/// this app has, and the page says so instead of offering one that cannot work.
fn served_by(device: &crate::ble::DeviceInfo) -> Vec<Purpose> {
    let mut serves = Vec::new();
    if device.advertises_ftms {
        serves.push(Purpose::Ride(crate::ble::Role::Trainer));
    }
    if device.advertises_hrs {
        serves.push(Purpose::Ride(crate::ble::Role::Strap));
    }
    if device.zwift_controller().is_some() {
        serves.push(Purpose::Ride(crate::ble::Role::Controller));
    }
    // A fan is read off its advertisement too, and only a device of a kind the app can actually drive is
    // offered — a SwitchBot meter must not look like a fan ([`crate::ble::switchbot::read`]).
    if crate::ble::switchbot::read(device).is_some() {
        serves.push(Purpose::Fan);
    }
    serves
}

/// Which purpose a device is assigned to, if any.
fn assigned_role(roles: &crate::config::Roles, address: &str) -> Option<Purpose> {
    PURPOSES.iter().map(|(role, _)| *role).find(|role| {
        roles
            .get(role.key())
            .is_some_and(|value| value.trim().eq_ignore_ascii_case(address.trim()))
    })
}

fn section(ui: &mut Ui, title: &str, scale: f32) {
    crate::ui::style::section_label(ui, title, scale);
}

/// The form's geometry. The label column, the gap and the control column make up a block of a *known*
/// width, because a block of aligned rows cannot be built out of an unknown one — an `egui::Grid` sizes
/// itself to its widest cell, and a row is placed by its own label column here instead.
const FORM_LABEL_W: f32 = 220.0;
const FORM_GAP: f32 = 16.0;
/// The widest the control column gets: the form asks for this much and no more, so a wide window gives the
/// space to the air beside it rather than stretching a slider across it.
const FORM_CONTROL_W: f32 = 404.0;
/// How wide a slider may get: the control column minus the room its own value box needs.
const FORM_SLIDER_W: f32 = 300.0;
/// The air between two rows.
const ROW_GAP: f32 = 6.0;
/// The menu's own column on the left: the groups of the page, one picked at a time.
const MENU_W: f32 = 240.0;
/// The air between the menu and the form that belongs to the group it picked.
const MENU_GAP: f32 = 28.0;
/// The air between two menu items: more than egui's own spacing for two controls of one column, because each
/// item is a **group of the page** rather than a chip beside its sibling ("zwischen den Menüpunkten mehr
/// Abstand").
const MENU_ITEM_GAP: f32 = 9.0;
/// The narrowest the control column may get: a slider, its value box and the hint beside it need this much
/// before they start running into each other.
const FORM_CONTROL_MIN: f32 = 200.0;
/// What an egui slider asks for on the right of its rail at the style's own size (its value box and the air
/// around it): the rail gets what the control column leaves.
const VALUE_BOX_W: f32 = 90.0;

/// The control column of a form laid out in `room` points: as wide as the form asks for
/// ([`FORM_CONTROL_W`]), and what is left of the room when there is less — a slider that runs past the
/// window is a control nobody can read.
fn control_column(room: f32) -> f32 {
    (room - FORM_LABEL_W - FORM_GAP).clamp(FORM_CONTROL_MIN, FORM_CONTROL_W)
}

/// The menu of the page's groups, on the left of the form.
///
/// One item per group, in the app's own **chosen** look — the plate and the amber of a switch
/// ([`crate::ui::style::toggle_sized`]) — so the thing a rider picked reads the same here as a chip on the
/// home screen. The arrow keys move the pick as well (see the page's body), and the picked item says so in
/// its tooltip: a menu of ten is the one control of this page a rider reaches without knowing where it is.
fn menu(ui: &mut Ui, picked: &mut Group, scale: f32) {
    ui.vertical(|ui| {
        for group in Group::ALL {
            let chosen = *picked == group;
            let item = crate::ui::style::toggle_sized(ui, chosen, group.title(), MENU_W);
            let item = if chosen {
                crate::ui::style::tip(
                    item,
                    "up / down walks the groups",
                    crate::ui::style::TIP_PT * scale,
                )
            } else {
                item
            };
            if item.clicked() {
                *picked = group;
            }
            ui.add_space(MENU_ITEM_GAP * scale);
        }
    });
}

/// One line of the form: the label right-aligned in its own fixed column, then the control.
fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FORM_GAP;
        form_label(ui, label);
        add(ui);
    });
    ui.add_space(ROW_GAP);
}

/// A form's label, right-aligned against the control column.
///
/// Painted rather than handed to `ui.label`, for the same reason the HUD's cells are: in a
/// right-to-left layout `Label` starts the text at the *right edge* of its box instead of aligning it
/// there (`egui-0.36.2/src/widgets/label.rs:250`), so a right-aligned label drawn by the layout runs
/// out of its column and into the control. Here the box comes from the layout and the text is placed
/// in it by hand.
fn form_label(ui: &mut Ui, text: &str) {
    let body = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .map_or(16.0, |font| font.size);
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(body),
        ui.visuals().text_color(),
    );
    let height = ui.spacing().interact_size.y.max(galley.size().y);
    let (_, rect) = ui.allocate_space(egui::vec2(FORM_LABEL_W, height));
    let pos = egui::pos2(
        rect.right() - galley.size().x,
        rect.top() + (height - galley.size().y) / 2.0,
    );
    ui.painter().galley(pos, galley, ui.visuals().text_color());
}

/// The small explanation beside a control, on the control's own line rather than a line under it: the
/// row's height is the control's, so the text reads as a footnote to the field and the form keeps its
/// rhythm.
fn help(ui: &mut Ui, text: &str, scale: f32) {
    ui.label(RichText::new(text).weak().size(12.0 * scale));
}

/// One key the page wants to write: `(section, key, value)`.
type Setting_ = (&'static str, &'static str, Setting);

/// Push a number when it differs. Functions rather than closures: the list is built by two of them
/// and they would otherwise both borrow it.
fn number(
    out: &mut Vec<Setting_>,
    section: &'static str,
    key: &'static str,
    now: f64,
    before: f64,
) {
    if (now - before).abs() > 1e-9 {
        out.push((section, key, Setting::Num(now)));
    }
}

/// Push a string when it differs.
fn text(
    out: &mut Vec<Setting_>,
    section: &'static str,
    key: &'static str,
    now: &str,
    before: &str,
) {
    if now != before {
        out.push((section, key, Setting::Text(now.to_string())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Paths;

    /// A config whose data directory lives in the scratch area, so a test never touches the rider's
    /// own file.
    fn scratch(name: &str) -> (Config, PathBuf) {
        let root = std::env::temp_dir().join(format!("rustbike-settings-{name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let config = Config {
            paths: Paths {
                data_dir: root.to_string_lossy().to_string(),
                ..Paths::default()
            },
            ..Config::default()
        };
        (config, root.join("config.toml"))
    }

    /// Only what the rider changed is written — in place, comments and all — and the file parses back
    /// to what the page showed.
    #[test]
    fn only_what_changed_is_written() {
        let (config, path) = scratch("changed");
        Config::ensure_file(&path).expect("the template");
        let mut page = SettingsScreen::new(&config, &path);
        assert!(
            page.changed().is_empty(),
            "a page nobody touched has nothing to write"
        );
        assert!(!page.unsaved());

        page.draft.rider.weight_kg = 82.5;
        page.draft.ui.overlay_width = 700.0;
        // Set to a value that differs from the default — setting a field back to what it already
        // says is not a change, and the page has no business writing it.
        page.draft.shifting.bike_m = 6.2;
        let keys: Vec<String> = page
            .changed()
            .iter()
            .map(|(section, key, _)| format!("{section}.{key}"))
            .collect();
        assert_eq!(
            keys,
            ["rider.weight_kg", "ui.overlay_width", "shifting.bike_m"]
        );
        assert!(page.unsaved());

        let (title, message) = page.save();
        assert!(message.contains("rider.weight_kg"), "{message}");
        assert_eq!(title, "Settings saved");
        assert!(
            message.contains(&path.display().to_string()),
            "the box names the file it wrote: {message}"
        );
        assert!(!page.unsaved(), "the draft is what the file says now");

        let text = std::fs::read_to_string(&path).expect("readable");
        assert!(text.contains("weight_kg = 82.5"), "{text}");
        assert!(text.contains("overlay_width = 700"), "{text}");
        assert!(
            text.contains("# hold the screen awake while riding"),
            "the template's comments stay where they are"
        );
        let back: Config = toml::from_str(&text).expect("parses");
        assert!((back.rider.weight_kg - 82.5).abs() < 1e-9);
        assert!((back.ui.overlay_width - 700.0).abs() < 1e-9);
        // And what the page did not touch is still the default.
        assert!((back.shifting.wheel_m - config.shifting.wheel_m).abs() < 1e-9);
    }

    /// The page really does run under the Bootstrap style, and it is the page — not the module — that
    /// has to prove it: its Save button is the amber plate with Bootstrap's radius, drawn through the
    /// same ordinary `ui.button` the rest of the app uses.
    #[test]
    fn the_page_draws_its_buttons_in_the_bootstrap_style() {
        let (config, path) = scratch("styled");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1200.0, 800.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = page.ui(ui);
            },
        );
        output.textures_delta.clear();

        let styled = output.shapes.iter().any(|clipped| {
            matches!(
                &clipped.shape,
                egui::Shape::Rect(rect)
                    if rect.fill == crate::ui::style::AMBER
                        && rect.corner_radius == egui::CornerRadius::same(6)
            )
        });
        assert!(
            styled,
            "the Save button has to be the amber plate with Bootstrap's 6 px radius"
        );
    }

    /// The page's foot is split — "Save und Back tauschen": the way out (*Back*) on the left and what the
    /// page itself does (*Save*) at the right end, the two ends the home screen keeps them at too. Read
    /// off the drawn text, so a button that wanders back to the other end fails here.
    #[test]
    fn the_foot_is_split_left_and_right() {
        let (config, path) = scratch("foot-split");
        let mut page = SettingsScreen::new(&config, &path);
        // The *Routes* group is the one the import button lives in: the page shows one group at a time, and
        // this test is about what stands in the strip under it.
        page.group = Group::Routes;
        let ctx = crate::ui::style::headless_context();
        let width = 1200.0;
        let height = 1400.0;
        let mut frame = || {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(width, height),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        // The strip is a panel, so it settles on the frame after it first appears.
        let _ = frame();
        let _ = frame();
        let output = frame();

        let drawn = |needle: &str| -> (f32, f32) {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == needle => {
                        Some((text.pos.x, text.pos.y))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{needle} was not drawn"))
        };
        let foot_line = height * 0.95;
        assert!(
            drawn("Back").0 < width * 0.3,
            "Back is the way out, on the left: {}",
            drawn("Back").0
        );
        assert!(
            drawn("Save").0 > width * 0.6,
            "and the page's own action at the right end, as on the home screen: {}",
            drawn("Save").0
        );
        assert!(
            drawn("Save").1 > foot_line,
            "both of them in the bottom strip: y={}",
            drawn("Save").1
        );
        // The **Import routes** button is not in this strip any more: it belongs to the *Routes* group of
        // the form ("der `Import Routes` Button muss in die Config (zu Routes) wandern"), up where the text
        // about the import used to be.
        assert!(
            drawn("Import routes").1 < foot_line,
            "Import routes is no longer a button of the foot: y={}",
            drawn("Import routes").1
        );
        assert!(
            drawn("Import routes").0 > width * 0.1 && drawn("Import routes").0 < width * 0.9,
            "it stands in the form's own column: x={}",
            drawn("Import routes").0
        );
    }

    /// The **Routes** group is where the import lives now — the button that asks for one, and how many
    /// routes the library holds beside it ("Der `Import Routes` Button muss in die Config (zu Routes)
    /// wandern … Status-Text an dieser Stelle, der anzeigt wie viele Strecken bereits importiert sind").
    ///
    /// The count is read from the library directory when the page opens, and read **again** after an import
    /// (the screen does that, [`SettingsScreen::refresh_library_count`]) — a page that only counted once
    /// would report the library as it was before the files landed.
    #[test]
    fn the_routes_group_carries_the_import_button_and_the_count() {
        let (config, path) = scratch("routes-group");
        let mut page = SettingsScreen::new(&config, &path);
        assert_eq!(page.library_count, 0, "a fresh library holds nothing");
        page.portal = true;
        page.library_count = 47;
        page.group = Group::Routes;

        let ctx = crate::ui::style::headless_context();
        // The page is passed in rather than captured, so the test can go on touching it between frames.
        let frame = |page: &mut SettingsScreen, events: Vec<egui::Event>| {
            let mut action = SettingsAction::None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        // Tall on purpose: the form scrolls, and a row below the fold is not drawn at all.
                        egui::vec2(1200.0, 1400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            (output, action)
        };
        let texts = |output: &egui::FullOutput| -> Vec<String> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect()
        };
        let at = |output: &egui::FullOutput, wanted: &str| -> Option<egui::Pos2> {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == wanted => Some(text.pos),
                    _ => None,
                })
        };

        let (output, action) = frame(&mut page, vec![]);
        assert_eq!(
            action,
            SettingsAction::None,
            "an untouched page asks nothing"
        );
        let drawn = texts(&output);
        assert!(
            drawn.iter().any(|line| line == "47 routes"),
            "the group says how many routes the library holds: {drawn:?}"
        );
        assert!(drawn.iter().any(|line| line == "Import routes"));
        // And its label is **not** a control's label: the button stands beside the page's fields, so it is
        // read at the style's own tier like the toggles next to it („der Text der Toggles sind jetzt zu
        // groß" — the same complaint, the same answer).
        let label = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "Import routes" => {
                    Some(text.galley.job.sections[0].format.font_id.size)
                }
                _ => None,
            })
            .expect("the button is drawn");
        let control = crate::ui::style::CONTROL_PT * page.draft.ui.text_scale.clamp(0.6, 4.0);
        assert!(
            label < control,
            "the import button is labelled like the page's own action: {label} px against a control's {control}"
        );

        // The button is the page's ask: what it does with the answer (the desktop's own dialog, then the
        // copy) is the screen's business.
        let button = at(&output, "Import routes").expect("the button is drawn");
        let at_pos = button + egui::vec2(4.0, 4.0);
        let click = |pressed| {
            vec![egui::Event::PointerButton {
                pos: at_pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let _ = frame(&mut page, vec![egui::Event::PointerMoved(at_pos)]);
        let _ = frame(&mut page, click(true));
        let (_, action) = frame(&mut page, click(false));
        assert_eq!(
            action,
            SettingsAction::Import,
            "the button asks for the import"
        );

        // And a desktop with no file dialog says so where the button stands, instead of leading to one
        // that can only do nothing.
        page.portal = false;
        let (output, _) = frame(&mut page, vec![]);
        let drawn = texts(&output);
        assert!(
            drawn
                .iter()
                .any(|line| line == "47 routes - this desktop has no file dialog to import with"),
            "{drawn:?}"
        );
    }

    /// The labels share **one column**, right-aligned against the control column — the thing asked for by
    /// eye ("die Labels/Werte mittig zur Seite platzieren") — and the form stands **beside the menu** now
    /// rather than in the middle of the page, so what a wider window buys is a wider control column (up to
    /// what the form asks for), not more air on the left.
    #[test]
    fn the_labels_share_one_column_beside_the_menu() {
        /// The x the label column ends at, the x the form's widest line ends at, and where the menu is.
        fn edges(width: f32) -> (f32, f32, f32) {
            let (config, path) = scratch(&format!("form-{width:.0}"));
            let mut page = SettingsScreen::new(&config, &path);
            let ctx = crate::ui::style::headless_context();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(width, 1000.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            let lines: Vec<(&str, f32, f32)> = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text(),
                        text.pos.x,
                        text.pos.x + text.galley.size().x,
                    )),
                    _ => None,
                })
                .collect();
            let drawn = |wanted: &str| -> &(&str, f32, f32) {
                lines
                    .iter()
                    .find(|(text, _, _)| *text == wanted)
                    .unwrap_or_else(|| panic!("{wanted} was not drawn"))
            };
            let menu = crate::ui::style::PAGE_PAD + MENU_W;
            let wide = lines
                .iter()
                .filter(|(_, left, _)| *left > menu)
                .fold(f32::NEG_INFINITY, |all, (_, _, right)| all.max(*right));
            // The group's heading, told from the menu's own item by standing right of the menu — and it starts
            // where the **options** start: the label column's right edge and the row's gap.
            let heading = lines
                .iter()
                .find(|(text, left, _)| *text == "RIDER" && *left > menu)
                .unwrap_or_else(|| panic!("the heading over the form was not drawn: {lines:?}"))
                .1;
            let expected = drawn("Bike").2 + FORM_GAP;
            assert!(
                (heading - expected).abs() < 2.0,
                "the heading starts over the options, not over the labels: {heading:.1} vs {expected:.1}"
            );
            (drawn("Bike").2, drawn("Brakes at").2, wide)
        }

        let (narrow_bike, narrow_brakes, narrow_wide) = edges(700.0);
        let (wide_bike, wide_brakes, wide_wide) = edges(1200.0);

        assert!(
            (narrow_bike - narrow_brakes).abs() < 1.5,
            "one label column: 'Bike' ends at {narrow_bike:.1}, 'Brakes at' at {narrow_brakes:.1}"
        );
        assert!(
            (wide_bike - wide_brakes).abs() < 1.5,
            "one label column in a wide window too: {wide_bike:.1} vs {wide_brakes:.1}"
        );
        assert!(
            (wide_bike - narrow_bike).abs() < 1.5,
            "and it stands beside the menu whatever the window does: {narrow_bike:.1} -> {wide_bike:.1}"
        );
        assert!(
            wide_wide - narrow_wide > 150.0,
            "the control column takes the room a wider window gives it: {narrow_wide:.1} -> {wide_wide:.1}"
        );
    }

    /// A control's explanation belongs on the control's *own* line, not on a line under it ("bitte in
    /// gleiche Zeile wie das Form-Feld"). Checkable as geometry: the note and its own label share a
    /// vertical centre.
    #[test]
    fn a_help_text_sits_on_the_line_of_its_own_field() {
        let (config, path) = scratch("form-help");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = crate::ui::style::headless_context();
        let frame = |page: &mut SettingsScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1200.0, 1400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(&mut page);

        // Two groups hold the rows this is about: the page shows one at a time.
        for (group, rows) in [
            (
                Group::Rider,
                [("Max HR", "0 = from the birth date")].as_slice(),
            ),
            (
                Group::Gearing,
                [
                    ("Trainer's wheel", "m per crank turn / gear ratio"),
                    ("Your bike", "m per crank turn, 0 = no hint"),
                ]
                .as_slice(),
            ),
        ] {
            page.group = group;
            let output = frame(&mut page);
            let centre_y = |wanted: &str| -> f32 {
                output
                    .shapes
                    .iter()
                    .find_map(|clipped| match &clipped.shape {
                        egui::Shape::Text(text) if text.galley.text() == wanted => {
                            Some(text.pos.y + text.galley.size().y / 2.0)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{wanted} was not drawn in {}", group.title()))
            };
            for (label, text) in rows {
                let (field, note) = (centre_y(label), centre_y(text));
                assert!(
                    (field - note).abs() < 8.0,
                    "'{text}' is not on the line of '{label}': {note:.1} vs {field:.1}"
                );
            }
        }
    }

    /// A text field is as tall as the controls beside it ("Born und import from ... bitte vom padding
    /// her so wie das weight-feld"). Bootstrap's `.form-control` is exactly its `.btn`'s height; egui's
    /// own four-by-two margin leaves a field a third shorter than the slider next to it.
    #[test]
    fn a_text_field_is_as_tall_as_the_controls_beside_it() {
        let (config, path) = scratch("form-fields");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = crate::ui::style::headless_context();
        let frame = |page: &mut SettingsScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1200.0, 1400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(&mut page);

        let control = crate::ui::style::ROOT_PT * crate::ui::style::CONTROL_HEIGHT_EM;
        // Two fields out of the form, told apart by their own widths: 150 px for the birth date (the *Rider*
        // group) and 220 for the broker (the *MQTT* group). The fill says it is a field and not the outlined
        // button of the same width.
        for (group, width) in [(Group::Rider, 150.0), (Group::Mqtt, 220.0)] {
            page.group = group;
            let output = frame(&mut page);
            let height = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == crate::ui::style::FIELD_BG
                            && (rect.rect.width() - width).abs() < 1.0 =>
                    {
                        Some(rect.rect.height())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| {
                    panic!("no field {width} px wide was drawn in {}", group.title())
                });
            assert!(
                (height - control).abs() < 2.0,
                "the {width} px field is {height:.1} tall, the controls beside it are {control:.1}"
            );
        }
    }

    /// Everything the page can write has to survive the file and come back — **one assertion**, because
    /// the page's draft is what the file has to give back.
    ///
    /// This is the test that was missing. The passthrough switch used to be written through
    /// `Setting::Text`, i.e. as a TOML *string*: the file got `overlay_passthrough = "true"`, and the
    /// next start refused to run at all — `invalid type: string "true", expected a boolean`. A page
    /// writes a value with a type it picks from the widget, so the type has to be checked against the
    /// file the app itself has to read back.
    ///
    /// The count is the tripwire for the next field added to [`SettingsScreen::changed`]: it fails
    /// here, with the list of keys, instead of failing in the rider's config file a week later.
    #[test]
    fn everything_the_page_can_write_comes_back_out_of_the_file() {
        let (config, path) = scratch("round-trip");
        Config::ensure_file(&path).expect("the template");
        let mut page = SettingsScreen::new(&config, &path);

        page.draft.rider.weight_kg = 82.5;
        page.draft.rider.bike_weight_kg = 7.5;
        page.draft.rider.birth_date = "1980-02-03".into();
        page.draft.rider.hr_max = 172;
        page.draft.surface.crr.street = 0.0045;
        page.draft.surface.crr.gravel = 0.021;
        page.draft.surface.crr.mtb = 0.045;
        page.draft.difficulty.scale = 0.8;
        page.draft.ui.units = "imperial".into();
        page.draft.ui.text_scale = 1.25;
        page.draft.ui.overlay_width = 700.0;
        page.draft.ui.overlay_height = 150.0;
        page.draft.shifting.default_gear = 7;
        page.draft.shifting.wheel_m = 2.15;
        page.draft.shifting.bike_m = 6.4;
        page.draft.shifting.gear_resistance_pct = 0.6;
        page.draft.devices.shifter_name = "QXS-001 Keyboard".into();
        page.draft.devices.shifter_up_key = 163;
        page.draft.devices.shifter_down_key = 165;
        page.draft.devices.shifter_grab = false;
        page.draft.strava.enabled = false;
        page.draft.mqtt.enabled = true;
        page.draft.mqtt.broker = "192.168.1.44".into();
        page.draft.mqtt.port = 1884;
        page.draft.mqtt.base_topic = "bike".into();
        page.draft.mqtt.interval_s = 2.5;
        // `paths.data_dir` is the one key the page does **not** own — it says where the app's data
        // lives, and a page that moved it would point the app at a directory nobody chose. The scratch
        // config carries its own so that no test touches the rider's data, so it goes back to the
        // file's value before the two are compared as one.
        page.draft.paths.data_dir = Config::default().paths.data_dir.clone();

        let written = page.changed();
        assert_eq!(
            written.len(),
            26,
            "a field was added to the page without being added here: {written:?}"
        );
        page.save();

        let text = std::fs::read_to_string(&path).expect("readable");
        let back: Config = toml::from_str(&text)
            .unwrap_or_else(|err| panic!("the file the page wrote does not parse: {err}\n{text}"));
        assert_eq!(
            back, page.draft,
            "the file has to give back exactly what the page showed"
        );
    }

    /// The STRAVA group: the one decision it can make, the app it is registered as, and **the state of the
    /// connection** — which is what it is for. The client id and the secret are the file's (a rider enters
    /// them there, and a value that reaches a screen has been shown), so the group reports them instead of
    /// typing them back in; the trainer flag is not a setting at all.
    #[test]
    fn the_strava_group_reports_the_application_and_the_connection() {
        let (config, path) = scratch("strava-group");
        // The page shows one group at a time, and this test is about the *Strava* one.
        let opened = |config: &Config| {
            let mut page = SettingsScreen::new(config, &path);
            page.group = Group::Strava;
            page
        };
        let token = crate::strava::token_path(&config.data_dir());

        let ctx = crate::ui::style::headless_context();
        let frame = |page: &mut SettingsScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1200.0, 4000.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        let texts = |output: &egui::FullOutput| -> Vec<String> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect()
        };

        // Nothing registered yet: the group says so, and names where the two values go.
        let mut page = opened(&config);
        let drawn = texts(&frame(&mut page));
        for label in ["STRAVA", "Upload", "Application", "Connection"] {
            assert!(drawn.iter().any(|line| line == label), "{label}: {drawn:?}");
        }
        assert!(
            drawn
                .iter()
                .any(|line| line == "none yet - see [strava] in the config file"),
            "{drawn:?}"
        );
        assert!(
            drawn.iter().any(|line| {
                line == "no API application yet - put client_id and client_secret into [strava]"
            }),
            "and the state of the connection with it: {drawn:?}"
        );

        // Registered, still nothing authorized.
        let mut registered = config.clone();
        registered.strava.client_id = "123456".into();
        registered.strava.client_secret = "not-a-secret-in-a-test".into();
        let mut page = opened(&registered);
        let drawn = texts(&frame(&mut page));
        assert!(
            drawn
                .iter()
                .any(|line| line == "123456 (the secret stays in the config file)"),
            "the group names the application it is registered as: {drawn:?}"
        );
        assert!(
            drawn
                .iter()
                .any(|line| line == "not connected - the first upload opens the browser"),
            "registered but never authorized: {drawn:?}"
        );
        assert!(
            !drawn.iter().any(|line| line.contains("not-a-secret")),
            "and never the secret: {drawn:?}"
        );

        // A token: the group says the connection stands, and says nothing about the token itself — no hour,
        // no countdown, nothing a rider would have to read twice.
        let client = crate::strava::Client::from_config(&registered);
        let token_written = crate::strava::Tokens {
            access_token: "bearer-in-a-test".into(),
            refresh_token: "refresh-in-a-test".into(),
            expires_at: crate::strava::now_unix() + 21_600,
            scope: crate::strava::SCOPE.into(),
        };
        crate::strava::save_tokens(&token, &token_written).expect("write the token");
        let mut page = opened(&registered);
        assert_eq!(
            page.strava,
            crate::strava::connection(&client),
            "the page reads the connection when it is opened"
        );
        let drawn = texts(&frame(&mut page));
        assert!(
            drawn.iter().any(|line| line == "connected"),
            "the connection is one line in the group: {drawn:?}"
        );
        for secret in ["bearer-in-a-test", "refresh-in-a-test"] {
            assert!(
                !drawn.iter().any(|shown| shown.contains(secret)),
                "the token must never reach the page: {secret}"
            );
        }

        // The group's one decision is the page's to write, and only when it changed.
        let mut page = opened(&registered);
        assert!(
            page.changed().is_empty(),
            "an untouched page writes nothing"
        );
        page.draft.strava.enabled = false;
        assert_eq!(
            page.changed(),
            vec![("strava", "enabled", crate::config::Setting::Bool(false))],
            "the switch is the one thing this group writes"
        );
    }

    /// The group's heading is white ("die Gruppen-labels ... in weiss"): it is the page's structure, not
    /// another field label, and in the weak grey it reads as one. Every group, since the page shows one at a
    /// time — and the menu beside it names **all ten** whichever one that is, which is what makes the others
    /// reachable at all.
    #[test]
    fn the_group_labels_are_white() {
        let (config, path) = scratch("form-sections");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = crate::ui::style::headless_context();
        let frame = |page: &mut SettingsScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        // Taller than the tallest group, so nothing this test looks for is below the fold.
                        egui::vec2(1200.0, 1400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        let mut latest = frame(&mut page);

        for group in Group::ALL {
            page.group = group;
            let output = frame(&mut page);
            let title = group.title();
            // The heading is told from the menu's own item by where it was drawn: the menu is one column on
            // the left, and the heading is the same words over the form.
            let heading = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == title => Some(text),
                    _ => None,
                })
                .max_by(|a, b| a.pos.x.partial_cmp(&b.pos.x).unwrap())
                .unwrap_or_else(|| panic!("{title} was not drawn"));
            let colour = heading.galley.job.sections[0].format.color;
            assert_eq!(
                colour,
                egui::Color32::WHITE,
                "'{title}' is drawn in {colour:?}"
            );
            assert!(
                heading.pos.x > crate::ui::style::PAGE_PAD + MENU_W,
                "'{title}' is the heading over the form, not the menu's own item: at {}",
                heading.pos.x
            );
            latest = output;
        }

        // The menu, with the last group on show: every group is named there.
        let output = latest;
        let menu: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.pos.x < crate::ui::style::PAGE_PAD + MENU_W => {
                    Some(text.galley.text())
                }
                _ => None,
            })
            .collect();
        for group in Group::ALL {
            assert!(
                menu.contains(&group.title()),
                "the menu does not name {}: {menu:?}",
                group.title()
            );
        }
    }

    /// The page keeps its distance from the window's own edges ("noch ein Fenster-Padding für diese
    /// Ansicht"): nothing it draws comes closer than [`crate::ui::style::LEAST_PAD`] to an edge. Checked
    /// over every rectangle and every line of text it paints, so the header row is in it as much as the
    /// form. The helper itself is pinned in `ui::style`.
    #[test]
    fn nothing_is_drawn_closer_to_the_edge_than_the_window_padding() {
        use crate::ui::style::LEAST_PAD;

        let (config, path) = scratch("form-padding");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = crate::ui::style::headless_context();
        let screen = egui::vec2(1200.0, 900.0);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), screen)),
                ..Default::default()
            },
            |ui| {
                let _ = page.ui(ui);
            },
        );
        output.textures_delta.clear();

        let (mut left, mut right, mut top) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY);
        for clipped in &output.shapes {
            let rect = match &clipped.shape {
                egui::Shape::Text(text) => {
                    Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                }
                egui::Shape::Rect(shape) => Some(shape.rect),
                _ => None,
            };
            if let Some(rect) = rect {
                left = left.min(rect.left());
                right = right.max(rect.right());
                top = top.min(rect.top());
            }
        }

        assert!(
            left >= LEAST_PAD,
            "something is drawn at x={left:.1}; a window edge gets at least {LEAST_PAD}"
        );
        assert!(
            right <= screen.x - LEAST_PAD,
            "something reaches x={right:.1} of {:.0}",
            screen.x
        );
        assert!(
            top >= LEAST_PAD,
            "something is drawn at y={top:.1}; a window edge gets at least {LEAST_PAD}"
        );
    }

    /// The foot carries the page's **state**, not the file. The config's own path stood under the buttons
    /// as small print, with "only what you change is written, in place" beside it; both are gone — the path
    /// now travels in the box a save answers with, where a rider reads it the one time he asks
    /// ("bei klick auf Save-Button soll diese Info in einer Dialogbox erscheinen"). What is left in the
    /// corner is the small line every page keeps: the reminder that something is unsaved. Its size and its
    /// place are geometry, so they are read off the text that is drawn.
    #[test]
    fn the_foot_carries_the_state_and_not_the_path() {
        use crate::ui::style::{PAGE_PAD, ROOT_PT};

        let (config, path) = scratch("foot-state");
        let mut page = SettingsScreen::new(&config, &path);
        // One edit, so the foot has its line: the reminder is the page's state, and a state is what the
        // foot is for now.
        page.draft.rider.weight_kg = 79.5;
        let ctx = crate::ui::style::headless_context();
        let screen = egui::vec2(1200.0, 900.0);
        let mut frame = || {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), screen)),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            (output, page.foot_height)
        };
        // The foot is a panel, and egui clips a panel to the size it had last frame — so the page asks for
        // the frame that settles it (asserted, because without that request the clipped strip is what stays
        // on an idle screen), and the frame after that is the one a rider sees: the strip is as tall as its
        // content (the buttons *and* the line) and no longer growing.
        let _ = frame();
        assert!(
            ctx.has_requested_repaint(),
            "the page asks for the frame that settles its foot"
        );
        let (_, second) = frame();
        let (_, third) = frame();
        assert_eq!(
            second, third,
            "the strip has settled at {second} px, and it was {third} px a frame later"
        );
        assert!(
            second > 40.0,
            "the strip carries its buttons and its line, not one control: {second} px"
        );
        let (output, _) = frame();
        let drawn: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        let (left, bottom, size) = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text)
                    if text
                        .galley
                        .text()
                        .contains("unsaved changes - s writes them") =>
                {
                    Some((
                        text.pos.x,
                        text.pos.y + text.galley.size().y,
                        text.galley.job.sections[0].format.font_id.size,
                    ))
                }
                _ => None,
            })
            .expect("the page's state line has to be drawn");

        let help = 12.0 * config.ui.text_scale.clamp(0.6, 4.0);
        assert!(
            size <= ROOT_PT,
            "no bigger than a form's label: {size} px against {ROOT_PT}"
        );
        assert!(
            size < help,
            "and smaller than every other small line on the page ({help} px): {size}"
        );
        assert!(
            (left - PAGE_PAD).abs() < 1.5,
            "it sits at the left edge of the page: x={left:.1}, the padding is {PAGE_PAD}"
        );
        // The bottom panel keeps a strip of its own (the height of a control), so the line sits a few
        // pixels above the padding rather than flush with it — it is in the window's bottom strip, and
        // that is what matters. It must not reach into the padding, and it must be far below the form.
        assert!(
            bottom >= screen.y * 0.9 && bottom <= screen.y - PAGE_PAD + 1.0,
            "it sits at the bottom: it ends at {bottom:.1} of {:.0}",
            screen.y
        );
        // And the file is not named anywhere on the page any more: the path is the box's business.
        let file = path.display().to_string();
        assert!(
            !drawn.iter().any(|line| line.contains(&file)),
            "the page still names its file: {drawn:?}"
        );
        assert!(
            !drawn
                .iter()
                .any(|line| line.contains("only what you change is written")),
            "the small print about the writer is gone: {drawn:?}"
        );
    }

    /// A page that was opened and left alone writes nothing at all — not even the file — and says so in the
    /// box rather than leaving the save unanswered.
    #[test]
    fn a_page_nobody_touched_writes_nothing() {
        let (config, path) = scratch("untouched");
        let mut page = SettingsScreen::new(&config, &path);
        let (title, message) = page.save();
        assert_eq!(title, "Nothing to save");
        assert!(
            message.contains("left alone"),
            "the box says the save did nothing: {message}"
        );
        assert!(!path.exists(), "no file, because there was nothing to say");
    }

    /// The page opens on the config it was given, which is what makes it a settings page rather than
    /// a form of defaults.
    #[test]
    fn the_page_opens_on_the_config_it_was_given() {
        let (mut config, path) = scratch("given");
        config.rider.weight_kg = 91.0;
        config.ui.units = "imperial".into();
        config.surface.kind = crate::config::SurfaceKind::Mtb;
        let page = SettingsScreen::new(&config, &path);

        assert!((page.config().rider.weight_kg - 91.0).abs() < 1e-9);
        assert_eq!(page.config().ui.units, "imperial");
        assert_eq!(page.config().surface.kind, crate::config::SurfaceKind::Mtb);
        assert!(!page.unsaved());
    }

    /// The capture takes the code of the button that was actually pressed — the whole point of it:
    /// a media remote sends keyboard codes, and nobody can read "163" off a handlebar.
    #[test]
    fn a_captured_key_lands_in_the_field_it_was_asked_for() {
        let (config, path) = scratch("learn-up");
        let mut page = SettingsScreen::new(&config, &path);
        let (sender, events) = std::sync::mpsc::channel();
        page.learn = Some(Learn {
            direction: LearnDirection::Up,
            events,
            started: std::time::Instant::now(),
            stop: Default::default(),
        });

        // A held key repeats and a release is not a button: only the press counts, and the repeat
        // that follows it is *after* the capture already took the code.
        sender
            .send(crate::input::KeyEvent {
                code: 164,
                state: crate::input::KeyState::Repeat,
            })
            .unwrap();
        page.poll_learn();
        assert!(page.learn.is_some(), "a repeat is not a press");
        assert_eq!(page.draft.devices.shifter_up_key, 115, "nothing taken yet");

        sender
            .send(crate::input::KeyEvent {
                code: 163,
                state: crate::input::KeyState::Pressed,
            })
            .unwrap();
        page.poll_learn();
        assert_eq!(page.draft.devices.shifter_up_key, 163);
        assert_eq!(
            page.draft.devices.shifter_down_key, 114,
            "the other one is untouched"
        );
        assert!(page.learn.is_none(), "the capture is over");
        assert!(
            page.status
                .as_deref()
                .is_some_and(|text| text.contains("163")),
            "the page has to say which code it took: {:?}",
            page.status
        );
        assert!(
            page.unsaved(),
            "and the value is a change the rider can save"
        );
    }

    #[test]
    fn a_capture_that_hears_nothing_gives_up_and_says_so() {
        let (config, path) = scratch("learn-timeout");
        let mut page = SettingsScreen::new(&config, &path);
        let (_sender, events) = std::sync::mpsc::channel();
        page.learn = Some(Learn {
            direction: LearnDirection::Down,
            events,
            started: std::time::Instant::now() - LEARN_WINDOW,
            stop: Default::default(),
        });
        page.poll_learn();
        assert!(page.learn.is_none(), "the capture ends itself");
        assert_eq!(
            page.draft.devices.shifter_down_key, 114,
            "and nothing was taken"
        );
        assert!(
            page.status
                .as_deref()
                .is_some_and(|text| text.contains("no key")),
            "silence has to be explained: {:?}",
            page.status
        );
    }

    /// Without a device there is nothing to listen to, and the page says that instead of offering
    /// two buttons that do nothing.
    #[test]
    fn a_capture_without_a_device_says_what_is_missing() {
        let (config, path) = scratch("learn-no-device");
        let mut page = SettingsScreen::new(&config, &path);
        assert!(page.draft.devices.shifter_name.is_empty());
        page.start_learn(LearnDirection::Up);
        assert!(page.learn.is_none());
        assert!(
            page.status
                .as_deref()
                .is_some_and(|text| text.contains("choose a shifter device")),
            "{:?}",
            page.status
        );
    }

    /// The reminder that something is unsaved is the page's **state**, and it sits in its foot, under the
    /// buttons it belongs to — not in the form above the Save button ("unsaved changes ... steht über dem
    /// Save button"). It also always says what is true *now*: after a save the reminder is gone, and the
    /// first edit brings it back. What a save **answers** is not in this foot at all — it is the box the
    /// screen puts over the page (`StartScreen::settings_ui`), which is why it is not looked for here.
    #[test]
    fn the_unsaved_reminder_is_the_foots_line_and_a_save_does_not_take_its_place() {
        let (config, path) = scratch("foot-note");
        Config::ensure_file(&path).expect("the template");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = crate::ui::style::headless_context();
        let screen = egui::vec2(1200.0, 900.0);
        let frame = |page: &mut SettingsScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), screen)),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        // `text.pos` is where a galley landed on the screen — its own rect starts at zero, so the position
        // is the thing that can be compared.
        let line_of = |output: &egui::FullOutput, wanted: &str| -> Option<f32> {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == wanted => Some(text.pos.y),
                    _ => None,
                })
        };
        let unsaved = "unsaved changes - s writes them, esc leaves them alone";
        // The foot is a panel and egui clips it to last frame's height, so the settled frame is the third
        // one — the same three frames the foot test walks through.
        page.draft.rider.weight_kg = 79.5;
        for _ in 0..3 {
            let _ = frame(&mut page);
        }
        let output = frame(&mut page);
        let save = line_of(&output, "Save").expect("the Save button is drawn");
        let note = line_of(&output, unsaved).expect("the page says that something is unsaved");
        assert!(
            note > save,
            "the note belongs under the button, not above it ({note} vs {save})"
        );

        // The save answers — with a box, which this page never draws itself. The page's own foot does not
        // take the answer's place: what it says about the save is nothing, and the reminder simply has
        // nothing to remind of any more.
        let (title, message) = page.save();
        assert_eq!(title, "Settings saved");
        assert!(message.starts_with("saved rider.weight_kg"), "{message}");
        for _ in 0..3 {
            let _ = frame(&mut page);
        }
        let output = frame(&mut page);
        assert!(
            line_of(&output, "saved rider.weight_kg").is_none(),
            "the save's answer is a box, not a line in the foot"
        );
        assert!(
            line_of(&output, unsaved).is_none(),
            "and the file is what the page says now, so there is nothing unsaved"
        );

        // The next edit is the truth again.
        page.draft.rider.weight_kg = 80.5;
        for _ in 0..3 {
            let _ = frame(&mut page);
        }
        let output = frame(&mut page);
        assert!(
            line_of(&output, unsaved).is_some(),
            "the reminder is back after an edit"
        );
    }

    /// The Bluetooth list is what the scan found **plus** every device the file remembers: an assignment
    /// whose device is switched off has to stay visible, because "is the trainer properly assigned?" is
    /// the question a rider opens this page to answer.
    #[test]
    fn a_remembered_device_stays_on_the_list_when_the_radio_does_not_see_it() {
        let mut roles = crate::config::Roles::new();
        roles.insert("trainer".to_string(), "C8:47:8C:12:34:56".to_string());
        let found = vec![crate::ble::DeviceInfo {
            name: "H6M 12345".to_string(),
            address: "AA:BB:CC:DD:EE:FF".to_string(),
            rssi: Some(-57),
            advertises_hrs: true,
            ..Default::default()
        }];

        let rows = listed_devices(&found, &roles);
        assert_eq!(rows.len(), 2, "the scan's device and the remembered one");
        assert!(rows[0].in_range, "the scan saw this one");
        assert_eq!(rows[0].rssi, Some(-57));
        assert_eq!(
            rows[0].serves,
            vec![Purpose::Ride(crate::ble::Role::Strap)],
            "a strap advertises the Heart Rate service, and nothing else"
        );
        assert!(!rows[1].in_range, "nothing saw the assigned trainer");
        assert_eq!(
            rows[1].name, "C8:47:8C:12:34:56",
            "no name ever came with it"
        );
        assert!(
            rows[1].serves.is_empty(),
            "of a device that is switched off, nothing is known to serve"
        );

        // Which purpose a row carries is read off the file, and the case it was written in is nobody's
        // business.
        assert_eq!(
            assigned_role(&roles, "c8:47:8c:12:34:56"),
            Some(Purpose::Ride(crate::ble::Role::Trainer))
        );
        assert_eq!(assigned_role(&roles, "AA:BB:CC:DD:EE:FF"), None);
    }

    /// The list is ordered by what the rider can reach: nearest first, and what the scan did not see
    /// (an assignment whose device is asleep) last — it is a row to check, not one to assign from.
    #[test]
    fn the_nearest_device_is_first_and_the_remembered_ones_are_last() {
        let mut roles = crate::config::Roles::new();
        roles.insert("strap".to_string(), "AA:AA:AA:AA:AA:AA".to_string());
        let found = vec![
            crate::ble::DeviceInfo {
                name: "far away".to_string(),
                address: "11:11:11:11:11:11".to_string(),
                rssi: Some(-88),
                advertises_hrs: true,
                ..Default::default()
            },
            crate::ble::DeviceInfo {
                name: "on the handlebar".to_string(),
                address: "22:22:22:22:22:22".to_string(),
                rssi: Some(-42),
                advertises_hrs: true,
                ..Default::default()
            },
            crate::ble::DeviceInfo {
                name: "no reading".to_string(),
                address: "33:33:33:33:33:33".to_string(),
                rssi: None,
                advertises_hrs: true,
                ..Default::default()
            },
        ];

        let rows = listed_devices(&found, &roles);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "on the handlebar",
                "far away",
                "no reading",
                "AA:AA:AA:AA:AA:AA"
            ],
            "strongest first, no reading next, and the one that is not here last"
        );
    }

    /// The levels are the rider's own: one more is one step further, and the last one stays — a fan with
    /// no level never runs, and the switch at the top of the group is what says so.
    #[test]
    fn a_level_can_be_added_and_the_last_one_cannot_be_dropped() {
        let (config, path) = scratch("fan-levels");
        Config::ensure_file(&path).expect("the template");
        let mut page = SettingsScreen::new(&config, &path);
        let before = page.draft.fan.curve.clone();

        page.add_level();
        let after = page.draft.fan.curve.clone();
        assert_eq!(after.len(), before.len() + 1, "one level more");
        assert_eq!(
            after[after.len() - 1][0],
            before[before.len() - 1][0] + 50.0,
            "half a band above the last one"
        );
        assert_eq!(
            after[after.len() - 1][1],
            before[before.len() - 1][1],
            "and asking for the same speed"
        );

        while page.draft.fan.curve.len() > 1 {
            page.remove_level(0);
        }
        assert_eq!(page.draft.fan.curve.len(), 1);
        page.remove_level(0);
        assert_eq!(page.draft.fan.curve.len(), 1, "the last level stays");
    }

    /// The levels go into the file as TOML — an array of pairs, not a quoted string: written as text, the
    /// next start would refuse to read a fan's levels, exactly as it once refused a quoted boolean.
    #[test]
    fn the_levels_are_written_as_an_array_and_not_as_text() {
        let (config, path) = scratch("fan-curve");
        Config::ensure_file(&path).expect("the template");
        let mut page = SettingsScreen::new(&config, &path);
        page.add_level();

        let written: Vec<(String, String)> = page
            .changed()
            .iter()
            .filter(|(section, _, _)| *section == "fan")
            .map(|(_, key, value)| (key.to_string(), value.toml()))
            .collect();
        assert_eq!(written.len(), 1, "only the levels changed");
        assert_eq!(written[0].0, "curve");
        assert!(
            written[0].1.starts_with("[[10, 15]"),
            "an array of pairs: {}",
            written[0].1
        );
        assert!(!written[0].1.starts_with('"'), "and not a string");
    }

    /// A fan is offered where a rider assigns his devices, and it is the *only* purpose offered for a
    /// device whose advertisement says "SwitchBot fan" — one name, and the worker looks for exactly this
    /// key in the config (`crate::ble::fan::ROLE`).
    #[test]
    fn a_switchbot_fan_is_offered_as_a_fan_and_assigned_under_its_own_key() {
        let (config, path) = scratch("fan-role");
        Config::ensure_file(&path).expect("the template");
        let mut page = SettingsScreen::new(&config, &path);

        // The rider's fan as it announces itself: SwitchBot's service record, plus the measured state
        // bytes — the address is made up, as in every fixture.
        page.found.push(crate::ble::DeviceInfo {
            name: "WoFan2".to_string(),
            address: "AA:BB:CC:DD:EE:FF".to_string(),
            rssi: Some(-49),
            // `0xFD3D`: the spelling the advertisement actually arrives in (measured).
            service_data: vec![("0xFD3D".to_string(), vec![0x7E, 0x40, 0x41])],
            manufacturer_data: vec![(
                crate::ble::switchbot::COMPANY_ID,
                vec![0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x07, 0x9C, 0x41, 0x28],
            )],
            ..Default::default()
        });
        // A SwitchBot device of another kind: it must not be offered as a fan.
        page.found.push(crate::ble::DeviceInfo {
            name: "Meter".to_string(),
            address: "11:22:33:44:55:66".to_string(),
            service_data: vec![("0xFD3D".to_string(), vec![0x64, 0x40, 0x41])],
            manufacturer_data: vec![(
                crate::ble::switchbot::COMPANY_ID,
                vec![0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x07, 0x9C, 0x41, 0x28],
            )],
            ..Default::default()
        });

        let rows = listed_devices(&page.found, &page.draft.devices.roles);
        assert_eq!(
            rows[0].serves,
            vec![Purpose::Fan],
            "a fan serves the fan purpose and nothing else"
        );
        assert!(
            rows[1].serves.is_empty(),
            "a SwitchBot meter is not a fan, so nothing is offered for it"
        );

        page.assign("AA:BB:CC:DD:EE:FF", Some(Purpose::Fan));
        let written: Vec<(String, String)> = page
            .changed()
            .iter()
            .filter(|(section, _, _)| *section == "devices.roles")
            .map(|(_, key, value)| (key.to_string(), value.toml()))
            .collect();
        assert_eq!(written.len(), 1, "one line, the fan's");
        assert_eq!(written[0].0, crate::ble::fan::ROLE);
        assert!(
            written[0].1.contains("AA:BB:CC:DD:EE:FF"),
            "and it holds the address the worker will look for: {}",
            written[0].1
        );
    }

    /// Assigning a device is one line per purpose; moving it takes the old line away with it; clearing it
    /// writes the empty value the file uses for "not assigned" — and the file, read back, is the proof.
    #[test]
    fn assigning_a_device_writes_the_address_and_clearing_it_blanks_the_line() {
        // The page opens on a config that already has an assignment, because that is the case that
        // matters: moving a device has to blank the line it leaves.
        let (mut config, path) = scratch("assign");
        config
            .devices
            .roles
            .insert("trainer".to_string(), "C8:47:8C:12:34:56".to_string());
        Config::ensure_file(&path).expect("the template");
        let mut page = SettingsScreen::new(&config, &path);
        let roles_of = |page: &SettingsScreen| -> Vec<(String, String)> {
            page.changed()
                .iter()
                .filter(|(section, _, _)| *section == "devices.roles")
                .map(|(_, key, value)| (key.to_string(), value.toml()))
                .collect()
        };

        assert!(
            roles_of(&page).is_empty(),
            "a page nobody touched writes nothing, assignments included"
        );

        page.assign(
            "C8:47:8C:12:34:56",
            Some(Purpose::Ride(crate::ble::Role::Strap)),
        );
        assert_eq!(
            roles_of(&page),
            vec![
                // In the order the page offers the purposes, which is also the order the lines land in.
                ("trainer".to_string(), "\"\"".to_string()),
                ("strap".to_string(), "\"C8:47:8C:12:34:56\"".to_string()),
            ],
            "the device moved, and the purpose it left is blanked rather than deleted"
        );

        page.save();
        let back = Config::load(&path).expect("the file the page wrote parses");
        assert_eq!(
            back.devices.roles.get("strap").map(String::as_str),
            Some("C8:47:8C:12:34:56")
        );
        assert_eq!(
            back.devices.roles.get("trainer").map(String::as_str),
            Some("")
        );

        // Taking the purpose away leaves the address nowhere in the file.
        page.assign("C8:47:8C:12:34:56", None);
        page.save();
        let back = Config::load(&path).expect("parses");
        assert_eq!(
            back.devices.roles.get("strap").map(String::as_str),
            Some("")
        );
    }

    /// A device the scan found stands on the page with its address, what the scan came to, and every
    /// purpose one click away — the whole feature, without a radio in the room.
    #[test]
    fn a_scanned_device_is_listed_with_its_address_and_its_purposes() {
        let (config, path) = scratch("scan-list");
        let mut page = SettingsScreen::new(&config, &path);
        // A strap (the Heart Rate service is advertised) and a device that serves no purpose this app
        // has — a headset, a phone, or the handlebar remote, whose dual-mode chip advertises without
        // offering a single GATT service.
        page.found.push(crate::ble::DeviceInfo {
            name: "H6M 12345".to_string(),
            address: "AA:BB:CC:DD:EE:FF".to_string(),
            rssi: Some(-61),
            advertises_hrs: true,
            ..Default::default()
        });
        page.found.push(crate::ble::DeviceInfo {
            name: "Jabra Evolve2 65 Flex".to_string(),
            address: "11:22:33:44:55:66".to_string(),
            ..Default::default()
        });
        // And a Zwift Click shell, whose only purpose is the one it advertises through Zwift's own
        // manufacturer record.
        page.found.push(crate::ble::DeviceInfo {
            name: "Zwift Click".to_string(),
            address: "22:33:44:55:66:77".to_string(),
            manufacturer_data: vec![(crate::ble::zwift::ZWIFT_COMPANY_ID, vec![0x0A])],
            ..Default::default()
        });
        page.scan_note = Some("1 device in range".to_string());
        page.group = Group::Devices;
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1200.0, 1400.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = page.ui(ui);
            },
        );
        output.textures_delta.clear();
        let texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();

        for wanted in [
            "BLUETOOTH DEVICES",
            "H6M 12345",
            "Jabra Evolve2 65 Flex",
            "Zwift Click",
        ] {
            assert!(texts.contains(&wanted), "'{wanted}' is missing: {texts:?}");
        }
        assert!(
            texts.iter().any(|text| text.contains("AA:BB:CC:DD:EE:FF")),
            "the address is what an assignment stores: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("-61 dBm")),
            "how loud the device is tells a rider which of two is the near one: {texts:?}"
        );
        // Only the purpose that fits: a strap can be the strap, and offering it as the trainer would
        // let a rider assign a device the app cannot connect to.
        assert!(
            texts.contains(&"strap"),
            "the strap's own purpose: {texts:?}"
        );
        assert!(
            !texts.contains(&"trainer"),
            "a heart-rate strap is not a trainer: {texts:?}"
        );
        assert!(
            texts.contains(&"pucks"),
            "the pucks are a purpose of their own"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.contains("no purpose this app can use")),
            "a device the app cannot speak to has to say so: {texts:?}"
        );
    }

    /// The form keeps the page's own inset from the **scroll bar**. It is the one page of the app that
    /// scrolls a whole form, and the bar is painted over the scroll area's own right edge — so a form laid
    /// out across the whole area ends on the bar, and its longest hints are drawn *under* it ("damit
    /// Optionen nicht direkt an der Scrollbar kleben"). Read off the drawn shapes and the clip they were
    /// drawn under: nothing of the form may reach the strip the bar stands in, not even a clipped edge.
    #[test]
    fn the_form_keeps_the_page_inset_from_the_scroll_bar() {
        let (config, path) = scratch("scroll-inset");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = crate::ui::style::headless_context();
        let width = 900.0;
        let height = 1400.0;
        let mut frame = || {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(width, height),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        // The strip is a panel, so it settles on the frame after it first appears.
        let _ = frame();
        let _ = frame();
        let output = frame();

        // The two lines that bound the scroll area: the page's own header above it (which is not part of the
        // form) and the foot's line below it. The strip under it is a panel of its own and keeps the same
        // inset through the page's padding.
        let at = |label: &str| -> f32 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.y),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{label} was not drawn"))
        };
        let (head, foot) = (at("Settings"), at("Save"));
        let line = width - crate::ui::style::PAGE_PAD;

        let mut lines = 0;
        let mut wraps = 0;
        for clipped in &output.shapes {
            let egui::Shape::Text(text) = &clipped.shape else {
                continue;
            };
            if !(text.pos.y > head && text.pos.y < foot) {
                continue;
            }
            let painted = (text.pos.x + text.galley.size().x).min(clipped.clip_rect.max.x);
            assert!(
                painted <= line + 0.5,
                "{:?} reaches {painted}, and the bar stands from {line} on",
                text.galley.text()
            );
            if text.galley.rows.len() > 1 {
                wraps += 1;
            }
            lines += 1;
        }
        assert!(lines > 20, "the form was drawn: {lines} lines");
        assert!(
            wraps > 0,
            "a hint that is longer than its room wraps in it instead of running at the bar: {wraps}"
        );
    }

    /// The page **scrolls**: a group can be taller than the window (a scan that found a dozen devices), and
    /// nothing about the layout above may cost it that — a clip rect belongs to the content and would travel
    /// with it, which is a page whose lower half cannot be reached at all. Read off the drawn lines: the
    /// wheel carries them up.
    #[test]
    fn the_form_scrolls_rather_than_being_cut_at_the_window() {
        let (config, path) = scratch("scrolls");
        let mut page = SettingsScreen::new(&config, &path);
        // An group that is taller than the window: a scan that found a dozen devices.
        page.group = Group::Devices;
        for index in 0..12 {
            page.found.push(crate::ble::DeviceInfo {
                name: format!("Device {index:02}"),
                address: format!("AA:BB:CC:DD:EE:{index:02X}"),
                rssi: Some(-60 - index),
                advertises_hrs: true,
                ..Default::default()
            });
        }
        let ctx = crate::ui::style::headless_context();
        let (width, height) = (900.0, 700.0);
        let frame = |page: &mut SettingsScreen, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(width, height),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        // The strip is a panel, so it settles on the frame after it first appears.
        let _ = frame(&mut page, vec![]);
        let _ = frame(&mut page, vec![]);
        let before = frame(&mut page, vec![]);
        // Every line the page drew, by its words: egui culls what is out of sight, so a line that is drawn
        // in **both** frames is the one the move can be read off.
        let lines_of = |output: &egui::FullOutput| -> std::collections::BTreeMap<String, f32> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((text.galley.text().to_string(), text.pos.y)),
                    _ => None,
                })
                .collect()
        };
        let still = |output: &egui::FullOutput| -> f32 {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.pos.y),
                    _ => None,
                })
                .fold(f32::NEG_INFINITY, f32::max)
        };
        // A ride's own rows go far below a 700 pt window: what is down there has to be reachable.
        let bottom = height - crate::ui::style::PAGE_PAD;
        assert!(
            still(&before) > bottom,
            "the form reaches past the window on purpose: it ends at {}",
            still(&before)
        );
        let seen = lines_of(&before);

        // The wheel over the form: down, then the frames egui smooths the move over.
        let mut events = vec![egui::Event::PointerMoved(egui::pos2(
            width / 2.0,
            height / 2.0,
        ))];
        events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::default(),
        });
        let mut after = frame(&mut page, events);
        for _ in 0..4 {
            after = frame(&mut page, vec![]);
        }
        let after = lines_of(&after);
        let moved = seen
            .iter()
            .filter_map(|(label, was)| after.get(label).map(|now| was - now))
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            moved > 100.0,
            "the wheel carries the form up: the deepest line that stayed in sight moved {moved}"
        );
    }
    /// The menu **picks the group**, and the form under it shows *only* that one — a click on an item, and the
    /// arrow keys, which is the pair a rider has (the page's own keys are `s` and `esc`, and the groups are the
    /// one thing here that is not a field).
    #[test]
    fn the_menu_picks_the_group_and_the_page_shows_only_it() {
        let (config, path) = scratch("menu-picks");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = crate::ui::style::headless_context();
        let frame = |page: &mut SettingsScreen, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1200.0, 1000.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = page.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        let says = |output: &egui::FullOutput, needle: &str| -> bool {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text() == needle,
                _ => false,
            })
        };
        let key = |key: egui::Key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }]
        };

        // It opens on the *Rider* group: the menu marks it, and only its rows are drawn.
        let _ = frame(&mut page, vec![]);
        let output = frame(&mut page, vec![]);
        assert!(says(&output, "Weight"), "the first group is on show");
        assert!(!says(&output, "Start gear"), "and no other one is");

        // A click on the menu's *Gearing* item.
        let at = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "GEARING" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("the menu names every group");
        let click = |pressed| {
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let _ = frame(&mut page, vec![egui::Event::PointerMoved(at)]);
        let _ = frame(&mut page, click(true));
        let _ = frame(&mut page, click(false));
        let output = frame(&mut page, vec![]);
        assert_eq!(page.group, Group::Gearing, "the click picks the group");
        assert!(
            says(&output, "Start gear"),
            "and its rows are the ones on show"
        );
        assert!(!says(&output, "Weight"), "and the ones before are gone");

        // The arrow keys walk the groups, and stop at the ends.
        let _ = frame(&mut page, key(egui::Key::ArrowDown));
        assert_eq!(page.group, Group::Devices, "down is the next group");
        let _ = frame(&mut page, key(egui::Key::ArrowUp));
        let _ = frame(&mut page, key(egui::Key::ArrowUp));
        assert_eq!(page.group, Group::Display, "up walks back");
        for _ in 0..12 {
            let _ = frame(&mut page, key(egui::Key::ArrowUp));
        }
        assert_eq!(
            page.group,
            Group::Rider,
            "and the first group is where it stops"
        );
        for _ in 0..12 {
            let _ = frame(&mut page, key(egui::Key::ArrowDown));
        }
        assert_eq!(
            page.group,
            Group::Mqtt,
            "and the last one, where the wheel ends too"
        );
    }
}
