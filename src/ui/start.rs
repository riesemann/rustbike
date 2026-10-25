//! The start screen: pick a route, pick what you are riding on it, ride.
//!
//! It is the window's first face when no route was given on the command line, and
//! it exists because two decisions belong before the ride rather than inside it:
//! **which route** (the library, with `i` to pull in new files) and **what surface**
//! (street, gravel, mtb — the rolling resistance, which is what makes the ride cost
//! what the rider's real ride costs).
//!
//! Keyboard first, like the rest of the app: the rider is standing next to the bike,
//! not hunting for a cursor. The mouse works too, but nothing here needs it.

use std::path::PathBuf;

use egui::{Color32, RichText, Ui};

use crate::config::{Config, Profile as ProfileConfig, Surface, SurfaceKind, SurfaceMode};
use crate::library::Library;
use crate::ride::Resistance;
use crate::training::{self, TrainingProfile};
use crate::ui::dialog::{Dialog, DialogAction};
use crate::ui::history::{Again, HistoryAction, HistoryScreen};
use crate::ui::profile::{PREVIEW, preview, preview_grades};
use crate::ui::settings::{SettingsAction, SettingsScreen};
use crate::ui::style::ROW_PT;

/// What the start screen wants the window to do next.
#[derive(Debug, Clone, PartialEq)]
pub enum StartAction {
    None,
    /// Close the window.
    Quit,
    /// Ride this file with this resistance.
    Ride(PathBuf, Resistance),
    /// Ride a built-in training profile with this resistance.
    Profile(&'static TrainingProfile, Resistance),
}

/// A route as the list and the question name it: what it is called, how long it is, how much it climbs.
///
/// One function for both, because the question the list asks ("Start now?") has to be about the row the
/// rider picked: two spellings of the same route would eventually disagree, and the box would name
/// something the list does not.
fn route_summary(name: &str, distance_m: Option<f64>, ascent_m: Option<f64>) -> String {
    match distance_m {
        Some(distance_m) => format!(
            "{}  -  {:.1} km, +{:.0} m",
            name,
            distance_m / 1000.0,
            ascent_m.unwrap_or(0.0)
        ),
        None => name.to_string(),
    }
}

/// One row of the built-in sessions: the summary plus what the session is for.
fn profile_line(profile: &TrainingProfile) -> String {
    format!(
        "{}  -  {}",
        route_summary(
            profile.name,
            Some(profile.distance_m()),
            Some(profile.gain_m())
        ),
        profile.note
    )
}

/// One row of the rider's own routes: the summary, with what could not be read about it said instead of
/// numbers — a file that is listed with a reason beats one that quietly goes missing.
fn file_line(route: &crate::library::RouteFile) -> String {
    match (&route.error, route.distance_m) {
        (Some(error), _) => format!("{}  -  unreadable: {error}", route.name),
        (None, Some(_)) => format!(
            "{}, {} climb(s)",
            route_summary(&route.name, route.distance_m, route.ascent_m),
            route.climbs
        ),
        (None, None) => format!("{}  -  no elevation data", route.name),
    }
}

/// What a box that is up is asking for: what its affirmative answer means.
#[derive(Debug, Clone, PartialEq)]
enum Ask {
    /// Leaving the app.
    Quit,
    /// Starting the ride the list handed back: the route is already known, and this is the last word on
    /// whether it happens now.
    Start(StartAction),
    /// Nothing: a box that only has to be read.
    Nothing,
}

/// The start screen's state.
pub struct StartScreen {
    library: Library,
    selected: usize,
    /// The settings page, while it is open. `None` means the route list is what is up.
    settings: Option<SettingsScreen>,
    /// The ride list, while it is open — the archive in the place of the route list, which is where a
    /// rider goes looking for a route they have already ridden.
    history: Option<HistoryScreen>,
    /// A box over the screen, and what its affirmative answer means.
    dialog: Option<(Dialog, Ask)>,
    /// The config as the screen has it: kept so the settings page can be opened from the list, and
    /// so what it saved can be picked up again. The fields below mirror the parts the list needs.
    config: Config,
    /// The surfaces and their rolling resistance, as the config has them.
    surface: Surface,
    /// The surface chosen for this ride; starts at the config's.
    kind: SurfaceKind,
    difficulty: f64,
    /// What the last import (or a refused start) said — in the foot of the screen, and in the
    /// terminal, where it survives the screen.
    status: Option<String>,
    /// Whether that line is a fault: the same line, in the colour faults are written in.
    status_is_error: bool,
    import_dir: PathBuf,
    profile_cfg: ProfileConfig,
    /// The difficulty and surface the config starts with: what a choice made here is
    /// compared against before it is written back.
    configured_difficulty: f64,
    configured_kind: SurfaceKind,
    /// The config file a choice made by feel is written back to.
    config_path: PathBuf,
    scale: f32,
    /// How tall the foot of the screen was last time it was drawn.
    ///
    /// egui lays a panel out from the height it had **last frame**, so the frame in which the foot grows
    /// draws it with its lines cut off — and a screen with nothing else to do has no reason to draw the
    /// frame that would settle it. The screen asks for that frame itself.
    foot_height: f32,
}

impl StartScreen {
    pub fn new(
        config: &Config,
        config_path: &std::path::Path,
        difficulty_override: Option<f64>,
        surface_override: Option<SurfaceKind>,
    ) -> Self {
        let library = Library::load(&config.data_dir().join("routes"), &config.profile);
        let difficulty = difficulty_override.unwrap_or(config.difficulty.scale);
        Self {
            settings: None,
            history: None,
            dialog: None,
            config: config.clone(),
            selected: library
                .first_usable()
                .map(|index| index + training::PROFILES.len())
                .unwrap_or(0),
            library,
            surface: config.surface,
            // `--surface` pins one for this run; otherwise the config's is preselected
            // and the screen is free to change it.
            kind: surface_override.unwrap_or(config.surface.kind),
            difficulty,
            status: None,
            status_is_error: false,
            import_dir: crate::config::expand_tilde(&config.paths.import_dir),
            profile_cfg: config.profile.clone(),
            configured_difficulty: difficulty,
            configured_kind: surface_override.unwrap_or(config.surface.kind),
            config_path: config_path.to_path_buf(),
            scale: config.ui.text_scale.clamp(0.6, 4.0),
            foot_height: 0.0,
        }
    }

    /// The surface this ride will be on.
    /// The config as this screen has it.
    ///
    /// **This screen is where the config lives** while the picker is up: the settings page writes into
    /// this copy, a ride started from here is built from it, and a ride that comes back hands its own
    /// copy over (see `adopt_config`). One owner, so nothing can drift apart — a second copy is exactly
    /// what once made a switch on the settings page need a restart.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Take the config of a ride that just ended.
    ///
    /// The ride view writes back what the rider tuned while riding (the HUD's size, a resistance set by
    /// feel), so its copy is the newer one. Without this the next ride in the same run would start from
    /// the values the app booted with.
    pub fn adopt_config(&mut self, config: Config) {
        self.config = config;
    }

    pub fn kind(&self) -> SurfaceKind {
        self.kind
    }

    /// Re-read the library (the ride view can come back here after a ride).
    pub fn reload(&mut self) {
        self.library = Library::load(&self.library.dir.clone(), &self.profile_cfg);
        self.selected = self.first_row();
        self.status = None;
    }

    /// The resistance the current choice means.
    pub fn resistance(&self) -> Resistance {
        self.surface.resistance(self.kind, self.difficulty)
    }

    /// What the rolling resistance costs the trainer, in the unit the trainer gets.
    pub fn crr_for_trainer(&self) -> f64 {
        self.surface.crr_for_trainer(self.kind)
    }

    /// One line describing the current choice — the screen and the terminal get the
    /// same text, so a screenshot and a log cannot disagree.
    pub fn choice_line(&self) -> String {
        let crr = self.surface.crr_of(self.kind);
        match self.surface.mode {
            SurfaceMode::Grade => format!(
                "surface {} (crr {crr:.3} = {:+.1} % constant), difficulty {:.2}",
                self.kind.as_str(),
                Surface::grade_pct_of(crr),
                self.difficulty
            ),
            SurfaceMode::Crr => format!(
                "surface {} (crr {crr:.3} sent as FTMS Crr), difficulty {:.2}",
                self.kind.as_str(),
                self.difficulty
            ),
        }
    }

    /// Say something on the screen and in the terminal.
    fn say(&mut self, text: String) {
        println!("{text}");
        self.status = Some(text);
        self.status_is_error = false;
    }

    /// The same, but as a fault: the line keeps its place in the foot and takes the colour a fault is
    /// written in.
    fn complain(&mut self, text: String) {
        println!("{text}");
        self.status = Some(text);
        self.status_is_error = true;
    }

    /// Report a failure from the outside (a route that would not load).
    pub fn fail(&mut self, text: String) {
        // Back to the route list: a ride that would not start is a message the rider has to be able to
        // read, and the list is where the messages are.
        self.history = None;
        self.complain(format!("cannot ride it: {text}"));
    }

    /// Open the ride list: read the archive, and say what it found, the way the ride view does — the
    /// list is the same table in both places, so it has to be opened the same way in both.
    fn open_history(&mut self) {
        let mut history = HistoryScreen::new();
        let dir = self.config.data_dir().join("rides");
        history.load(&self.config, &dir);
        match history.failed().map(str::to_string) {
            Some(err) => self.say(format!("cannot read the history: {err}")),
            None => self.say(format!(
                "history: {} ride(s) in {}",
                history.rides(),
                dir.display()
            )),
        }
        self.history = Some(history);
    }

    /// The ride list, while it is open: its keys, and then the table itself.
    ///
    /// A picked row rides that route again, which is the one thing this list is uniquely good for: it is
    /// the only place a rider finds a route they have already ridden. A route that then will not load
    /// comes back to the route list with the reason — see [`StartScreen::fail`].
    fn history_ui(&mut self, ui: &mut Ui) -> StartAction {
        let action = StartAction::None;
        let mut leave = false;
        // A box over the page takes the keys first — see `ui` — and this page must not act on the same
        // `escape` after it has answered.
        let busy = self.dialog.is_some();
        if !busy {
            ui.input(|input| {
                if input.key_pressed(egui::Key::H) {
                    leave = true;
                }
            });
        }
        let Some(history) = self.history.as_mut() else {
            return action;
        };
        match crate::ui::style::padded(ui, |ui| history.show(ui, &self.config, true)) {
            HistoryAction::None => {}
            HistoryAction::Close => leave = true,
            // A picked row does not start a ride by itself: it asks. A ride that begins because a list was
            // clicked is a ride that can begin by accident, and the answer the rider gives here is also the
            // moment they get up — so the box is where the route, and the decision, are named.
            HistoryAction::Again(Again::File { path, name }) => {
                self.ask_to_start(
                    format!("Ride \"{name}\" again."),
                    StartAction::Ride(path, self.resistance()),
                );
            }
            HistoryAction::Again(Again::Profile(profile)) => {
                self.ask_to_start(
                    format!("Ride \"{}\" again.", profile.name),
                    StartAction::Profile(profile, self.resistance()),
                );
            }
        }
        if leave {
            self.history = None;
        }
        action
    }

    /// Ask whether now is the time: the ride begins on the answer, and `escape`, the other button or a
    /// click beside the box leaves the screen as it was.
    ///
    /// Both ways into a ride come through here — a row picked from the list and a ride picked out of the
    /// archive — so that picking a route and picking a ride behave the same way. A ride that begins because
    /// a key was pressed is a ride that can begin by accident.
    fn ask_to_start(&mut self, route: String, what: StartAction) {
        self.dialog = Some((
            Dialog::question("Start now?", route, "OK", "Cancel"),
            Ask::Start(what),
        ));
    }

    /// What `enter` and the Ride button do: whatever the row holds, and — if it can be ridden — the
    /// question that comes before it. A route that cannot be ridden is not a question: it is a line in the
    /// foot with the reason, and nothing else happens.
    fn start_asked(&mut self) -> StartAction {
        let action = self.start();
        match &action {
            StartAction::Ride(_, _) | StartAction::Profile(_, _) => {
                self.ask_to_start(self.picked_message(), action.clone());
                StartAction::None
            }
            _ => action,
        }
    }

    /// The row the rider has picked, as the question about it is worded: the short summary, since a note
    /// about the session is not what the box is asking.
    fn picked_message(&self) -> String {
        if let Some(profile) = self.selected_profile() {
            return route_summary(
                profile.name,
                Some(profile.distance_m()),
                Some(profile.gain_m()),
            );
        }
        match self.file_at(self.selected) {
            Some(route) => route_summary(&route.name, route.distance_m, route.ascent_m),
            None => String::new(),
        }
    }

    /// The settings page, while it is open: its keys, and then the page itself.
    fn settings_ui(&mut self, ui: &mut Ui) -> StartAction {
        let mut action = StartAction::None;
        let mut save = false;
        let mut leave = false;
        // A box over the page takes the keys first — see `ui`.
        let busy = self.dialog.is_some();
        if !busy {
            ui.input(|input| {
                if input.key_pressed(egui::Key::Escape) {
                    leave = true;
                }
                if input.key_pressed(egui::Key::S) {
                    save = true;
                }
                if input.key_pressed(egui::Key::Q) {
                    action = StartAction::Quit;
                }
            });
        }
        let Some(settings) = self.settings.as_mut() else {
            return action;
        };
        if save {
            settings.save();
        }
        match settings.ui(ui) {
            SettingsAction::Back => leave = true,
            SettingsAction::Quit => action = StartAction::Quit,
            SettingsAction::None => {}
        }
        if leave {
            // What was saved is what the list runs with; what was not saved stays in the file as it
            // was, so leaving with changes pending costs nothing.
            self.pick_up_settings();
            self.settings = None;
        }
        action
    }

    /// Mirror the values the settings page saved into the fields this screen keeps its own copy of.
    fn pick_up_settings(&mut self) {
        let Some(settings) = self.settings.as_ref() else {
            return;
        };
        let config = settings.config().clone();
        self.surface = config.surface;
        self.kind = config.surface.kind;
        self.difficulty = config.difficulty.scale;
        self.configured_difficulty = config.difficulty.scale;
        self.configured_kind = config.surface.kind;
        self.profile_cfg = config.profile.clone();
        self.scale = config.ui.text_scale.clamp(0.6, 4.0);
        self.import_dir = crate::config::expand_tilde(&config.paths.import_dir);
        self.config = config;
    }

    /// The rows of the screen: the built-in training profiles first, then the files in the
    /// library. One selection runs through both, so up/down does not care where a row comes from.
    fn row_count(&self) -> usize {
        training::PROFILES.len() + self.library.routes.len()
    }

    /// The profile a row points at, when it points at one.
    fn profile_at(&self, row: usize) -> Option<&'static TrainingProfile> {
        training::PROFILES.get(row)
    }

    /// The file a row points at, when it points at one.
    fn file_at(&self, row: usize) -> Option<&crate::library::RouteFile> {
        self.library
            .routes
            .get(row.checked_sub(training::PROFILES.len())?)
    }

    /// The row a fresh screen starts on: the first readable file if the rider has one — a file is
    /// their own route, and that is what they came with — otherwise the first profile, which is
    /// always there.
    fn first_row(&self) -> usize {
        match self.library.first_usable() {
            Some(index) => index + training::PROFILES.len(),
            None => 0,
        }
    }

    /// The route the screen is pointing at.
    fn selected_path(&self) -> Option<PathBuf> {
        self.file_at(self.selected).map(|route| route.path.clone())
    }

    /// The profile the screen is pointing at.
    fn selected_profile(&self) -> Option<&'static TrainingProfile> {
        self.profile_at(self.selected)
    }

    fn move_selection(&mut self, step: isize) {
        let count = self.row_count();
        if count == 0 {
            return;
        }
        let next = (self.selected as isize + step).clamp(0, count as isize - 1);
        self.selected = next as usize;
    }

    /// The resistance the ride is about to start with, and the line that explains it.
    ///
    /// A built-in profile cannot fail: it owns its route and needs no file. A file is checked
    /// first, so a broken one says why instead of closing the screen.
    fn start(&mut self) -> StartAction {
        let profile = self.selected_profile();
        if profile.is_none() {
            let unreadable = self
                .file_at(self.selected)
                .is_some_and(|route| route.error.is_some());
            if unreadable {
                let name = self
                    .file_at(self.selected)
                    .map(|route| route.name.clone())
                    .unwrap_or_default();
                self.say(format!("cannot ride {name}: it is unreadable"));
                return StartAction::None;
            }
        }
        let path = if profile.is_none() {
            self.selected_path()
        } else {
            None
        };

        let resistance = self.resistance();
        let line = self.choice_line();
        println!("{line}");
        let saved = self.save_feel();
        self.status = Some(match saved {
            Some(note) => format!("{line} - {note}"),
            None => line,
        });
        match (profile, path) {
            (Some(profile), _) => StartAction::Profile(profile, resistance),
            (None, Some(path)) => StartAction::Ride(path, resistance),
            (None, None) => StartAction::None,
        }
    }

    /// Write a difficulty or surface the rider set here back into the config file, so
    /// "by feel" means they set it once. `None` when nothing was changed — a screen that
    /// rewrote the file on every start would be a screen nobody could keep a hand-edited
    /// config with.
    fn save_feel(&mut self) -> Option<String> {
        let mut values: Vec<(&str, &str, crate::config::Setting)> = Vec::new();
        if (self.difficulty - self.configured_difficulty).abs() > 1e-9 {
            values.push((
                "difficulty",
                "scale",
                crate::config::Setting::Num(self.difficulty),
            ));
        }
        let kind_changed = self.kind != self.configured_kind;
        if kind_changed {
            values.push((
                "surface",
                "kind",
                crate::config::Setting::Text(self.kind.as_str().to_string()),
            ));
        }
        if values.is_empty() {
            return None;
        }
        match Config::set_values(&self.config_path, &values) {
            Ok(()) => {
                self.configured_difficulty = self.difficulty;
                self.configured_kind = self.kind;
                let what = if kind_changed {
                    format!(
                        "difficulty {:.2}, surface {}",
                        self.difficulty,
                        self.kind.as_str()
                    )
                } else {
                    format!("difficulty {:.2}", self.difficulty)
                };
                let note = format!("saved {what} to the config");
                println!("{note}");
                Some(note)
            }
            Err(err) => {
                let note = format!("could not save the choice: {err:#}");
                println!("{note}");
                Some(note)
            }
        }
    }

    fn import(&mut self) {
        let summary = self
            .library
            .import(&self.import_dir.clone(), &self.profile_cfg);
        self.selected = self.first_row();
        let line = summary.describe(&self.import_dir);
        // The line is the record, in the foot of the screen; the box is the news, because a rider who
        // pressed `i` is owed an answer bigger than a corner ("Strecke gespeichert").
        let title = match &summary.error {
            Some(_) => "Import failed".to_string(),
            None if summary.copied.is_empty() => "Nothing new to import".to_string(),
            None => format!(
                "{} route{} saved",
                summary.copied.len(),
                if summary.copied.len() == 1 { "" } else { "s" }
            ),
        };
        self.dialog = Some((Dialog::notice(title, line.clone()), Ask::Nothing));
        if summary.error.is_some() {
            self.complain(line);
        } else {
            self.say(line);
        }
    }

    fn handle_keys(&mut self, ui: &Ui) -> StartAction {
        let mut action = StartAction::None;
        let mut open_settings = false;
        let mut open_history = false;
        ui.input(|input| {
            if input.key_pressed(egui::Key::Escape) || input.key_pressed(egui::Key::Q) {
                action = StartAction::Quit;
            }
            if input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::J) {
                self.move_selection(1);
            }
            if input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::K) {
                self.move_selection(-1);
            }
            if input.key_pressed(egui::Key::I) {
                self.import();
            }
            if input.key_pressed(egui::Key::C) {
                open_settings = true;
            }
            if input.key_pressed(egui::Key::H) {
                open_history = true;
            }
            for (index, kind) in SurfaceKind::ALL.iter().enumerate() {
                let key = match index {
                    0 => egui::Key::Num1,
                    1 => egui::Key::Num2,
                    _ => egui::Key::Num3,
                };
                if input.key_pressed(key) {
                    self.kind = *kind;
                }
            }
            // The same keys the ride view uses for the gears, because they mean the
            // same thing here: how hard this is going to be.
            if input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals) {
                self.difficulty = (self.difficulty + 0.05).min(3.0);
            }
            if input.key_pressed(egui::Key::Minus) {
                self.difficulty = (self.difficulty - 0.05).max(0.1);
            }
            if input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space) {
                // Whatever the selection is: a built-in profile or a file of the rider's. Either way it is
                // asked about first.
                if self.selected_profile().is_some() || self.selected_path().is_some() {
                    action = self.start_asked();
                }
            }
        });
        if open_history {
            self.open_history();
        }
        if open_settings {
            self.settings = Some(SettingsScreen::new(&self.config, &self.config_path));
        }
        action
    }

    pub fn ui(&mut self, ui: &mut Ui) -> StartAction {
        // The window is created transparency-capable, because on Wayland a surface's alpha mode is
        // decided when the surface is made — and the compact HUD, which floats over a video, needs
        // it. So **every screen paints its own background**: the ride view gets its from its panels,
        // the HUD from its plate, and the start screen from here. A screen that painted nothing would
        // float over the desktop, which is exactly how this one was reported.
        //
        // This comes *first*, before the settings page can take over: a screen that delegates has to
        // paint before it delegates, or the page it delegates to floats over the desktop instead —
        // which is how the settings page was reported.
        ui.painter().rect_filled(
            ui.available_rect_before_wrap(),
            0.0,
            ui.visuals().panel_fill,
        );

        // A box over the screen answers its own keys — taken out of the input *before* the screen behind
        // is drawn, so that one `escape` cannot both dismiss the box and quit the app.
        let answered = self
            .dialog
            .as_ref()
            .map(|(dialog, _)| dialog.keys(ui.ctx()))
            .unwrap_or(DialogAction::None);

        // Which page is up. The box below belongs to all of them: a question asked on any page has to be
        // drawn over it and answered before that page acts again.
        let mut action = if self.settings.is_some() {
            self.settings_ui(ui)
        } else if self.history.is_some() {
            self.history_ui(ui)
        } else {
            // Both screens of this window keep the same distance from its edges: the list is padded here,
            // the settings page pads itself. The background above stays full bleed on purpose — the padding
            // is about what is *laid out*, not about the plate the screen paints.
            crate::ui::style::padded(ui, |ui| self.list_ui(ui))
        };

        // Leaving the app is a decision, so it is asked rather than done: "Wirklich beenden?".
        if action == StartAction::Quit && self.dialog.is_none() {
            self.dialog = Some((
                Dialog::question("Quit rustbike?", "", "Quit", "Stay"),
                Ask::Quit,
            ));
            action = StartAction::None;
        }
        // And while a box is up, nothing behind it acts: the page it belongs to is not listening, so a
        // second `escape` is an answer to the box and not a second decision.
        if self.dialog.is_some() && answered == DialogAction::None {
            action = StartAction::None;
        }

        let mut answer = answered;
        if let Some((dialog, _)) = &mut self.dialog
            && answer == DialogAction::None
        {
            answer = dialog.show(ui.ctx(), self.scale);
        }
        if answer != DialogAction::None
            && let Some((_, ask)) = self.dialog.take()
            && answer == DialogAction::Yes
        {
            match ask {
                Ask::Quit => action = StartAction::Quit,
                // The list handed back a route and the box asked whether now is the time: this is the
                // answer, and the screen leaves it to the caller to start the ride.
                Ask::Start(what) => action = what,
                Ask::Nothing => {}
            }
        }
        action
    }

    /// The route list: the training profiles, the routes, the surface, and what to press.
    fn list_ui(&mut self, ui: &mut Ui) -> StartAction {
        // A box over the screen takes the keys first — see `ui` — and the rest of them (`i`, `c`, `h`, the
        // surface, the difficulty) would act behind it, so the screen does not read any while it is up.
        let mut action = if self.dialog.is_some() {
            StartAction::None
        } else {
            self.handle_keys(ui)
        };
        let scale = self.scale;

        // What the screen says about itself lives in the bottom-left corner, and its strip is reserved
        // **before** the list is laid out — so it is the list that gives way, not the corner that moves.
        // The settings page keeps its footnote the same way.
        let foot = egui::Panel::bottom("start-foot")
            // No frame: a place to put the lines, not a strip of its own.
            .frame(egui::Frame::new())
            .show(ui, |ui| self.footnote(ui, scale));
        let foot_height = foot.response.rect.height();
        if (foot_height - self.foot_height).abs() > 0.5 {
            // One more frame, so that what is on screen is the settled strip and not a cut-off one.
            self.foot_height = foot_height;
            ui.ctx().request_repaint();
        }

        // The list scrolls, because a library is a list that grows: what does not fit in the window is
        // reachable, instead of running under the corner the lines live in.
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add_space(18.0 * scale);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("rustbike").size(40.0 * scale).strong());
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("pick a route, pick what you are riding it on")
                            .size(15.0 * scale)
                            .weak(),
                    );
                });
                ui.add_space(14.0 * scale);
                ui.separator();
                ui.add_space(8.0 * scale);

                // --- the training profiles -------------------------------------------
                // First, because they are the sessions a rider picks by effort rather than by place - and
                // the ones that can be ridden without shifting, which is what the compact HUD wants.
                crate::ui::style::section_label(ui, "TRAINING PROFILES", scale);
                ui.add_space(4.0);
                let mut clicked: Option<usize> = None;
                let mut double: Option<usize> = None;
                for (index, profile) in training::PROFILES.iter().enumerate() {
                    let line = profile_line(profile);
                    let response = profile_row(
                        ui,
                        profile,
                        &line,
                        index == self.selected,
                        scale,
                        self.config.profile.steep_max_pct,
                    );
                    if response.clicked() {
                        clicked = Some(index);
                    }
                    // A double click does what `enter` does — the same in this list as in the ride list,
                    // because a mouse that works in one list and not in the other is a mouse that cannot be
                    // trusted in either.
                    if response.double_clicked() {
                        double = Some(index);
                    }
                }

                ui.add_space(10.0 * scale);
                ui.separator();
                ui.add_space(8.0 * scale);

                // --- the routes ------------------------------------------------------
                crate::ui::style::section_label(ui, "ROUTES", scale);
                ui.add_space(4.0);
                if self.library.is_empty() {
                    ui.label(
                RichText::new(format!(
                    "no routes yet - put GPX/TCX files into {} or press i to import from {}",
                    self.library.dir.display(),
                    self.import_dir.display()
                ))
                .size(15.0 * scale),
            );
                }
                for (index, route) in self.library.routes.iter().enumerate() {
                    let row = index + training::PROFILES.len();
                    let line = file_line(route);
                    let mut text = RichText::new(line).size(ROW_PT * scale);
                    if route.error.is_some() {
                        text = text.color(Color32::from_rgb(235, 110, 110));
                    }
                    let response = ui.selectable_label(row == self.selected, text);
                    if response.clicked() {
                        clicked = Some(row);
                    }
                    if response.double_clicked() {
                        double = Some(row);
                    }
                }
                if let Some(row) = clicked {
                    self.selected = row;
                }
                if let Some(row) = double {
                    // The picked row is the one that is started, so the click has to land before the
                    // question is asked about it.
                    self.selected = row;
                    action = self.start_asked();
                }

                ui.add_space(10.0 * scale);
                ui.separator();
                ui.add_space(8.0 * scale);

                // --- the surface -----------------------------------------------------
                crate::ui::style::section_label(ui, "SURFACE", scale);
                ui.add_space(4.0);
                let mut picked: Option<SurfaceKind> = None;
                ui.horizontal(|ui| {
                    for (index, kind) in SurfaceKind::ALL.iter().enumerate() {
                        // The number is the key that picks it, so the number is on the button.
                        let label = format!("{} {}", index + 1, kind.as_str());
                        if ui
                            .selectable_label(
                                *kind == self.kind,
                                RichText::new(label).size(20.0 * scale),
                            )
                            .clicked()
                        {
                            picked = Some(*kind);
                        }
                    }
                });
                if let Some(kind) = picked {
                    self.kind = kind;
                }
                ui.add_space(2.0);
                ui.label(RichText::new(self.choice_line()).size(14.0 * scale).weak());

                // --- what to press ---------------------------------------------------
                ui.add_space(12.0 * scale);
                ui.separator();
                ui.add_space(6.0 * scale);
                let mut start_clicked = false;
                let mut import_clicked = false;
                let mut config_clicked = false;
                let mut history_clicked = false;
                ui.horizontal(|ui| {
                    // The one that acts is the amber one; importing does something to the library, opening a
                    // page only goes there — Bootstrap's primary / secondary / outline in one row.
                    start_clicked = crate::ui::style::button_enabled(
                        ui,
                        self.selected_path().is_some() || self.selected_profile().is_some(),
                        crate::ui::style::Variant::Primary,
                        RichText::new("Ride (Enter)").size(18.0 * scale),
                    )
                    .clicked();
                    import_clicked = crate::ui::style::button(
                        ui,
                        crate::ui::style::Variant::Secondary,
                        RichText::new("Import (i)").size(18.0 * scale),
                    )
                    .clicked();
                    config_clicked = crate::ui::style::button(
                        ui,
                        crate::ui::style::Variant::Outline,
                        RichText::new("Config (c)").size(18.0 * scale),
                    )
                    .clicked();
                    history_clicked = crate::ui::style::button(
                        ui,
                        crate::ui::style::Variant::Outline,
                        RichText::new("History (h)").size(18.0 * scale),
                    )
                    .clicked();
                });
                if history_clicked {
                    self.open_history();
                }
                if import_clicked {
                    self.import();
                }
                if config_clicked {
                    self.settings = Some(SettingsScreen::new(&self.config, &self.config_path));
                }
                // The button takes the same path as the key, so a file that cannot be read
                // says why instead of closing the screen.
                if start_clicked
                    && (self.selected_path().is_some() || self.selected_profile().is_some())
                {
                    action = self.start_asked();
                }
            });

        action
    }

    /// The foot of the screen: the keys it answers to, what the last thing it did said, and where the two
    /// directories are. One small line each, in the bottom-left corner — the state of the screen rather
    /// than a fourth list, which is why it is not part of the list that scrolls.
    fn footnote(&self, ui: &mut Ui, scale: f32) {
        ui.add_space(4.0);
        crate::ui::style::status_line(
            ui,
            "up/down choose   enter ride   1/2/3 surface   +/- difficulty   i import   c settings   h history   esc quit",
            scale,
        );
        if let Some(status) = &self.status {
            if self.status_is_error {
                crate::ui::style::status_error(ui, status, scale);
            } else {
                crate::ui::style::status_line(ui, status, scale);
            }
        }
        crate::ui::style::status_line(
            ui,
            &format!(
                "library: {}   import: {}",
                self.library.dir.display(),
                self.import_dir.display()
            ),
            scale,
        );
    }
}

/// The air a route row keeps inside itself, and between its picture and the name.
const ROW_PAD: egui::Vec2 = egui::vec2(6.0, 3.0);
const PREVIEW_GAP: f32 = 9.0;
/// One built-in profile as the rider picks it: a small picture of its gradient, then its name and its
/// numbers — `[graph | name …]`.
///
/// Painted by hand rather than handed to `selectable_label`, because the picture has to be part of the
/// **row**: a highlight that covers only the text makes the row look like two things. The visuals come
/// from `Style::interact_selectable`, so a row here still looks like a row everywhere else in the app —
/// hover, press and the selected plate included.
fn profile_row(
    ui: &mut Ui,
    profile: &TrainingProfile,
    text: &str,
    selected: bool,
    scale: f32,
    steep_max_pct: f64,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(ROW_PT * scale),
        Color32::PLACEHOLDER,
    );
    let height =
        (PREVIEW.y.max(galley.size().y) + 2.0 * ROW_PAD.y).max(ui.spacing().interact_size.y);
    let width = PREVIEW.x + PREVIEW_GAP + galley.size().x + 2.0 * ROW_PAD.x;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        let painter = ui.painter();
        painter.rect(
            rect,
            visuals.corner_radius,
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );

        let picture = egui::Rect::from_center_size(
            egui::pos2(rect.left() + ROW_PAD.x + PREVIEW.x / 2.0, rect.center().y),
            PREVIEW,
        );
        let grades = preview_grades(profile.distance_m(), |distance| profile.grade_at(distance));
        preview(painter, picture, &grades, steep_max_pct);

        painter.galley(
            egui::pos2(
                picture.right() + PREVIEW_GAP,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            visuals.fg_stroke.color,
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Paths, SurfaceMode};

    fn gpx(name: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1">
 <trk><name>{name}</name><trkseg>
  <trkpt lat="48.0000" lon="11.0000"><ele>500</ele></trkpt>
  <trkpt lat="48.0100" lon="11.0000"><ele>560</ele></trkpt>
  <trkpt lat="48.0200" lon="11.0000"><ele>520</ele></trkpt>
 </trkseg></trk>
</gpx>"#
        )
    }

    /// A config whose library and import directory live in the scratch area, so the
    /// test never touches the rider's own routes.
    fn scratch(name: &str) -> (Config, PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("rustbike-start-{name}"));
        let _ = std::fs::remove_dir_all(&root);
        let library = root.join("routes");
        let shelf = root.join("shelf");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::create_dir_all(&shelf).unwrap();
        let config = Config {
            paths: Paths {
                data_dir: root.to_string_lossy().to_string(),
                import_dir: shelf.to_string_lossy().to_string(),
                ..Paths::default()
            },
            ..Config::default()
        };
        (config, root.join("config.toml"), library, shelf)
    }

    /// Both faces of the start screen paint the whole window in the panel colour. The window is
    /// transparency-capable (the HUD needs that on Wayland), so a screen that paints nothing lets the
    /// desktop through — reported twice: once for the route list, once for the settings page, which
    /// the list delegates to and which therefore has to be painted *before* the delegation.
    #[test]
    fn both_pages_paint_an_opaque_background() {
        let (config, path, _library, _shelf) = scratch("background");
        let screen_rect =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let ctx = egui::Context::default();

        for page in ["routes", "settings"] {
            let mut screen = StartScreen::new(&config, &path, None, None);
            if page == "settings" {
                screen.settings = Some(SettingsScreen::new(&config, &path));
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen_rect),
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );

            let covered = output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => {
                    rect.fill.a() == 255
                        && (rect.rect.width() - screen_rect.width()).abs() < 1.0
                        && (rect.rect.height() - screen_rect.height()).abs() < 1.0
                }
                _ => false,
            });
            assert!(
                covered,
                "the {page} page has to paint the window opaquely, or the desktop shows through"
            );
            output.textures_delta.clear();
        }
    }

    /// The list's buttons are Bootstrap buttons too ("jetzt gerne die buttons in der restlichen App
    /// anpassen"): the amber plate for the one that acts, the outlined pair for importing and the way
    /// into the settings. Read off the shapes the screen draws, not off the call.
    #[test]
    fn the_lists_buttons_carry_the_bootstrap_shape() {
        use crate::ui::style::AMBER;

        let (config, config_path, _library, _shelf) = scratch("buttons");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1440.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();

        let plates: Vec<egui::epaint::RectShape> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.corner_radius == egui::CornerRadius::same(6) => {
                    Some(rect.clone())
                }
                _ => None,
            })
            .collect();

        assert!(
            plates.iter().any(|plate| plate.fill == AMBER),
            "the Ride button is the amber plate: {plates:?}"
        );
        assert!(
            plates
                .iter()
                .any(|plate| plate.fill == crate::ui::style::INK),
            "the Import button is the filled neutral one: {plates:?}"
        );
        assert!(
            plates
                .iter()
                .any(|plate| plate.fill == egui::Color32::TRANSPARENT && plate.stroke.width >= 1.0),
            "the Config button is an outlined one: {plates:?}"
        );
        assert!(
            plates.len() >= 3,
            "all three buttons are shaped: {plates:?}"
        );
    }

    /// Every built-in profile carries a small picture of itself, in front of its name — "zeichne für
    /// alle virtuellen Routen eine kleine grafische Profilvorschau und zeige es so an
    /// [graph | Streckenname]". Read off the shapes: one preview plate per profile, the name's text to
    /// the right of it, and the row's text smaller than the surface buttons it sits above.
    #[test]
    fn every_profile_row_carries_a_preview_in_front_of_its_name() {
        let (config, config_path, _library, _shelf) = scratch("preview");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1440.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();

        let mut plates: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == crate::ui::profile::PREVIEW_BG => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        plates.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
        assert_eq!(
            plates.len(),
            crate::training::PROFILES.len(),
            "one picture per profile: {plates:?}"
        );
        for plate in &plates {
            assert!(
                (plate.size() - PREVIEW).length() < 1.0,
                "the picture is {plate:?}, expected {PREVIEW:?}"
            );
        }

        let row_of = |name: &str| -> (f32, f32) {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text().starts_with(name) => {
                        Some((text.pos.x, text.galley.job.sections[0].format.font_id.size))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no row for {name}"))
        };

        // The first profile: its name begins to the right of its own picture.
        let (flat_x, row_pt) = row_of(crate::training::PROFILES[0].name);
        assert!(
            flat_x >= plates[0].right(),
            "the name starts at {flat_x:.1}, its picture ends at {:.1}",
            plates[0].right()
        );

        // The picture says what its profile is, not just that it has one. The bars are the columns the
        // preview draws above the flat line, so "no bar" is a level stretch: the ramp climbs in its
        // middle half only, and the flat session climbs nowhere at all.
        let bars_in = |plate: egui::Rect| -> Vec<egui::Rect> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill != crate::ui::profile::PREVIEW_BG
                            && rect.rect.width() <= 1.5
                            && rect.rect.height() > 0.5
                            && plate.contains_rect(rect.rect) =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .collect()
        };
        let quarter = |bar: &egui::Rect, plate: egui::Rect| -> usize {
            (((bar.center().x - plate.left()) / (plate.width() / 4.0)) as usize).min(3)
        };

        let ramp = crate::training::PROFILES
            .iter()
            .position(|profile| profile.name.starts_with("Ramp"))
            .expect("the ramp is built in");
        let ramp_plate = plates[ramp];
        let ramp_bars = bars_in(ramp_plate);
        assert!(
            !ramp_bars.iter().any(|bar| quarter(bar, ramp_plate) == 0),
            "the ramp's first quarter is level: {ramp_bars:?}"
        );
        assert!(
            !ramp_bars.iter().any(|bar| quarter(bar, ramp_plate) == 3),
            "and so is its last: {ramp_bars:?}"
        );
        assert!(
            ramp_bars
                .iter()
                .any(|bar| quarter(bar, ramp_plate) == 1 && bar.top() <= ramp_plate.top() + 2.0),
            "the 10 % stretch fills the picture: {ramp_bars:?}"
        );

        let flat = crate::training::PROFILES
            .iter()
            .position(|profile| profile.name.starts_with("Flat"))
            .expect("the flat session is built in");
        let flat_bars = bars_in(plates[flat]);
        let (first, rest) = flat_bars
            .split_first()
            .expect("1 % for 20 km is a band, not nothing");
        assert!(
            rest.iter()
                .all(|bar| (bar.height() - first.height()).abs() < 0.1),
            "one gradient for the whole session is one height all the way along: {flat_bars:?}"
        );
        assert!(
            first.height() < 4.0,
            "and a gentle one: {} px of a {} px picture",
            first.height(),
            plates[flat].height()
        );

        // And the rows are smaller than the surface buttons below them.
        let (_, surface_pt) = row_of("1 street");
        assert!(
            row_pt < surface_pt,
            "a route row is {row_pt} px, the surface buttons are {surface_pt} px"
        );
        assert!(
            (row_pt - ROW_PT * 1.6).abs() < 0.01,
            "the row text is {row_pt} px, ROW_PT * text_scale says {}",
            ROW_PT * 1.6
        );
    }

    /// The ride list is reachable from the start screen — "Die History sollte auch aus der Startseite
    /// heraus per Button anzeigbar sein" — by the button and by `h`; a row picked there comes back as the
    /// action that starts that ride; and it **asks first** ("jetzt starten? -> OK"): a ride should not begin
    /// because a list was clicked, and the answer is also the moment the rider gets up.
    #[test]
    fn the_start_screen_opens_the_history_and_asks_before_it_rides_from_it() {
        let (config, config_path, _library, _shelf) = scratch("history");
        let rides = config.data_dir().join("rides");
        std::fs::create_dir_all(&rides).unwrap();
        let mut meta = crate::record::RideMeta::new(
            "not-a-profile".into(),
            Some("Somewhere".into()),
            1_700_000_000.0,
            1.0,
            true,
            1200.0,
            100.0,
        );
        meta.distance_m = 12_400.0;
        std::fs::write(
            rides.join("ride-1.meta.json"),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        let route = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/route.gpx");
        std::fs::copy(route, rides.join("ride-1.tcx")).unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let frame = |screen: &mut StartScreen, events: Vec<egui::Event>| {
            let mut action = StartAction::None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            (action, output)
        };
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };

        // The button is on the screen, whether or not the list is open.
        let (_, output) = frame(&mut screen, vec![]);
        assert!(
            says(&output, "History"),
            "the start screen offers the ride list"
        );

        // `h` opens it, and the table is what is drawn — not the route list.
        let (_, _) = frame(&mut screen, key(egui::Key::H));
        assert!(screen.history.is_some(), "h opens the ride list");
        let (_, output) = frame(&mut screen, vec![]);
        assert!(says(&output, "distance"), "the table's headings are drawn");
        assert!(
            !says(&output, "TRAINING PROFILES"),
            "and the route list is not: the list is in its place"
        );

        // Enter on a row asks instead of starting: the box names the route, and nothing has begun yet.
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(
            action,
            StartAction::None,
            "a picked row does not start a ride by itself"
        );
        assert!(screen.dialog.is_some(), "it asks");
        // The box is filled in the frame after it appears (an egui `Area` is sized from the frame before).
        let (_, _) = frame(&mut screen, vec![]);
        let (_, output) = frame(&mut screen, vec![]);
        assert!(says(&output, "Start now?"), "the question is asked");
        assert!(says(&output, "Somewhere"), "and it names the route");
        assert!(says(&output, "OK"), "with the answer that starts it");

        // OK starts the ride on the ride's own file, since that is the route that was ridden.
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(
            action,
            StartAction::Ride(rides.join("ride-1.tcx"), screen.resistance())
        );
        assert!(screen.dialog.is_none(), "and the box is gone");

        // Cancel leaves the list as it was — the same escape that used to close it.
        let (_, _) = frame(&mut screen, key(egui::Key::Enter));
        let (action, _) = frame(&mut screen, key(egui::Key::Escape));
        assert_eq!(
            action,
            StartAction::None,
            "the way out does not ride anything"
        );
        assert!(screen.dialog.is_none(), "and the box is gone again");
        assert!(screen.history.is_some(), "the list is still up");

        // The way back: `h` returns to the route list, and that list is drawn from the frame after.
        let (_, _) = frame(&mut screen, key(egui::Key::H));
        assert!(screen.history.is_none(), "`h` gets back to the route list");
        let (_, output) = frame(&mut screen, vec![]);
        assert!(
            says(&output, "TRAINING PROFILES"),
            "and the route list is drawn again"
        );
    }

    /// Leaving the app is **asked**, not done: `esc` and `q` raise "Quit rustbike?" and only the
    /// affirmative answer leaves — "Wirklich beenden?". While the box is up the screen behind it does not
    /// act on the same key, which is why the box takes it out of the frame's input.
    #[test]
    fn quitting_the_app_is_a_question_rather_than_a_key() {
        let (config, config_path, _library, _shelf) = scratch("quit-ask");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let frame = |screen: &mut StartScreen, events: Vec<egui::Event>| {
            let mut action = StartAction::None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            (action, output)
        };
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text() == needle,
                _ => false,
            })
        };

        let (action, _) = frame(&mut screen, key(egui::Key::Escape));
        assert_eq!(
            action,
            StartAction::None,
            "escape does not leave the app any more"
        );
        assert!(screen.dialog.is_some(), "it asks instead");

        // The box is drawn over the screen — the frame after it appears, because an `Area` is sized from
        // the frame before.
        let (_, _) = frame(&mut screen, vec![]);
        let (_, output) = frame(&mut screen, vec![]);
        assert!(says(&output, "Quit rustbike?"), "the question is asked");
        assert!(says(&output, "Stay"), "and it has a way out");

        // The way out leaves the app running.
        let (action, _) = frame(&mut screen, key(egui::Key::Escape));
        assert_eq!(action, StartAction::None, "escape answers the question");
        assert!(screen.dialog.is_none(), "and the box is gone");

        // The affirmative answer leaves.
        let (asked_again, _) = frame(&mut screen, key(egui::Key::Q));
        assert_eq!(asked_again, StartAction::None, "q asks as well");
        assert!(screen.dialog.is_some(), "and the app is still running");
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(action, StartAction::Quit, "enter answers it with yes");
        assert!(screen.dialog.is_none());
    }

    /// An import answers with a box as well as with the line in the foot: a rider who pressed `i` is owed an
    /// answer bigger than a corner — "Strecke gespeichert".
    #[test]
    fn an_import_says_so_in_a_box_and_in_the_foot() {
        let (config, config_path, _library, shelf) = scratch("import-box");
        std::fs::write(shelf.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let frame = |screen: &mut StartScreen, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };

        let _ = frame(&mut screen, key(egui::Key::I));
        assert!(screen.dialog.is_some(), "the import answers");
        let _ = frame(&mut screen, vec![]);
        let output = frame(&mut screen, vec![]);
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };
        assert!(says(&output, "route saved"), "and says what happened");
        // The record stays in the foot as well, in the one small line every screen keeps there.
        assert!(says(&output, "imported 1 route(s)"));
    }

    /// The headings of the list are **white**, like the settings page's group headings — same words at
    /// the same weight as the labels under them read as one more label.
    #[test]
    fn the_headings_of_the_list_are_white() {
        let (config, config_path, _library, _shelf) = scratch("headings");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let mut output = egui::Context::default().run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();
        for title in ["TRAINING PROFILES", "ROUTES", "SURFACE"] {
            let colour = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == title => {
                        Some(text.galley.job.sections[0].format.color)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{title} was not drawn"));
            assert_eq!(
                colour,
                egui::Color32::WHITE,
                "'{title}' is drawn in {colour:?}"
            );
        }
    }

    /// The lines about the screen — the keys, what it last said, and where the files are — are the
    /// smallest lines on it, in the bottom-left corner ("nach links unten (mit kleinerer Schriftgröße)").
    /// They are reserved before the list, so a long library scrolls under nothing.
    #[test]
    fn the_lines_about_the_screen_sit_small_in_the_bottom_left() {
        let (config, config_path, _library, _shelf) = scratch("footnote");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.say("history: 3 ride(s) in /tmp".to_string());
        let scale = config.ui.text_scale.clamp(0.6, 4.0);
        // The foot is laid out from its height last frame, so the screen asks for the frame that settles
        // it — asserted, because without it the first frame on an idle screen is what a rider would see.
        let ctx = egui::Context::default();
        let mut settled = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        settled.textures_delta.clear();
        assert!(
            ctx.has_requested_repaint(),
            "the screen asks for the frame that settles its foot"
        );
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();

        let line = |starts: &str| -> (f32, f32, f32) {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text().starts_with(starts) => Some((
                        text.pos.x,
                        text.pos.y + text.galley.size().y,
                        text.galley.job.sections[0].format.font_id.size,
                    )),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("nothing starts with {starts:?}"))
        };
        for starts in ["up/down choose", "history: 3 ride(s)", "library:"] {
            let (left, bottom, size) = line(starts);
            assert!(
                (left - crate::ui::style::PAGE_PAD).abs() < 1.5,
                "{starts:?} starts at x={left:.1}, the page's padding is {}",
                crate::ui::style::PAGE_PAD
            );
            assert!(
                bottom > 900.0 - 100.0,
                "{starts:?} ends at y={bottom:.1}, not in the bottom strip of the window"
            );
            assert_eq!(size, crate::ui::style::FOOTNOTE_PT * scale);
            assert!(
                size < crate::ui::style::ROW_PT * scale,
                "{starts:?} is {size} px, a list row is {} px",
                crate::ui::style::ROW_PT * scale
            );
        }
    }

    /// The route list keeps the same window padding as the settings page. Read off the text the screen
    /// actually draws, and with the floor from `ui::style`, so that dropping the padding fails the test
    /// instead of passing it.
    #[test]
    fn the_route_list_keeps_the_window_padding() {
        use crate::ui::style::{LEAST_PAD, PAGE_PAD};

        let (config, config_path, _library, _shelf) = scratch("padding");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1440.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();

        let left = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.pos.x),
                _ => None,
            })
            .fold(f32::INFINITY, f32::min);
        assert!(
            left >= LEAST_PAD,
            "the list starts at x={left:.1}; a window edge gets at least {LEAST_PAD}"
        );
        assert!(
            (left - PAGE_PAD).abs() < 1.5,
            "the list starts at x={left:.1}, the window padding is {PAGE_PAD}"
        );
    }

    /// `c` opens the settings page and Escape comes back to the route list — leaving the page is not
    /// leaving the app, which is what the route list's own Escape does.
    #[test]
    fn c_opens_the_settings_page_and_escape_returns_to_the_list() {
        let (config, config_path, _library, _shelf) = scratch("settings");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert!(screen.settings.is_none(), "the list is what is up");

        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let key = |key: egui::Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        };
        // One frame: what the screen asked for, and whether the settings page was up afterwards.
        let mut frame = |events: Vec<egui::Event>| -> (StartAction, bool) {
            let input = egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            };
            let mut action = StartAction::None;
            let mut output = ctx.run_ui(input, |ui| {
                action = screen.ui(ui);
            });
            output.textures_delta.clear();
            (action, screen.settings.is_some())
        };

        let (action, open) = frame(vec![key(egui::Key::C)]);
        assert_eq!(action, StartAction::None);
        assert!(open, "c opens the page");
        // The page's own keys: Escape goes back to the list, not out of the app.
        assert_eq!(frame(vec![]).0, StartAction::None);
        let (action, open) = frame(vec![key(egui::Key::Escape)]);
        assert_eq!(action, StartAction::None);
        assert!(!open, "escape comes back to the list");
        assert!(
            !config_path.exists(),
            "opening and leaving the page writes nothing"
        );
    }

    /// The rows are the built-in profiles first, then the files: one selection runs through both,
    /// and neither kind of row answers for the other.
    #[test]
    fn the_rows_are_the_profiles_then_the_files() {
        let (config, config_path, library, _) = scratch("rows");
        std::fs::write(library.join("loop.gpx"), gpx("Loop")).unwrap();
        let screen = StartScreen::new(&config, &config_path, None, None);

        assert_eq!(screen.row_count(), training::PROFILES.len() + 1);
        assert_eq!(
            screen.profile_at(0).map(|profile| profile.name),
            Some(training::PROFILES[0].name),
            "the profiles come first"
        );
        assert!(screen.file_at(0).is_none(), "a profile row is not a file");
        assert!(
            screen.profile_at(training::PROFILES.len()).is_none(),
            "a file row is not a profile"
        );
        assert_eq!(
            screen
                .file_at(training::PROFILES.len())
                .map(|file| file.name.as_str()),
            Some("Loop")
        );
    }

    /// A built-in profile is a row like any other, and Enter on it starts a ride on the profile —
    /// no file, no path, nothing that can be unreadable.
    #[test]
    fn a_training_profile_starts_a_profile_ride() {
        let (config, config_path, _library, _shelf) = scratch("profile");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert_eq!(
            screen.selected, 0,
            "an empty library opens on the first profile"
        );
        assert!(screen.selected_path().is_none());

        match screen.start() {
            StartAction::Profile(profile, resistance) => {
                assert_eq!(profile.name, training::PROFILES[0].name);
                assert!((resistance.surface_pct - 1.2).abs() < 1e-9);
            }
            other => panic!("expected a profile ride, got {other:?}"),
        }
    }

    /// The screen is empty until something is imported, import copies what is new, and
    /// the numbers come with it. What a chosen row makes is a **ride** — the screen asks "Start now?" before
    /// it hands it out (see `the_list_asks_before_it_starts_a_ride`), which is what `start` is the inside of.
    #[test]
    fn importing_fills_the_screen_and_a_chosen_route_makes_a_ride() {
        let (config, config_path, _library, shelf) = scratch("choose");
        std::fs::write(shelf.join("loop.gpx"), gpx("Loop")).unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert!(screen.library.is_empty(), "nothing is in the library yet");

        screen.import();
        assert_eq!(screen.library.routes.len(), 1);
        let entry = &screen.library.routes[0];
        assert_eq!(entry.name, "Loop");
        assert!(entry.distance_m.unwrap() > 2000.0);
        // The import leaves the selection on the file it brought in - which is a row *below* the
        // built-in profiles.
        let path = entry.path.clone();
        assert_eq!(screen.selected_path().as_deref(), Some(path.as_path()));
        let status = screen.status.clone().expect("a line about the import");
        assert!(status.contains("imported 1 route(s): loop.gpx"), "{status}");

        // Enter: the ride starts on that file, with the surface's resistance.
        let action = screen.start();
        match action {
            StartAction::Ride(path, resistance) => {
                assert!(path.ends_with("loop.gpx"));
                // Gravel (the config's default) at difficulty 1.0 -> crr 0.012 as +1.2 %.
                assert!((resistance.surface_pct - 1.2).abs() < 1e-9);
                assert!((resistance.difficulty - 1.0).abs() < 1e-9);
            }
            other => panic!("expected a ride, got {other:?}"),
        }
    }

    /// Picking a row — a built-in session or one of the rider's routes — **asks first**, exactly like
    /// picking a ride out of the history: `Start now?` with the route it is about, `OK` / `Cancel`, and only
    /// the affirmative answer starts the ride.
    #[test]
    fn the_list_asks_before_it_starts_a_ride() {
        let (config, config_path, _library, shelf) = scratch("ask-start");
        std::fs::write(shelf.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let frame = |screen: &mut StartScreen, events: Vec<egui::Event>| {
            let mut action = StartAction::None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            (action, output)
        };
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };

        // The first row is the first built-in session, and `enter` on it asks.
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(
            action,
            StartAction::None,
            "a chosen row does not start a ride by itself"
        );
        assert!(screen.dialog.is_some(), "it asks");
        let _ = frame(&mut screen, vec![]);
        let (_, output) = frame(&mut screen, vec![]);
        assert!(says(&output, "Start now?"), "the question is asked");
        assert!(
            says(&output, "Flat 20 km"),
            "and it is about the row that was picked"
        );
        assert!(says(&output, "OK"), "with the answer that starts it");

        // OK starts it: the session that was picked, with the surface's resistance.
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        match action {
            StartAction::Profile(profile, resistance) => {
                assert_eq!(profile.name, training::PROFILES[0].name);
                assert!((resistance.surface_pct - 1.2).abs() < 1e-9);
            }
            other => panic!("expected a profile ride, got {other:?}"),
        }
        assert!(screen.dialog.is_none(), "and the box is gone");

        // The same for one of the rider's own routes — after the import has had its say, since an import
        // answers with a box of its own.
        screen.import();
        assert!(screen.dialog.is_some(), "the import answers");
        let _ = frame(&mut screen, key(egui::Key::Enter));
        assert!(screen.dialog.is_none(), "and its box is read");
        assert!(screen.selected_path().is_some(), "the file is selected");

        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(action, StartAction::None, "the file is asked about as well");
        let (action, _) = frame(&mut screen, key(egui::Key::Escape));
        assert_eq!(action, StartAction::None, "the way out rides nothing");
        assert!(screen.dialog.is_none(), "and the box is gone again");

        // Which leaves the ride to be had the second time round.
        let _ = frame(&mut screen, key(egui::Key::Enter));
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        match action {
            StartAction::Ride(path, resistance) => {
                assert!(path.ends_with("loop.gpx"), "{path:?}");
                assert!((resistance.surface_pct - 1.2).abs() < 1e-9);
            }
            other => panic!("expected a ride, got {other:?}"),
        }
    }

    /// The three surfaces are the choice, the keys move it, and the mode decides which
    /// channel carries the rolling resistance.
    #[test]
    fn the_surface_choice_changes_what_the_ride_costs() {
        let (config, config_path, _, _) = scratch("surface");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert_eq!(screen.kind, SurfaceKind::Gravel, "the config's pick");

        screen.kind = SurfaceKind::Mtb;
        assert!((screen.resistance().surface_pct - 2.0).abs() < 1e-9);
        screen.kind = SurfaceKind::Street;
        assert!((screen.resistance().surface_pct - 0.5).abs() < 1e-9);

        // `--surface` pins one, and the difficulty override rides with it.
        let mut pinned = StartScreen::new(&config, &config_path, Some(0.5), Some(SurfaceKind::Mtb));
        assert_eq!(pinned.kind, SurfaceKind::Mtb);
        assert!((pinned.resistance().difficulty - 0.5).abs() < 1e-9);
        pinned.kind = SurfaceKind::Gravel;
        assert!((pinned.resistance().surface_pct - 1.2).abs() < 1e-9);

        // In `Crr` mode the frame carries the surface and the gradient term stays out
        // of it.
        let as_field = Config {
            surface: Surface {
                mode: SurfaceMode::Crr,
                ..config.surface
            },
            ..config.clone()
        };
        let screen = StartScreen::new(&as_field, &config_path, None, None);
        assert_eq!(screen.resistance().surface_pct, 0.0);
        assert!((screen.crr_for_trainer() - 0.012).abs() < 1e-9);
    }

    /// A route the list already knows is broken cannot be started — the screen says why
    /// instead of handing a broken file to the ride view.
    #[test]
    fn an_unreadable_route_is_refused_with_a_reason() {
        let (config, config_path, library, _) = scratch("broken");
        std::fs::write(library.join("broken.gpx"), "<gpx><trk>").unwrap();
        std::fs::write(library.join("good.gpx"), gpx("Good")).unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert_eq!(screen.library.routes.len(), 2);
        // The screen opens on the one that can be used.
        assert_eq!(
            screen.selected,
            1 + training::PROFILES.len(),
            "the readable route is preselected"
        );

        // Point it at the broken one and try to ride it.
        screen.selected = training::PROFILES.len();
        assert!(screen.library.routes[0].error.is_some());
        let action = screen.start();
        assert_eq!(action, StartAction::None);
        assert!(
            screen
                .status
                .as_deref()
                .unwrap_or("")
                .contains("unreadable"),
            "status: {:?}",
            screen.status
        );

        // Moving the selection wraps nowhere: the ends stay where they are. The first row is a
        // built-in profile, and the last row is the second file.
        screen.selected = 0;
        screen.move_selection(-1);
        assert_eq!(screen.selected, 0);
        screen.selected = screen.row_count() - 1;
        screen.move_selection(1);
        assert_eq!(
            screen.selected,
            screen.row_count() - 1,
            "the last row is the last row"
        );
    }

    /// A double click on a row does what `enter` does — in this list as well as in the ride list, because a
    /// mouse that works in one and not in the other cannot be trusted in either.
    #[test]
    fn a_double_click_picks_a_row_the_way_enter_does() {
        let (config, config_path, _library, shelf) = scratch("double-click");
        std::fs::write(shelf.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
        let frame = |screen: &mut StartScreen, events: Vec<egui::Event>| {
            let mut action = StartAction::None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            (action, output)
        };

        // Where the rows are: their pictures, in the order they are drawn.
        let (_, output) = frame(&mut screen, vec![]);
        let rows: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == crate::ui::profile::PREVIEW_BG
                        && (rect.rect.size() - crate::ui::profile::PREVIEW).length() < 1.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), training::PROFILES.len(), "one per profile");

        // A click is a click, two of them are the answer `enter` would have given.
        let at = rows[1].center();
        let click = |pressed| {
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let _ = frame(&mut screen, vec![egui::Event::PointerMoved(at)]);
        let _ = frame(&mut screen, click(true));
        let (_, _) = frame(&mut screen, click(false));
        assert!(
            screen.dialog.is_none(),
            "one click picks a row, it does not start one"
        );
        let _ = frame(&mut screen, vec![egui::Event::PointerMoved(at)]);
        let _ = frame(&mut screen, click(true));
        let _ = frame(&mut screen, click(false));
        assert!(
            screen.dialog.is_some(),
            "the second click asks, the way enter does"
        );
        assert_eq!(
            screen.selected, 1,
            "and the row that was clicked is the one it is about"
        );
        // Two frames on, the box is filled in and names that row.
        let _ = frame(&mut screen, vec![]);
        let (_, output) = frame(&mut screen, vec![]);
        assert!(
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(training::PROFILES[1].name),
                _ => false,
            }),
            "the question is about the row that was clicked"
        );
    }

    /// Setting the difficulty or the surface "by feel" is written back to the config —
    /// and nothing is written when the rider left the screen's defaults alone.
    #[test]
    fn a_difficulty_set_by_hand_is_saved_and_left_alone_when_it_is_not() {
        let (config, config_path, library, _) = scratch("save-feel");
        std::fs::write(library.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert!(screen.selected_path().is_some(), "the file is selected");

        // Nothing touched: the screen must not write the config at all.
        let action = screen.start();
        assert!(matches!(action, StartAction::Ride(_, _)));
        assert!(!config_path.exists(), "no file, no write");

        // Now tune it: harder, and on an mtb.
        screen.difficulty = 1.25;
        screen.kind = SurfaceKind::Mtb;
        let action = screen.start();
        let StartAction::Ride(_, resistance) = action else {
            panic!("expected a ride");
        };
        assert!(
            (resistance.surface_pct - 2.0).abs() < 1e-9,
            "mtb costs +2.0 %"
        );
        assert!((resistance.difficulty - 1.25).abs() < 1e-9);

        let text = std::fs::read_to_string(&config_path).expect("the config was written");
        let back: Config = toml::from_str(&text).expect("and it parses");
        assert!((back.difficulty.scale - 1.25).abs() < 1e-9);
        assert_eq!(back.surface.kind, SurfaceKind::Mtb);
        assert!(
            screen.status.as_deref().unwrap_or("").contains("saved"),
            "the rider is told: {:?}",
            screen.status
        );

        // And it is not written twice for the same choice.
        let before = std::fs::read_to_string(&config_path).unwrap();
        screen.start();
        assert_eq!(std::fs::read_to_string(&config_path).unwrap(), before);
    }

    /// The line the rider reads on the screen and the line the log keeps are the same,
    /// because they are the same string.
    #[test]
    fn the_choice_line_says_what_the_trainer_will_be_told() {
        let (config, config_path, _, _) = scratch("line");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.kind = SurfaceKind::Mtb;
        let line = screen.choice_line();
        assert!(line.contains("surface mtb"), "{line}");
        assert!(line.contains("crr 0.020"), "{line}");
        assert!(line.contains("+2.0 %"), "{line}");
        assert!(line.contains("difficulty 1.00"), "{line}");
    }
}
